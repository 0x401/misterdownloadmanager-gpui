//! Mister Download Manager's GPUI interface.
//!
//! The shape is fixed from here on (PLAN.md §2): one window, one sidebar, and a
//! route in the content area. [`shell`] holds the window and its state, and
//! owns its two features as submodules: `shell::downloads` (the list) and
//! `shell::settings` (the preferences pages). [`theme`] holds the tokens.
//! Nothing else opens a window.

mod engine;
mod mini_mode;
mod shell;
mod theme;
mod tray_panel;
mod tray_state;

pub use engine::runtime_handle;
pub use shell::{Route, Section, Shell};
pub use theme::Tokens;
pub use tray_state::TraySnapshot;

use gpui_kit::component::TitleBar;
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

/// Take the panel/mini-mode Pause, Resume and Cancel actions, leaving the
/// rest for a shell. Used while no main window exists.
pub(crate) fn take_hidden_download_actions() -> Vec<TrayAction> {
    let mut list = tray_actions().lock().unwrap_or_else(|e| e.into_inner());
    let mut taken = Vec::new();
    list.retain(|action| {
        if matches!(
            action,
            TrayAction::Pause(_) | TrayAction::Resume(_) | TrayAction::Cancel(_)
        ) {
            taken.push(*action);
            false
        } else {
            true
        }
    });
    taken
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
    tray_state::save();
}

/// Open mini mode (#3056), or bring its window forward when it is open.
pub fn open_mini_mode(cx: &mut App) {
    mini_mode::open_mini_mode(cx);
}

/// Reopen mini mode at startup when it was left open.
pub fn restore_mini_mode(cx: &mut App) {
    mini_mode::restore_mini_mode(cx);
}

/// A window closed by the platform: true when it was mini mode's.
pub fn mini_window_closed(id: u64) -> bool {
    mini_mode::mini_window_closed(id)
}

/// The program is quitting: keep mini mode's open state for the next start.
pub fn prepare_quit() {
    mini_mode::app_quit();
}

/// Show the main window: open it again when it was closed to the menu bar,
/// else bring the open one to the front.
pub fn show_main_window(cx: &mut App) {
    if !has_main_window() {
        open_main_window(cx);
    } else {
        let id = MAIN_WINDOW_ID.load(Ordering::Relaxed);
        if let Some(handle) = cx
            .windows()
            .into_iter()
            .find(|window| window.window_id().as_u64() == id)
        {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
    }
    cx.activate(true);
}

/// Start the HTTPS remote page on the process-wide download runtime. The
/// runtime lives in [`engine`], not in the window, so it survives a window
/// closing and reappearing.
pub fn start_remote(sink: mdm_ipc::Sink) {
    let settings = mdm_core::settings::load().unwrap_or_default();
    mdm_core::remote::start(&runtime_handle(), sink, &settings);
}

/// The window's default size, in logical pixels.
const WINDOW_W: f32 = 1180.0;
const WINDOW_H: f32 = 760.0;
/// The narrowest window that still shows every download column: the sidebar,
/// the fixed lanes, and the file name's minimum width.
pub(crate) const WINDOW_MIN_W: f32 = 1136.0;
const WINDOW_MIN_H: f32 = 520.0;

/// The main window's platform id, 0 when it has no window. The menu-bar icon
/// and Dock reopen need to tell it from the small downloads panel.
static MAIN_WINDOW_ID: AtomicU64 = AtomicU64::new(0);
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
        true
    } else {
        false
    }
}

/// Hide the main window by closing it. The engines are process-wide, so the
/// downloads carry on and a click on the icon opens the list again.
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
        .update(cx, |_, window, _| window.remove_window())
        .is_ok();
    if closed {
        MAIN_WINDOW_ID.store(0, Ordering::Relaxed);
    }
    closed
}

/// Open the small downloads panel under the menu-bar icon. Returns false if
/// one is already open.
pub fn toggle_tray_panel(cx: &mut App, anchor: Option<(f32, f32)>) -> bool {
    tray_panel::toggle(cx, anchor)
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
    let bounds = match settings.window {
        Some((x, y, w, h)) if w >= WINDOW_MIN_W && h >= WINDOW_MIN_H => {
            Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
        }
        _ => Bounds::centered(None, size(px(WINDOW_W), px(WINDOW_H)), cx),
    };
    let titlebar = TitleBar::title_bar_options();

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(WINDOW_MIN_W), px(WINDOW_MIN_H))),
        titlebar: Some(titlebar),
        ..TitleBar::window_options()
    };
    // `open_window` resolves on the foreground executor, so the builder runs
    // after this call returns: record the window as soon as it exists there,
    // and give the list the keys before its first frame.
    MAIN_WINDOW_OPENING.store(true, Ordering::Relaxed);
    let task = gpui_kit::open_window(options, cx, |window, cx| {
        let view = cx.new(|cx| Shell::new(window, cx));
        MAIN_WINDOW_ID.store(
            window.window_handle().window_id().as_u64(),
            Ordering::Relaxed,
        );
        MAIN_WINDOW_OPENING.store(false, Ordering::Relaxed);
        // The downloads list takes the keys from the start, as a list view
        // does — otherwise the first arrow key goes nowhere until the user
        // clicks a row.
        let focus = view.read(cx).focus_handle();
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
