//! Mister Download Manager (GPUI) — the desktop program.
//!
//! One copy runs at a time. A second launch hands its command line to the
//! first and leaves: `misterdownloadmanager-gpui <url>` starts a download in
//! the window that is already open. The platform shell (tray, Dock progress,
//! Finder events) moves in from the egui program's `unix.rs` during M1.

mod helper;
mod register;
mod single_instance;

use single_instance::Message;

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

    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        // The kit's Button/other components paint from its own theme. Align
        // its accents with our interface tokens so a primary button is the
        // same blue as the rest of the window.
        gpui_kit::component::theme::Theme::update(cx, |theme| {
            let blue = gpui_kit::rgb(0x185fa5).into();
            theme.colors.primary = blue;
            theme.colors.primary_hover = gpui_kit::rgb(0x1470c0).into();
            theme.colors.primary_active = gpui_kit::rgb(0x0f5494).into();
            theme.colors.accent = blue;
            // Buttons paint from their own button_* colors, not from primary.
            theme.colors.button_primary = blue;
            theme.colors.button_primary_hover = gpui_kit::rgb(0x1470c0).into();
            theme.colors.button_primary_active = gpui_kit::rgb(0x0f5494).into();
            theme.colors.button_primary_foreground = gpui_kit::rgb(0xffffff).into();
        });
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
