//! The standalone Thunder-style settings window opened from the sidebar gear
//! while `Settings.simple_settings` is on. It shares the main window's
//! [`Shell`] entity, so changing a setting here updates the live download
//! state and every open window at once.

use gpui_kit::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::Shell;

/// The settings window's size, in logical pixels: Thunder's preferences
/// window, widened just enough for the merged five-tab form.
const SETTINGS_WINDOW_W: f32 = 620.0;
const SETTINGS_WINDOW_H: f32 = 680.0;

/// The settings window's platform id, 0 when it is not open.
static SETTINGS_WINDOW_ID: AtomicU64 = AtomicU64::new(0);
/// A settings window was requested but its builder has not run yet.
static SETTINGS_WINDOW_OPENING: AtomicBool = AtomicBool::new(false);

/// The separate settings window. It holds the shared shell entity and
/// re-renders whenever that shell changes (tab, setting, dark mode).
struct SettingsWindow {
    shell: Entity<Shell>,
    _shell_observer: Subscription,
}

impl SettingsWindow {
    fn new(shell: Entity<Shell>, cx: &mut Context<Self>) -> Self {
        let shell_observer = cx.observe(&shell, |_, _, cx| cx.notify());
        Self {
            shell,
            _shell_observer: shell_observer,
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.shell.read(cx).simple_tab_label();
        window.set_window_title(title);
        self.shell
            .update(cx, |shell, cx| shell.settings_window_content(window, cx))
    }
}

/// Opens the settings window, or brings the existing one to the front.
pub(crate) fn open(shell: Entity<Shell>, cx: &mut App) {
    if SETTINGS_WINDOW_OPENING.load(Ordering::Relaxed) {
        return;
    }
    let id = SETTINGS_WINDOW_ID.load(Ordering::Relaxed);
    if id != 0 {
        if let Some(handle) = cx
            .windows()
            .into_iter()
            .find(|window| window.window_id().as_u64() == id)
        {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
            return;
        }
        // The traffic light closed it since the id was recorded.
        SETTINGS_WINDOW_ID.store(0, Ordering::Relaxed);
    }

    let bounds = Bounds::centered(None, size(px(SETTINGS_WINDOW_W), px(SETTINGS_WINDOW_H)), cx);
    // No native title bar and no maximize/resize: the tab bar is the header,
    // with only the traffic-light buttons floating over its top-left corner.
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: None,
        is_resizable: false,
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(10.), px(13.))),
        }),
        ..Default::default()
    };
    SETTINGS_WINDOW_OPENING.store(true, Ordering::Relaxed);
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| SettingsWindow::new(shell, cx));
        SETTINGS_WINDOW_ID.store(
            window.window_handle().window_id().as_u64(),
            Ordering::Relaxed,
        );
        SETTINGS_WINDOW_OPENING.store(false, Ordering::Relaxed);
        let title = view.read(cx).shell.read(cx).simple_tab_label();
        window.set_window_title(title);
        view
    });
    cx.spawn(async move |_| {
        if let Err(error) = task.await {
            SETTINGS_WINDOW_OPENING.store(false, Ordering::Relaxed);
            eprintln!("could not open the settings window: {error}");
        }
    })
    .detach();
}

/// Closes the settings window if it is open (used when switching to the
/// transitional advanced settings page in the main window).
pub(crate) fn close(cx: &mut App) {
    let id = SETTINGS_WINDOW_ID.swap(0, Ordering::Relaxed);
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

/// Brings the main window back to the front after the settings window closes.
pub(crate) fn activate_main(cx: &mut App) {
    if crate::is_main_window_hidden() {
        return;
    }
    let id = crate::MAIN_WINDOW_ID.load(Ordering::Relaxed);
    if let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
}
