//! Mister Download Manager's GPUI interface.
//!
//! The shape is fixed from here on (PLAN.md §2): one window, one sidebar, and a
//! route in the content area. [`shell`] holds the window and its state, and
//! owns its two features as submodules: `shell::downloads` (the list) and
//! `shell::settings` (the preferences pages). [`theme`] holds the tokens.
//! The Thunder-style simplified settings open in their own window.

mod add_window;
mod assets;
mod canvas;
mod engine;
#[cfg(target_os = "macos")]
mod macos_window;
mod settings_window;
mod shell;
mod theme;
mod tray_state;
#[cfg(windows)]
mod windows_shell;
#[cfg(windows)]
mod windows_titlebar;
#[cfg(windows)]
mod windows_window;

pub use assets::AppAssets;
pub use engine::runtime_handle;
pub use shell::{Route, Shell};
pub use theme::Tokens;
pub use tray_state::TraySnapshot;

use gpui_kit::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Links handed to us from outside (a second launch, the command line) and
/// waiting for the shell's next tick to become real downloads.
static INCOMING: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn incoming() -> &'static Mutex<Vec<String>> {
    INCOMING.get_or_init(|| Mutex::new(Vec::new()))
}

/// Queue a link for the running window. Called by the desktop shell when a
/// second launch hands one over.
pub fn queue_link(url: impl Into<String>) {
    if let Ok(mut links) = incoming().lock() {
        links.push(url.into());
    }
}

/// Take the links queued since the last tick.
pub fn take_links() -> Vec<String> {
    incoming()
        .lock()
        .map(|mut links| std::mem::take(&mut *links))
        .unwrap_or_default()
}

/// Commands from the shared IPC channel: the CLI, MCP, paired devices and a
/// second launch's automation requests. The listener thread hands them here;
/// the shell reads them on its next tick, where it can safely change the list.
static COMMANDS: OnceLock<Mutex<Vec<mdm_ipc::Incoming>>> = OnceLock::new();

fn commands() -> &'static Mutex<Vec<mdm_ipc::Incoming>> {
    COMMANDS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn queue_command(command: mdm_ipc::Incoming) {
    if let Ok(mut list) = commands().lock() {
        list.push(command);
    }
}

pub fn take_commands() -> Vec<mdm_ipc::Incoming> {
    commands()
        .lock()
        .map(|mut list| std::mem::take(&mut *list))
        .unwrap_or_default()
}

/// Whether commands wait for a shell to read them. With the list closed to the
/// menu-bar icon there is none: the desktop opens a window for them, as a
/// second launch does, instead of letting a browser's download sit unread.
pub fn has_queued_commands() -> bool {
    commands().lock().is_ok_and(|list| !list.is_empty())
}

/// A command from the macOS menu-bar icon. The icon lives for the whole
/// process, so it cannot call a window's method directly: the desktop shell
/// queues the intent and the next shell tick carries it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    AddUrl,
    Batch,
    /// File → "Open torrent file" (#3077): several `.torrent` files at once.
    OpenTorrent,
    BatchClipboard,
    Limiter(bool),
    Scheduler,
    StartQueue,
    StopQueue,
    Options,
    Exit,
    ShowDownload(u64),
    Pause(u64),
    Resume(u64),
    Cancel(u64),
}

static TRAY_ACTIONS: OnceLock<Mutex<Vec<TrayAction>>> = OnceLock::new();

fn tray_actions() -> &'static Mutex<Vec<TrayAction>> {
    TRAY_ACTIONS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Queue a menu-bar command for the shell's next tick.
pub fn queue_tray_action(action: TrayAction) {
    if let Ok(mut list) = tray_actions().lock() {
        list.push(action);
    }
}

/// Take the menu-bar commands since the last tick.
pub fn take_tray_actions() -> Vec<TrayAction> {
    tray_actions()
        .lock()
        .map(|mut list| std::mem::take(&mut *list))
        .unwrap_or_default()
}

/// Publish the list's figures for the menu-bar icon.
pub fn publish_tray_snapshot(tasks: &[mdm_core::Task], settings: &mdm_core::Settings) {
    tray_state::publish(tasks, settings);
}

/// A copy of the figures for the menu-bar icon.
pub fn tray_snapshot() -> TraySnapshot {
    tray_state::snapshot()
}

/// Refresh and persist the figures while no window is open.
pub fn poll_hidden_engines() {
    tray_state::poll_hidden_engines();
}

/// Save the list before quitting from the menu.
pub fn save_tray_snapshot() {
    // The review canvas's rows are mock ones: quitting it must not put them
    // where the real list lives.
    if canvas::is_canvas() {
        return;
    }
    tray_state::save();
}

/// Start the HTTPS remote page on the process-wide download runtime. The
/// runtime lives in [`engine`], not in the window, so it survives a window
/// closing and reappearing.
pub fn start_remote(sink: mdm_ipc::Sink) {
    let settings = mdm_core::settings::load().unwrap_or_default();
    mdm_core::remote::start(&runtime_handle(), sink, &settings);
}

/// The window's default size, in logical pixels: Thunder's 1120x700.
const WINDOW_W: f32 = 1120.0;
const WINDOW_H: f32 = 700.0;
/// The minimum window size, measured on Thunder: its contentMinSize is its
/// default 1120x700 (clamps both 600x400 and 300x780 writes to this frame).
pub(crate) const WINDOW_MIN_W: f32 = 1120.0;
const WINDOW_MIN_H: f32 = 700.0;

/// The main window's platform id, 0 when it has no window. The menu-bar icon
/// and Dock reopen need to tell it from the small downloads panel.
static MAIN_WINDOW_ID: AtomicU64 = AtomicU64::new(0);
/// The main window was hidden to the menu-bar icon (ordered out without
/// closing), so the shell and its clipboard watch keep running.
static MAIN_WINDOW_HIDDEN: AtomicBool = AtomicBool::new(false);
/// A main window has been asked for but its builder has not run yet:
/// `open_window` opens asynchronously, so a second request before then would
/// stack another window unless it counts as open already.
static MAIN_WINDOW_OPENING: AtomicBool = AtomicBool::new(false);

/// Is the main window open, whether or not another popup has the focus?
pub fn has_main_window() -> bool {
    MAIN_WINDOW_ID.load(Ordering::Relaxed) != 0 || MAIN_WINDOW_OPENING.load(Ordering::Relaxed)
}

/// Forget a window that the platform just closed.
pub fn clear_main_window(id: u64) -> bool {
    if MAIN_WINDOW_ID.load(Ordering::Relaxed) == id {
        MAIN_WINDOW_ID.store(0, Ordering::Relaxed);
        MAIN_WINDOW_HIDDEN.store(false, Ordering::Relaxed);
        true
    } else {
        false
    }
}

/// Whether the main window is currently hidden in the menu-bar icon (still
/// open as a window, so its shell keeps ticking).
pub fn is_main_window_hidden() -> bool {
    MAIN_WINDOW_HIDDEN.load(Ordering::Relaxed)
}

/// Hide the main window to the notification area (the minimize button while
/// "Minimize to the notification area" is on, or the traffic light while
/// "Keep running when closing the window" is on). The window stays alive but
/// ordered out, so the shell keeps ticking for the clipboard, the command
/// channel and running downloads; [`show_main_window`] brings the same window
/// back without rebuilding the list.
pub(crate) fn close_main_window_to_tray(window: &mut Window) {
    #[cfg(target_os = "macos")]
    macos_window::hide(window);
    #[cfg(windows)]
    windows_window::hide(window);
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = window;
    MAIN_WINDOW_HIDDEN.store(true, Ordering::Relaxed);
}

/// Hide the main window to the menu-bar icon. The window is ordered out, not
/// closed: the engines and the clipboard watch go on and the icon brings the
/// same list back.
pub fn close_main_window(cx: &mut App) -> bool {
    let id = MAIN_WINDOW_ID.load(Ordering::Relaxed);
    let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|w| w.window_id().as_u64() == id)
    else {
        MAIN_WINDOW_ID.store(0, Ordering::Relaxed);
        return false;
    };
    let closed = handle
        .update(cx, |_, window, _| close_main_window_to_tray(window))
        .is_ok();
    closed
}

/// Shows the main window: brings a window hidden to the notification area
/// back, or opens one when the process has none. Also raises the app.
pub fn show_main_window(cx: &mut App) {
    if !has_main_window() {
        open_main_window(cx);
        return;
    }
    let id = MAIN_WINDOW_ID.load(Ordering::Relaxed);
    if let Some(handle) = cx
        .windows()
        .into_iter()
        .find(|window| window.window_id().as_u64() == id)
    {
        let _ = handle.update(cx, |_, window, _| {
            #[cfg(target_os = "macos")]
            macos_window::show(window);
            #[cfg(windows)]
            windows_window::show(window);
            window.activate_window();
        });
        MAIN_WINDOW_HIDDEN.store(false, Ordering::Relaxed);
    }
    cx.activate(true);
}

/// Whether a window with this id still exists (the panel closes itself on
/// focus loss, so the icon cannot keep its handle).
pub fn has_window(id: u64, cx: &mut App) -> bool {
    cx.windows()
        .into_iter()
        .any(|window| window.window_id().as_u64() == id)
}

/// Opens the main window. Call after [`gpui_kit::init`].
pub fn open_main_window(cx: &mut App) {
    if has_main_window() {
        show_main_window(cx);
        return;
    }
    // The kit's components paint from its own theme: point it at this design
    // before the first frame, so a menu or an input never flashes the library's
    // greys.
    theme::apply(cx, theme::dark_from_env());
    // Where the window was last time, if it was saved and still sensible.
    let settings = mdm_core::settings::load().unwrap_or_default();
    // The interface's language: the one chosen last time, else the system's.
    mdm_core::i18n::set_lang(settings.lang.as_deref());
    // Window geometry is passed to the platform in screen pixels — one of the
    // documented px() exceptions in the design guide (§Zoom), not interface
    // layout. Everything inside the window uses the rem scale.
    // The review canvas (`MDM_CANVAS=1`) opens at a size that holds one
    // 1120-wide frame, not at the list's saved geometry.
    let bounds = if canvas::is_canvas() {
        Bounds::centered(None, size(px(1520.), px(980.)), cx)
    } else {
        match settings.window {
            Some((x, y, w, h)) if w >= WINDOW_MIN_W && h >= WINDOW_MIN_H => {
                Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
            }
            _ => Bounds::centered(None, size(px(WINDOW_W), px(WINDOW_H)), cx),
        }
    };
    // A transparent, native titlebar: the traffic lights sit over the full-height
    // sidebar and AppKit keeps dragging and double-click zoom on the top strip.
    // Windows: the caption is drawn by the interface (windows_titlebar.rs), so
    // the platform keeps the bar hidden; the title still names the window to
    // the taskbar and Alt+Tab.
    #[cfg(windows)]
    let titlebar = {
        let mut options = gpui_kit::component::TitleBar::title_bar_options();
        options.title = Some(SharedString::from("Mister Download Manager"));
        options.traffic_light_position = None;
        options
    };
    #[cfg(not(windows))]
    let titlebar = gpui_kit::component::TitleBar::title_bar_options();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(WINDOW_MIN_W), px(WINDOW_MIN_H))),
        titlebar: Some(titlebar),
        // The sidebar paints a translucent tint over this blurred backdrop;
        // the content column covers its own area with the opaque canvas.
        #[cfg(target_os = "macos")]
        window_background: WindowBackgroundAppearance::Blurred,
        ..Default::default()
    };
    // `open_window` resolves on the foreground executor, so the builder runs
    // after this call returns: record the window as soon as it exists there,
    // and give the list the keys before its first frame.
    MAIN_WINDOW_OPENING.store(true, Ordering::Relaxed);
    let task = gpui_kit::open_window(options, cx, |window, cx| {
        let shell = cx.new(|cx| Shell::new(window, cx));
        // The window's root view is the canvas's: with `MDM_CANVAS` set it lays
        // every surface out on one page, otherwise it simply draws the shell.
        let view = cx.new(|cx| canvas::Canvas::new(shell.clone(), cx));
        MAIN_WINDOW_ID.store(
            window.window_handle().window_id().as_u64(),
            Ordering::Relaxed,
        );
        MAIN_WINDOW_HIDDEN.store(false, Ordering::Relaxed);
        MAIN_WINDOW_OPENING.store(false, Ordering::Relaxed);
        // The downloads list takes the keys from the start, as a list view
        // does — otherwise the first arrow key goes nowhere until the user
        // clicks a row.
        let focus = shell.read(cx).focus_handle();
        window.focus(&focus, cx);
        view
    });
    cx.spawn(async move |_| {
        if let Err(error) = task.await {
            MAIN_WINDOW_OPENING.store(false, Ordering::Relaxed);
            eprintln!("could not open the main window: {error}");
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::shell::{file_stem, suggested_filename, SUGGESTED_STEM_MAX};

    #[test]
    fn file_stem_drops_one_extension_only() {
        assert_eq!(file_stem("video.mp4"), "video");
        assert_eq!(file_stem("a.b.c.mp4"), "a.b.c");
        assert_eq!(file_stem("no_extension"), "no_extension");
        // Already-stacked names from an earlier bug heal in one step.
        assert_eq!(file_stem("title.mp4.mp4.mp3"), "title");
    }

    #[test]
    fn switching_quality_does_not_stack_extensions() {
        let name = suggested_filename("一个视频标题", "mp4");
        assert!(name.ends_with(".mp4"));
        assert_eq!(file_stem(&name), "一个视频标题");
        let next = format!("{}.{}", file_stem(&name), "m4a");
        assert_eq!(next, "一个视频标题.m4a");
        let again = format!("{}.{}", file_stem(&next), "mp4");
        assert_eq!(again, "一个视频标题.mp4");
    }

    #[test]
    fn suggested_name_caps_the_title() {
        let long = "标".repeat(200);
        let name = suggested_filename(&long, "mp4");
        let stem = &name[..name.len() - ".mp4".len()];
        assert_eq!(stem.chars().count(), SUGGESTED_STEM_MAX);
        assert!(name.ends_with(".mp4"));
    }
}
