//! The standalone New Task window: the same Thunder-style dialog card that
//! used to sit over the main window, in a fixed, borderless window without a
//! system titlebar or traffic lights. It shares the main window's [`Shell`]
//! entity, so clipboard offers and browser hand-offs can open it and bring it
//! to the front even while the main window is behind other apps.

use gpui_kit::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::Shell;

const ADD_WINDOW_W: f32 = 596.0;
const ADD_WINDOW_H: f32 = 392.0;

/// The add window's platform id, 0 when it is not open.
static ADD_WINDOW_ID: AtomicU64 = AtomicU64::new(0);
/// An add window was requested but its builder has not run yet.
static ADD_WINDOW_OPENING: AtomicBool = AtomicBool::new(false);

struct AddWindow {
    shell: Entity<Shell>,
    closing: bool,
    _shell_observer: Subscription,
}

impl AddWindow {
    fn new(shell: Entity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observer = cx.observe_in(&shell, window, |this, shell, window, cx| {
            let alive = shell.read(cx).add_window_alive();
            if !alive && !this.closing {
                this.closing = true;
                // Remove the window after the shell update that closed the
                // dialog has unwound; then hand the app back to the main window.
                cx.defer_in(window, |_this, window, cx| {
                    window.remove_window();
                    if !crate::is_main_window_hidden() {
                        crate::settings_window::activate_main(cx);
                    }
                });
            }
            cx.notify();
        });
        Self {
            shell,
            closing: false,
            _shell_observer: observer,
        }
    }
}

impl Render for AddWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = self.shell.read(cx).add_window_size();
        let current = window.bounds().size;
        if (current.width - px(width)).abs() > px(0.5)
            || (current.height - px(height)).abs() > px(0.5)
        {
            window.resize(size(px(width), px(height)));
        }
        self.shell
            .update(cx, |shell, cx| shell.add_window_content(window, cx))
    }
}

/// Opens the New Task window with `url` already filled in, or reuses the open
/// one and brings it — and the app — to the front. Used by every entry point
/// (toolbar `+`, Add URL, clipboard links, browser hand-offs), so the dialog
/// always comes up as its own window.
pub(crate) fn open(
    shell: Entity<Shell>,
    url: String,
    error: Option<String>,
    context: Option<mdm_ipc::Command>,
    cx: &mut App,
) {
    // Menu items and accessibility actions fire inside the caller's Shell entity
    // update (plus menu on_click wraps its handler in shell.update). Both branches
    // of open_now borrow Shell again — via window handle.update for an open dialog
    // and inside the window builder for a new one — so running synchronously
    // double-leases Shell (double_lease_panic). Defer until the outer App::update
    // finishes, when every entity lease has been released.
    cx.defer(move |cx| open_now(shell, url, error, context, cx));
}

fn open_now(
    shell: Entity<Shell>,
    url: String,
    error: Option<String>,
    context: Option<mdm_ipc::Command>,
    cx: &mut App,
) {
    let id = ADD_WINDOW_ID.load(Ordering::Relaxed);
    if id != 0 {
        if let Some(handle) = cx
            .windows()
            .into_iter()
            .find(|window| window.window_id().as_u64() == id)
        {
            let shell_for_sheet = shell.clone();
            let _ = handle.update(cx, |_, window, cx| {
                #[cfg(target_os = "macos")]
                window.set_native_titlebar_visibility(false);
                shell_for_sheet.update(cx, |shell, cx| {
                    shell.create_add_sheet(url, error, context, window, cx);
                });
                window.activate_window();
            });
            cx.activate(true);
            return;
        }
        // The window was closed since its id was recorded.
        ADD_WINDOW_ID.store(0, Ordering::Relaxed);
    }
    if ADD_WINDOW_OPENING.load(Ordering::Relaxed) {
        return;
    }

    let bounds = Bounds::centered(
        None,
        size(px(ADD_WINDOW_W), px(ADD_WINDOW_H)),
        cx,
    );
    // The card paints the whole window; no native titlebar, traffic lights,
    // resize or minimize controls, matching the old in-window dialog card.
    // Windows: no system caption either (the card's head is the drag strip),
    // but the platform still names the window for the taskbar and Alt+Tab.
    #[cfg(windows)]
    let titlebar = TitlebarOptions {
        title: Some("Mister Download Manager".into()),
        appears_transparent: true,
        traffic_light_position: None,
    };
    #[cfg(not(windows))]
    let titlebar = TitlebarOptions {
        title: None,
        appears_transparent: true,
        traffic_light_position: None,
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: None,
        is_resizable: false,
        is_minimizable: false,
        titlebar: Some(titlebar),
        ..Default::default()
    };
    ADD_WINDOW_OPENING.store(true, Ordering::Relaxed);
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        #[cfg(target_os = "macos")]
        window.set_native_titlebar_visibility(false);
        shell.update(cx, |shell, cx| {
            shell.create_add_sheet(url, error, context, window, cx);
        });
        let view = cx.new(|cx| AddWindow::new(shell, window, cx));
        ADD_WINDOW_ID.store(
            window.window_handle().window_id().as_u64(),
            Ordering::Relaxed,
        );
        ADD_WINDOW_OPENING.store(false, Ordering::Relaxed);
        window.activate_window();
        cx.activate(true);
        view
    });
    cx.spawn(async move |_| {
        if let Err(error) = task.await {
            ADD_WINDOW_OPENING.store(false, Ordering::Relaxed);
            eprintln!("could not open the new task window: {error}");
        }
    })
    .detach();
}

/// Brings the open New Task window to the front and focuses `focus`.
pub(crate) fn focus(focus: &FocusHandle, cx: &mut App) {
    let id = ADD_WINDOW_ID.load(Ordering::Relaxed);
    if id == 0 {
        return;
    }
    if let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    {
        let focus = focus.clone();
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            focus.focus(window, cx);
        });
        cx.activate(true);
    }
}

/// Closes the New Task window if it is open.
pub(crate) fn close(cx: &mut App) {
    let id = ADD_WINDOW_ID.swap(0, Ordering::Relaxed);
    if id == 0 {
        return;
    }
    if let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

/// Gives the keyboard back to the main window after the New Task window closes.
pub(crate) fn focus_main(focus: &FocusHandle, cx: &mut App) {
    // The main window hidden in the menu bar stays hidden after the New Task
    // window closes; bringing it back is the icon's or Dock's job.
    if crate::is_main_window_hidden() {
        return;
    }
    let id = crate::MAIN_WINDOW_ID.load(Ordering::Relaxed);
    if id == 0 {
        return;
    }
    if let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    {
        let focus = focus.clone();
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            focus.focus(window, cx);
        });
    }
}