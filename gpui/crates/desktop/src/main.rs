//! Mister Download Manager (GPUI) — the desktop program.
//!
//! One copy runs at a time. A second launch hands its command line to the
//! first and leaves: `misterdownloadmanager-gpui <url>` starts a download in
//! the window that is already open. The platform shell (tray, Dock progress,
//! Finder events) moves in from the egui program's `unix.rs` during M1.

mod helper;
mod register;
mod single_instance;

use gpui_kit::App;
use single_instance::Message;

/// Restore the window when the process is alive but has none.
///
/// On macOS closing the last window leaves the app running; clicking the Dock
/// icon, a second launch, or the browser's "Open Mister Download Manager"
/// button all wake this process. `activate` alone only focuses an app with no
/// windows, so the shell has to open one again.
fn wake_window(cx: &mut App) {
    if cx.windows().is_empty() {
        mdm_ui::open_main_window(cx);
    } else {
        cx.activate(true);
    }
}

/// Commands handled before the GPUI app starts. Native messaging is a helper
/// mode: no window, no single-instance lock, just stdin/stdout.
fn cli_command() -> Option<Result<(), String>> {
    match std::env::args().nth(1).as_deref() {
        Some("--nmhost") => {
            helper::serve();
            Some(Ok(()))
        }
        Some("--register") => Some(register::register().map(|paths| {
            println!("已注册浏览器扩展联动：\n{paths}");
        })),
        Some("--unregister") => Some(register::unregister().map(|paths| {
            println!("已移除注册表项：\n{paths}");
        })),
        Some("--browser-status") => {
            println!(
                "{}",
                if register::registered() {
                    "已注册"
                } else {
                    "未注册"
                }
            );
            Some(Ok(()))
        }
        _ => None,
    }
}

/// The first argument that looks like a web address, if any.
fn link_from_args() -> Option<String> {
    std::env::args().skip(1).find(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    })
}

fn main() {
    if let Some(result) = cli_command() {
        if let Err(why) = result {
            eprintln!("{why}");
            std::process::exit(1);
        }
        return;
    }
    mdm_core::crash::install();
    // The command line, the MCP server, paired devices and the browser all
    // speak through one channel under this build's data folder.
    mdm_ipc::set_data_dir(mdm_core::store::data_dir());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("mdm-commands".into())
        .spawn(move || {
            for incoming in rx {
                mdm_ui::queue_command(incoming);
            }
        })
        .expect("could not start the command listener");
    let sink = mdm_ipc::Sink::new(tx.clone(), std::sync::Arc::new(|| {}));
    // A rebuild leaves an older copy of the host in ~/.local/bin, which is
    // what the browsers actually launch. Refresh it before anything can ask.
    register::refresh_helper();
    let message = match link_from_args() {
        Some(url) => Message::Download(url),
        None => Message::Wake,
    };
    let Some(instance) = single_instance::Instance::claim(&message) else {
        eprintln!("another copy is already running; handing it the link");
        return;
    };
    // Only the winning process publishes an endpoint. A second launch that
    // lost the lock must not overwrite ipc.json with a channel no one reads.
    if let Err(why) = mdm_ipc::serve(tx, || {}) {
        eprintln!("the command channel could not open: {why}");
    }

    // The icons are files the kit bundles: without an asset source every
    // `Icon` and `svg()` draws nothing, and an icon-only button reads as an
    // empty square.
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    // The platform calls this on macOS when the Dock icon is clicked with no
    // visible window. Register before run: `on_reopen` is a builder method.
    app.on_reopen(|cx| wake_window(cx));
    app.run(|cx| {
        gpui_kit::init(cx);
        // The kit's own components paint from its theme; the interface's tokens
        // point it at this design in one place (theme::apply).
        // Notifications and the Dock need an identity; macOS also wants it for
        // the app's name in the menu bar.
        cx.set_app_identity(
            "com.misterdownloadmanager.gpui",
            "Mister Download Manager",
        );
        cx.activate(true);
        // Leave the browser's helper nothing stale to connect to on quit.
        cx.on_app_quit(|_| async {
            mdm_core::browser_ipc::clear_endpoint();
            mdm_core::remote::stop();
        })
        .detach();
        mdm_ui::open_main_window(cx);
        mdm_ui::start_remote(sink);
        // A first launch with a link: the window is open now, so queue it.
        if let Message::Download(url) = message {
            mdm_ui::queue_link(url);
        }

        // A later launch sends us a message; wake the window and, when it
        // carried a link, let the shell turn it into a download.
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                match instance.take_message() {
                    Some(Message::Wake) => {
                        cx.update(|app| wake_window(app));
                    }
                    Some(Message::Download(url)) => {
                        mdm_ui::queue_link(url);
                        cx.update(|app| wake_window(app));
                    }
                    None => {}
                }
            }
        })
        .detach();
    });
}
