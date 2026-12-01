//! Mister Download Manager's GPUI interface.
//!
//! The shape is fixed from here on (PLAN.md §2): one window, one sidebar, and a
//! route in the content area. [`shell`] holds the window and its state, and
//! owns its two features as submodules: `shell::downloads` (the list) and
//! `shell::settings` (the preferences pages). [`theme`] holds the tokens.
//! Nothing else opens a window.

mod shell;
mod theme;

pub use shell::{Route, Section, Shell};
pub use theme::Tokens;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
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

/// The download runtime's handle, published when the shell is built so the
/// desktop entry point can start the remote server on the same threads.
static RUNTIME: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Start the HTTPS remote page on the app's download runtime. Safe to call
/// once the main window has opened.
pub fn start_remote(sink: mdm_ipc::Sink) {
    let Some(handle) = RUNTIME.get() else {
        return;
    };
    let settings = mdm_core::settings::load().unwrap_or_default();
    mdm_core::remote::start(handle, sink, &settings);
}

/// The window's default size, in logical pixels.
const WINDOW_W: f32 = 1180.0;
const WINDOW_H: f32 = 760.0;
/// The narrowest window that still shows every download column: the sidebar,
/// the fixed lanes, and the file name's minimum width.
pub(crate) const WINDOW_MIN_W: f32 = 1080.0;
const WINDOW_MIN_H: f32 = 520.0;

/// The kit puts macOS traffic lights 9px from the window edge. Give them the
/// usual desktop inset instead, while keeping the bar's 80px reserved lane.
#[cfg(target_os = "macos")]
fn traffic_light_x() -> Pixels {
    px(16.0)
}

/// The kit centres macOS traffic lights in a 34px bar. Shift them down by
/// half the extra height of ours so they share the controls' centre line.
#[cfg(target_os = "macos")]
fn traffic_light_y() -> Pixels {
    px(9.0) + (theme::layout::TITLE_H - px(34.0)) * 0.5
}

/// Opens the main window. Call after [`gpui_kit::init`].
pub fn open_main_window(cx: &mut App) {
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
        Some((x, y, w, h)) if settings.restore_window && w >= WINDOW_MIN_W && h >= WINDOW_MIN_H => {
            Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
        }
        _ => Bounds::centered(None, size(px(WINDOW_W), px(WINDOW_H)), cx),
    };
    let titlebar = TitleBar::title_bar_options();
    #[cfg(target_os = "macos")]
    let titlebar = TitlebarOptions {
        traffic_light_position: Some(point(traffic_light_x(), traffic_light_y())),
        ..titlebar
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(WINDOW_MIN_W), px(WINDOW_MIN_H))),
        titlebar: Some(titlebar),
        ..TitleBar::window_options()
    };
    let (window, view) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Shell::new(window, cx))
    })
    .expect("could not open the main window");
    let _ = RUNTIME.set(view.read(cx).runner_handle());

    // The downloads list takes the keys from the start, as a list view does —
    // otherwise the first arrow key goes nowhere until the user clicks a row.
    window
        .update(cx, |_, window, cx| {
            let focus = view.read(cx).focus_handle();
            window.focus(&focus, cx);
        })
        .expect("could not focus the downloads list");
}

#[cfg(test)]
mod tests {
    use super::shell::{SUGGESTED_STEM_MAX, file_stem, suggested_filename};
    use gpui_kit::px;

    #[cfg(target_os = "macos")]
    #[test]
    fn traffic_lights_share_the_title_bar_centre_line() {
        assert_eq!(super::traffic_light_y(), px(20.0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn traffic_lights_keep_a_comfortable_left_inset() {
        assert_eq!(super::traffic_light_x(), px(16.0));
    }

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
