//! The small panel over the macOS menu-bar icon: what is downloading now,
//! with Pause and Cancel, and a way back to the main window.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use mdm_core::i18n::{fmt, t as tr, tn};
use mdm_core::task::{bytes, eta, rate};

use crate::{TrayAction, queue_tray_action};

/// The panel is one window at a time; the tray keeps its id so a second click
/// closes it instead of stacking another copy.
static PANEL_ID: AtomicU64 = AtomicU64::new(0);
/// A panel has been asked for and its builder has not run yet (`open_window`
/// opens asynchronously): a click in between must not stack a second one.
static PANEL_OPENING: AtomicBool = AtomicBool::new(false);

const PANEL_W: f32 = 380.0;
const PANEL_H: f32 = 430.0;
const MOST: usize = 5;

/// Open the panel, or close it when it is already showing.
pub(crate) fn toggle(cx: &mut App, anchor: Option<(f32, f32)>) -> bool {
    let id = PANEL_ID.load(Ordering::Relaxed);
    if id != 0
        && cx
            .windows()
            .into_iter()
            .any(|window| window.window_id().as_u64() == id)
    {
        close_window(id, cx);
        return false;
    }
    if PANEL_OPENING.swap(true, Ordering::Relaxed) {
        return false;
    }
    let (x, y) = anchor.unwrap_or_else(|| {
        // A status item's own frame is not usable as a window position on
        // macOS. With no click position, put the panel under the menu bar's
        // right edge, where the icon lives.
        cx.primary_display()
            .map(|display| {
                let bounds = display.bounds();
                (
                    bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 8.0,
                    bounds.origin.y.as_f32() + 24.0,
                )
            })
            .unwrap_or((PANEL_W / 2.0 + 8.0, 24.0))
    });
    let bounds = Bounds::new(
        point(px((x - PANEL_W / 2.0).max(8.0)), px((y + 8.0).max(8.0))),
        size(px(PANEL_W), px(PANEL_H)),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(PANEL_W), px(PANEL_H))),
        kind: WindowKind::PopUp,
        titlebar: None,
        is_resizable: false,
        is_movable: false,
        focus: true,
        show: true,
        ..Default::default()
    };
    let task = gpui_kit::open_window(options, cx, |window, cx| {
        let view = cx.new(|cx| TrayPanel::new(window, cx));
        PANEL_ID.store(
            window.window_handle().window_id().as_u64(),
            Ordering::Relaxed,
        );
        PANEL_OPENING.store(false, Ordering::Relaxed);
        view
    });
    cx.spawn(async move |_| {
        if let Err(error) = task.await {
            PANEL_OPENING.store(false, Ordering::Relaxed);
            eprintln!("could not open the downloads panel: {error}");
        }
    })
    .detach();
    true
}

fn close_window(id: u64, cx: &mut App) {
    let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    else {
        PANEL_ID.store(0, Ordering::Relaxed);
        return;
    };
    if handle
        .update(cx, |_, window, _| window.remove_window())
        .is_ok()
    {
        PANEL_ID.store(0, Ordering::Relaxed);
    }
}

/// The panel's root view. It owns no downloads: it reads the process-wide
/// snapshot and sends the same `TrayAction`s the menu sends.
struct TrayPanel {
    tasks: Vec<mdm_core::Task>,
    /// Downloads paused from this panel stay listed with Resume, as they do
    /// in the original, until they are resumed, cancelled or finished.
    paused: Vec<u64>,
    /// Running downloads past the five shown, for the "And N more" note.
    extra: usize,
    /// The original waits until the panel has had the focus before treating a
    /// lost focus as a dismissal; a popup can be shown before it is active.
    focused: bool,
    _activation: Subscription,
}

impl TrayPanel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, _cx| {
            if window.is_window_active() {
                this.focused = true;
            } else if this.focused {
                // A popup that no longer has the focus is in the way, not
                // useful — but only after it actually had it once.
                window.remove_window();
                PANEL_ID.store(0, Ordering::Relaxed);
            }
        });
        let mut panel = Self {
            tasks: Vec::new(),
            paused: Vec::new(),
            extra: 0,
            focused: false,
            _activation: activation,
        };
        panel.refresh();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let Ok(open) = this.update_in(cx, |this, _, cx| {
                this.refresh();
                cx.notify();
                true
            }) else {
                break;
            };
            if !open {
                break;
            }
        })
        .detach();
        panel
    }

    fn refresh(&mut self) {
        let snapshot = crate::tray_state::snapshot();
        let mut tasks: Vec<mdm_core::Task> = snapshot
            .tasks
            .into_iter()
            .filter(|task| {
                task.status.is_active()
                    || task.status == mdm_core::Status::Queued
                    || (self.paused.contains(&task.id)
                        && !matches!(
                            task.status,
                            mdm_core::Status::Done | mdm_core::Status::Failed
                        ))
            })
            .collect();
        let still_listed: Vec<u64> = tasks.iter().map(|task| task.id).collect();
        self.paused.retain(|id| still_listed.contains(id));
        tasks.sort_by_key(|task| std::cmp::Reverse(task.added));
        self.extra = tasks.len().saturating_sub(MOST);
        tasks.truncate(MOST);
        self.tasks = tasks;
    }
}

impl Render for TrayPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let this = cx.entity();
        let mut body = v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .p_3()
            .gap_2()
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                    PANEL_ID.store(0, Ordering::Relaxed);
                }
            }))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(
                        Label::new(tr("Downloads in progress"))
                            .text_sm()
                            .text_color(theme.foreground),
                    )
                    .child(
                        Button::new("tray-panel-close")
                            .small()
                            .icon(IconName::X)
                            .accessibility_label(tr("Close"))
                            .on_click(move |_, window, _| {
                                window.remove_window();
                                PANEL_ID.store(0, Ordering::Relaxed);
                            }),
                    ),
            );
        if self.tasks.is_empty() {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr("No downloads are running")),
            );
        }
        for task in &self.tasks {
            let id = task.id;
            let active = task.status.is_active();
            let fraction = task
                .size
                .filter(|size| *size > 0)
                .map(|size| (task.done.min(size) as f32 / size as f32) * 100.0)
                .unwrap_or(0.0);
            let line = {
                let mut parts = vec![fmt(
                    tr("{done} of {total}"),
                    &[
                        ("done", &bytes(task.done)),
                        (
                            "total",
                            &task
                                .size
                                .map(bytes)
                                .unwrap_or_else(|| tr("size unknown").to_owned()),
                        ),
                    ],
                )];
                if active {
                    parts.push(rate(task.rate));
                    if let Some(size) = task.size
                        && let Some(left) = eta(size.saturating_sub(task.done), task.rate)
                    {
                        parts.push(left);
                    }
                }
                parts.join(" · ")
            };
            let panel = this.clone();
            body = body.child(
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(theme.radius)
                    .bg(theme.group_box)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(task.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(status_label(task.status)),
                            ),
                    )
                    .child(Progress::new(("tray-progress", id)).value(fraction).small())
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(line),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new(("tray-pause", id))
                                            .small()
                                            .label(if active {
                                                tr("Pause")
                                            } else {
                                                tr("Resume")
                                            })
                                            .on_click(move |_, _, app| {
                                                if active {
                                                    panel.update(app, |this, cx| {
                                                        if !this.paused.contains(&id) {
                                                            this.paused.push(id);
                                                        }
                                                        cx.notify();
                                                    });
                                                    queue_tray_action(TrayAction::Pause(id));
                                                } else {
                                                    panel.update(app, |this, cx| {
                                                        this.paused.retain(|p| *p != id);
                                                        cx.notify();
                                                    });
                                                    queue_tray_action(TrayAction::Resume(id));
                                                }
                                            }),
                                    )
                                    .child({
                                        let panel = this.clone();
                                        Button::new(("tray-cancel", id))
                                            .small()
                                            .label(tr("Cancel"))
                                            .on_click(move |_, _, app| {
                                                panel.update(app, |this, cx| {
                                                    this.paused.retain(|p| *p != id);
                                                    cx.notify();
                                                });
                                                queue_tray_action(TrayAction::Cancel(id));
                                            })
                                    }),
                            ),
                    ),
            );
        }
        if self.extra > 0 {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tn(
                        self.extra as u64,
                        "And {n} more",
                        "And {n} more",
                    )),
            );
        }
        body.child(
            h_flex()
                .gap_2()
                .items_center()
                .justify_end()
                .pt_2()
                .border_t_1()
                .border_color(theme.border)
                .child(
                    Button::new("tray-open-main")
                        .small()
                        .label(tr("Open Mister Download Manager"))
                        .on_click(move |_, _, _| {
                            queue_tray_action(TrayAction::ShowDownload(0));
                        }),
                ),
        )
    }
}

pub(crate) fn status_label(status: mdm_core::Status) -> &'static str {
    use mdm_core::Status::*;
    match status {
        Queued => tr("Queued"),
        Connecting => tr("Connecting..."),
        Running => tr("Downloading"),
        Paused => tr("Paused"),
        Done => tr("Finished"),
        Failed => tr("Failed"),
    }
}
