//! Mister Download Manager (GPUI) — the desktop program.
//!
//! One copy runs at a time. A second launch hands its command line to the
//! first and leaves: `misterdownloadmanager-gpui <url>` starts a download in
//! the window that is already open. The platform shell (tray, Dock progress,
//! Finder events) moves in from the egui program's `unix.rs` during M1.

mod single_instance;

use single_instance::Message;

/// The first argument that looks like a web address, if any.
fn link_from_args() -> Option<String> {
    std::env::args().skip(1).find(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    })
}

fn main() {
    mdm_core::crash::install();
    let message = match link_from_args() {
        Some(url) => Message::Download(url),
        None => Message::Wake,
    };
    let Some(instance) = single_instance::Instance::claim(&message) else {
        eprintln!("another copy is already running; handing it the link");
        return;
    };

    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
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
        })
        .detach();
        mdm_ui::open_main_window(cx);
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
                    Some(Message::Wake) => cx.update(|app| app.activate(true)),
                    Some(Message::Download(url)) => {
                        mdm_ui::queue_link(url);
                        cx.update(|app| app.activate(true));
                    }
                    None => {}
                }
            }
        })
        .detach();
    });
}
