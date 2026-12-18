//! Mini mode (#3056): a small window of the running downloads that stays up
//! while the main window is hidden in the menu-bar icon's notification area.
//!
//! Its rows follow the tray icon's panel's (the same rules and wording):
//! each download's name, progress bar, how far it is, its speed and time
//! left, Pause/Resume and Cancel. Its head moves the window; its corner
//! resizes it; where and how big it was is kept in the settings for the next
//! start. A context menu (right-click, or the … button) opens the main
//! window, toggles "Stay on top" and closes mini mode.
//!
//! Pause, Resume and Cancel go through the same [`TrayAction`]s the tray
//! icon's panel sends: the shell handles them while a main window exists, and
//! `tray_state` handles them on the process-wide engines while none does.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::base::StyledExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use mdm_core::i18n::{fmt, t as tr};
use mdm_core::task::{bytes, eta, rate};

use crate::theme::{self, Tokens};
use crate::{TrayAction, queue_tray_action};

/// The window's id, 0 when it has none.
static MINI_ID: AtomicU64 = AtomicU64::new(0);
/// A window has been asked for and its builder has not run yet.
static MINI_OPENING: AtomicBool = AtomicBool::new(false);
/// The window is being replaced (its "Stay on top" changed) rather than closed.
static REOPENING: AtomicBool = AtomicBool::new(false);
/// The program is quitting: closing its windows must not turn mini mode off.
static APP_QUITTING: AtomicBool = AtomicBool::new(false);

/// Downloads paused from mini mode: still listed with Resume until they are
/// resumed, cancelled or finish.
static PAUSED: OnceLock<Mutex<Vec<u64>>> = OnceLock::new();

fn paused() -> &'static Mutex<Vec<u64>> {
    PAUSED.get_or_init(|| Mutex::new(Vec::new()))
}

fn paused_ids() -> Vec<u64> {
    paused()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn mark_paused(id: u64) {
    let mut list = paused().lock().unwrap_or_else(|e| e.into_inner());
    if !list.contains(&id) {
        list.push(id);
    }
}

fn clear_paused_id(id: u64) {
    paused()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|p| *p != id);
}

fn clear_paused() {
    paused()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

fn retain_paused(listed: &[u64]) {
    paused()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|id| listed.contains(id));
}

/// A row whose resume could not start without the main window (a video or
/// gallery look-up, or nothing to fetch): keep it listed with Resume.
pub(crate) fn restore_paused(id: u64) {
    mark_paused(id);
}

/// The program is quitting: its windows closing must not count as the person
/// closing mini mode, so the next start opens it again.
pub(crate) fn app_quit() {
    APP_QUITTING.store(true, Ordering::SeqCst);
}

fn update_settings(change: impl FnOnce(&mut mdm_core::Settings)) {
    let mut settings = mdm_core::settings::load().unwrap_or_default();
    change(&mut settings);
    if let Err(why) = mdm_core::settings::save(&settings) {
        eprintln!("the settings could not be written: {why}");
    }
}

fn bounds_of(window: &Window) -> [f32; 4] {
    let bounds = window.bounds();
    [
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    ]
}

fn work_area(cx: &App) -> Option<[f32; 4]> {
    let display = cx.primary_display()?;
    let bounds = display.visible_bounds();
    Some([
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    ])
}

fn first_rect(area: Option<[f32; 4]>) -> [f32; 4] {
    match area {
        Some([x, y, w, _h]) => [
            x + w - mdm_core::minimode::FIRST_W - 12.0,
            y + 40.0,
            mdm_core::minimode::FIRST_W,
            mdm_core::minimode::FIRST_H,
        ],
        None => [
            600.0,
            120.0,
            mdm_core::minimode::FIRST_W,
            mdm_core::minimode::FIRST_H,
        ],
    }
}

/// Is the mini window open (or being made)?
pub fn has_mini_window() -> bool {
    MINI_ID.load(Ordering::Relaxed) != 0 || MINI_OPENING.load(Ordering::Relaxed)
}

/// Open mini mode, or bring it forward when it is open already: the tray
/// icon's menu and the startup restore both use this.
pub fn open_mini_mode(cx: &mut App) {
    if has_mini_window() {
        bring_forward(cx);
        return;
    }
    update_settings(|s| s.mini_mode = true);
    open_with_bounds(cx, None);
}

/// Reopen mini mode at startup when it was left open.
pub fn restore_mini_mode(cx: &mut App) {
    let settings = mdm_core::settings::load().unwrap_or_default();
    if settings.mini_mode && !has_mini_window() {
        open_with_bounds(cx, None);
    }
}

/// Bring the open mini window to the front.
pub fn bring_forward(cx: &mut App) {
    let id = MINI_ID.load(Ordering::Relaxed);
    if id == 0 {
        return;
    }
    if let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        cx.activate(true);
    }
}

/// A window closed by the system (Cmd+W, Alt+F4, or a reopen): true when it
/// was the mini window. A person closing it turns mini mode off; a reopen
/// (its "Stay on top" changed) keeps it on; quitting keeps it for next start.
pub fn mini_window_closed(id: u64) -> bool {
    if MINI_ID.load(Ordering::Relaxed) != id {
        return false;
    }
    MINI_ID.store(0, Ordering::Relaxed);
    if REOPENING.swap(false, Ordering::SeqCst) {
        return true;
    }
    if !APP_QUITTING.load(Ordering::SeqCst) {
        update_settings(|s| s.mini_mode = false);
        clear_paused();
    }
    true
}

fn open_with_bounds(cx: &mut App, bounds: Option<[f32; 4]>) {
    if MINI_OPENING.swap(true, Ordering::Relaxed) {
        return;
    }
    let settings = mdm_core::settings::load().unwrap_or_default();
    let area = work_area(cx);
    let first = first_rect(area);
    let rect = match bounds {
        Some(rect) => {
            let kept = mdm_core::minimode::saved(rect);
            mdm_core::minimode::opening_rect(Some(kept), first, area)
        }
        None => mdm_core::minimode::opening_rect(settings.mini_mode_rect, first, area),
    };
    let on_top = settings.mini_mode_on_top;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(rect[0]), px(rect[1])),
            size(px(rect[2]), px(rect[3])),
        ))),
        window_min_size: Some(size(
            px(mdm_core::minimode::MIN_W),
            px(mdm_core::minimode::MIN_H),
        )),
        kind: if on_top {
            WindowKind::Floating
        } else {
            WindowKind::Normal
        },
        titlebar: None,
        is_resizable: true,
        is_movable: true,
        app_owns_titlebar_drag: true,
        focus: true,
        show: true,
        ..Default::default()
    };
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        window.set_native_titlebar_visibility(false);
        window.set_window_title(tr("Mini mode"));
        let view = cx.new(|cx| MiniMode::new(window, cx, rect));
        MINI_ID.store(
            window.window_handle().window_id().as_u64(),
            Ordering::Relaxed,
        );
        MINI_OPENING.store(false, Ordering::Relaxed);
        REOPENING.store(false, Ordering::SeqCst);
        view
    });
    cx.spawn(async move |_| {
        if let Err(error) = task.await {
            MINI_OPENING.store(false, Ordering::Relaxed);
            REOPENING.store(false, Ordering::SeqCst);
            eprintln!("could not open the mini mode window: {error}");
        }
    })
    .detach();
}

fn close_window(window: &mut Window, _app: &mut App) {
    update_settings(|s| s.mini_mode = false);
    clear_paused();
    window.remove_window();
    MINI_ID.store(0, Ordering::Relaxed);
}

enum MenuAct {
    Open,
    OnTop(bool),
    Close,
}

const HEAD: f32 = 32.0;

struct MiniMode {
    dark: bool,
    dark_pinned: bool,
    menu_open: bool,
    bounds: [f32; 4],
    bounds_dirty: bool,
    bounds_saved: Instant,
    tasks: Vec<mdm_core::Task>,
    paused: Vec<u64>,
    resize: Option<([f32; 2], [f32; 2])>,
    _bounds: Subscription,
    _appearance: Subscription,
}

impl MiniMode {
    fn new(window: &mut Window, cx: &mut Context<Self>, _rect: [f32; 4]) -> Self {
        let dark = theme::start_dark(window);
        theme::apply(cx, dark);
        let bounds = bounds_of(window);
        let bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            this.bounds = bounds_of(window);
            this.bounds_dirty = true;
            cx.notify();
        });
        let appearance = {
            let this = cx.entity().downgrade();
            window.observe_window_appearance(move |window, cx| {
                let dark = theme::appearance_dark(window.appearance());
                this.update(cx, |this, cx| {
                    if this.dark_pinned || this.dark == dark {
                        return;
                    }
                    this.dark = dark;
                    theme::apply(cx, dark);
                    cx.notify();
                })
                .ok();
            })
        };
        let mut view = Self {
            dark,
            dark_pinned: theme::dark_from_env(),
            menu_open: false,
            bounds,
            bounds_dirty: false,
            bounds_saved: Instant::now(),
            tasks: Vec::new(),
            paused: Vec::new(),
            resize: None,
            _bounds: bounds_sub,
            _appearance: appearance,
        };
        view.refresh();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let Ok(open) = this.update_in(cx, |this, _window, cx| {
                this.refresh();
                this.save_bounds_if_dirty();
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
        view
    }

    fn refresh(&mut self) {
        let snapshot = crate::tray_state::snapshot();
        let paused = paused_ids();
        let rows = mdm_core::minimode::followed(&snapshot.tasks, &paused);
        let listed: Vec<u64> = rows.iter().map(|task| task.id).collect();
        retain_paused(&listed);
        self.tasks = rows.into_iter().cloned().collect();
        self.paused = paused_ids();
    }

    fn save_bounds_if_dirty(&mut self) {
        if !self.bounds_dirty || self.bounds_saved.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.bounds_dirty = false;
        self.bounds_saved = Instant::now();
        let rect = mdm_core::minimode::saved(self.bounds);
        update_settings(|s| s.mini_mode_rect = Some(rect));
    }

    fn row_line(task: &mdm_core::Task, active: bool) -> String {
        let mut parts = Vec::new();
        if let Some(size) = task.size.filter(|size| *size > 0) {
            let percent = (task.done.min(size) as f64 / size as f64 * 100.0).round() as u64;
            parts.push(format!("{percent}%"));
        }
        parts.push(fmt(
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
        ));
        if active {
            parts.push(rate(task.rate));
            if let Some(size) = task.size
                && let Some(left) = eta(size.saturating_sub(task.done), task.rate)
            {
                parts.push(left);
            }
        }
        parts.join(" · ")
    }
}

fn menu_item(
    id: &'static str,
    label: String,
    checked: Option<bool>,
    t: Tokens,
    entity: Entity<MiniMode>,
    act: MenuAct,
) -> impl IntoElement {
    let mark = if checked == Some(true) { "✓" } else { "" };
    div()
        .id(id)
        .w_full()
        .px_2()
        .py_1()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(t.neutral_soft))
        .on_click(move |_, window, app| {
            let _ = entity.update(app, |this, cx| {
                this.menu_open = false;
                cx.notify();
            });
            match act {
                MenuAct::Open => crate::show_main_window(app),
                MenuAct::OnTop(on) => {
                    let bounds = entity.read(app).bounds;
                    update_settings(|s| s.mini_mode_on_top = on);
                    REOPENING.store(true, Ordering::SeqCst);
                    window.remove_window();
                    open_with_bounds(app, Some(bounds));
                }
                MenuAct::Close => close_window(window, app),
            }
        })
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().w(px(12.)).text_sm().child(mark))
                .child(div().text_sm().child(label)),
        )
}

impl Render for MiniMode {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::of(self.dark);
        let theme = cx.theme().clone();
        let entity = cx.entity();
        let on_top = mdm_core::settings::load()
            .map(|settings| settings.mini_mode_on_top)
            .unwrap_or(true);
        let entity_menu = entity.clone();
        let mut root = v_flex()
            .id("mini-root")
            .relative()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text_primary)
            .border_1()
            .border_color(t.border)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let Some((start_size, start_pointer)) = this.resize else {
                    return;
                };
                let delta = [
                    event.position.x.as_f32() - start_pointer[0],
                    event.position.y.as_f32() - start_pointer[1],
                ];
                let size = mdm_core::minimode::dragged_size(start_size, delta);
                if (size[0] - this.bounds[2]).abs() > 1.0 || (size[1] - this.bounds[3]).abs() > 1.0 {
                    this.bounds[2] = size[0];
                    this.bounds[3] = size[1];
                    window.resize(Size {
                        width: px(size[0]),
                        height: px(size[1]),
                    });
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, _cx| {
                    if this.resize.take().is_some() {
                        this.bounds_dirty = true;
                        this.bounds_saved = Instant::now();
                        this.save_bounds_if_dirty();
                    }
                }),
            );
        // Its head: moved by a drag on the title; right-click anywhere opens
        // its menu, as the … button does.
        root = root.child(
            h_flex()
                .h(px(HEAD))
                .flex_none()
                .items_center()
                .justify_between()
                .pl_3()
                .pr_1()
                .border_b_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.start_window_move();
                        })
                        .child(
                            Label::new(tr("Mini mode"))
                                .text_sm()
                                .font_bold()
                                .text_color(t.text_primary),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            Button::new("mini-menu")
                                .ghost()
                                .small()
                                .icon(IconName::Ellipsis)
                                .tooltip(tr("Menu"))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.menu_open = !this.menu_open;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("mini-close")
                                .ghost()
                                .small()
                                .icon(IconName::X)
                                .tooltip(tr("Close"))
                                .on_click(|_, window, app| close_window(window, app)),
                        ),
                ),
        );
        // The rows: what is running now, as the tray icon's panel lists it.
        let body = if self.tasks.is_empty() {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_3()
                .text_sm()
                .text_color(t.text_secondary)
                .child(tr("No downloads are running"))
                .into_any_element()
        } else {
            let mut list = v_flex()
                .id("mini-list")
                .flex_1()
                .min_h_0()
                .gap_2()
                .p_2()
                .overflow_y_scrollbar();
            for task in &self.tasks {
                let id = task.id;
                let active = task.status.is_active();
                let fraction = task
                    .size
                    .filter(|size| *size > 0)
                    .map(|size| (task.done.min(size) as f32 / size as f32) * 100.0)
                    .unwrap_or(0.0);
                let line = Self::row_line(task, active);
                let entity_pause = entity.clone();
                let entity_cancel = entity.clone();
                list = list.child(
                    v_flex()
                        .flex_none()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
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
                                        .text_color(t.text_tertiary)
                                        .child(crate::tray_panel::status_label(task.status)),
                                ),
                        )
                        .child(
                            Progress::new(("mini-progress", id))
                                .value(fraction)
                                .small(),
                        )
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
                                        .text_color(t.text_secondary)
                                        .child(line),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .flex_none()
                                        .child(
                                            Button::new(("mini-pause", id))
                                                .small()
                                                .label(if active {
                                                    tr("Pause")
                                                } else {
                                                    tr("Resume")
                                                })
                                                .on_click(move |_, _, app| {
                                                    if active {
                                                        mark_paused(id);
                                                        queue_tray_action(TrayAction::Pause(id));
                                                    } else {
                                                        clear_paused_id(id);
                                                        queue_tray_action(TrayAction::Resume(id));
                                                    }
                                                    let _ = entity_pause.update(app, |this, cx| {
                                                        this.refresh();
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new(("mini-cancel", id))
                                                .small()
                                                .label(tr("Cancel"))
                                                .on_click(move |_, _, app| {
                                                    clear_paused_id(id);
                                                    queue_tray_action(TrayAction::Cancel(id));
                                                    let _ = entity_cancel.update(app, |this, cx| {
                                                        this.refresh();
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                ),
                        ),
                );
            }
            list.into_any_element()
        };
        root = root.child(body);
        // Its foot: the way back to the main window.
        root = root.child(
            h_flex()
                .flex_none()
                .items_center()
                .justify_end()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(t.border)
                .child(
                    Button::new("mini-open-main")
                        .small()
                        .label(tr("Open Mister Download Manager"))
                        .on_click(|_, _, app| crate::show_main_window(app)),
                ),
        );
        // Its corner grip: drag it to resize the window.
        root = root.child(
            div()
                .absolute()
                .right_0()
                .bottom_0()
                .size(px(16.))
                .flex()
                .items_end()
                .justify_end()
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child("◢"),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        let bounds = bounds_of(window);
                        this.resize = Some((
                            [bounds[2], bounds[3]],
                            [event.position.x.as_f32(), event.position.y.as_f32()],
                        ));
                        cx.notify();
                    }),
                ),
        );
        // The … menu, drawn over the window.
        if self.menu_open {
            let entity_bg = entity.clone();
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, _, app| {
                        let _ = entity_bg.update(app, |this, cx| {
                            this.menu_open = false;
                            cx.notify();
                        });
                    }),
            );
            root = root.child(
                div()
                    .absolute()
                    .top(px(HEAD - 2.0))
                    .right(px(6.))
                    .w(px(210.))
                    .occlude()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(t.border)
                    .bg(t.surface)
                    .shadow_md()
                    .p_1()
                    .child(v_flex().gap_0p5().children([
                        menu_item(
                            "mini-menu-open",
                            tr("Open Mister Download Manager").to_string(),
                            None,
                            t,
                            entity.clone(),
                            MenuAct::Open,
                        )
                        .into_any_element(),
                        menu_item(
                            "mini-menu-ontop",
                            tr("Stay on &top").to_string(),
                            Some(on_top),
                            t,
                            entity.clone(),
                            MenuAct::OnTop(!on_top),
                        )
                        .into_any_element(),
                        div()
                            .h(px(1.))
                            .my_1()
                            .bg(t.border)
                            .into_any_element(),
                        menu_item(
                            "mini-menu-close",
                            tr("&Close mini mode").to_string(),
                            None,
                            t,
                            entity.clone(),
                            MenuAct::Close,
                        )
                        .into_any_element(),
                    ])),
            );
        }
        // Right-click anywhere opens the same menu as the … button.
        let root = root.context_menu(move |menu, _window, _app| {
            let menu = menu.item(
                PopupMenuItem::new(tr("Open Mister Download Manager")).on_click({
                    let entity = entity_menu.clone();
                    move |_, _window, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.menu_open = false;
                            cx.notify();
                        });
                        crate::show_main_window(app);
                    }
                }),
            );
            let menu = menu.item(
                PopupMenuItem::new(tr("Stay on &top"))
                    .checked(on_top)
                    .on_click({
                        let entity = entity_menu.clone();
                        move |_, window, app| {
                            let bounds = entity.read(app).bounds;
                            update_settings(|s| s.mini_mode_on_top = !on_top);
                            REOPENING.store(true, Ordering::SeqCst);
                            window.remove_window();
                            open_with_bounds(app, Some(bounds));
                        }
                    }),
            );
            let menu = menu.separator();
            menu.item(
                PopupMenuItem::new(tr("&Close mini mode")).on_click(move |_, window, app| {
                    close_window(window, app);
                }),
            )
        });
        root
    }
}
