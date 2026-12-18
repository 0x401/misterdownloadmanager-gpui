//! Mister Download Manager (GPUI) — the desktop program.
//!
//! One copy runs at a time. A second launch hands its command line to the
//! first and leaves: `misterdownloadmanager <url>` starts a download in
//! the window that is already open. The platform shell (tray, Dock progress,
//! Finder events) moves in from the egui program's `unix.rs` during M1.

mod hotkey;
mod register;
mod single_instance;
mod tray;

use gpui_kit::App;
use single_instance::Message;
use tray::TrayCmd;

/// Show or hide the main window, as the shortcut of Options → General does:
/// hidden, it is the whole program that steps out of the way (its downloads go
/// on), and the next press brings the window back.
fn toggle_window(hidden: &mut bool, cx: &mut App) {
    if *hidden || !mdm_ui::has_main_window() {
        if !mdm_ui::has_main_window() {
            mdm_ui::open_main_window(cx);
        }
        cx.activate(true);
        *hidden = false;
        return;
    }
    cx.hide();
    *hidden = true;
}

/// Restore the window when the process is alive but has none.
///
/// On macOS closing the last window leaves the app running; clicking the Dock
/// icon, a second launch, or the browser's "Open Mister Download Manager"
/// button all wake this process. `activate` alone only focuses an app with no
/// windows, so the shell has to open one again.
fn wake_window(cx: &mut App) {
    if !mdm_ui::has_main_window() {
        mdm_ui::open_main_window(cx);
    } else {
        cx.activate(true);
    }
}

/// A click on the menu-bar icon: the downloads panel, or show/hide the main
/// window when that original option is turned off.
fn click_tray(anchor: Option<(f32, f32)>, cx: &mut App) {
    let settings = mdm_core::settings::load().unwrap_or_default();
    if settings.tray_panel {
        mdm_ui::toggle_tray_panel(cx, anchor);
        return;
    }
    if mdm_ui::has_main_window() {
        mdm_ui::close_main_window(cx);
    } else {
        mdm_ui::open_main_window(cx);
    }
}

/// Run a menu command. Commands that change the list wake the window first:
/// the shell owns the list and handles them on its next tick.
fn run_tray_command(cmd: TrayCmd, cx: &mut App) {
    match cmd {
        TrayCmd::Show => wake_window(cx),
        // Mini mode opens (or comes to the front) without waking the main window.
        TrayCmd::MiniMode => mdm_ui::open_mini_mode(cx),
        TrayCmd::Exit => {
            mdm_ui::prepare_quit();
            mdm_ui::save_tray_snapshot();
            cx.quit();
        }
        other => {
            let action = match other {
                TrayCmd::AddUrl => mdm_ui::TrayAction::AddUrl,
                TrayCmd::Batch => mdm_ui::TrayAction::Batch,
                TrayCmd::OpenTorrent => mdm_ui::TrayAction::OpenTorrent,
                TrayCmd::BatchClipboard => mdm_ui::TrayAction::BatchClipboard,
                TrayCmd::LimiterOn => mdm_ui::TrayAction::Limiter(true),
                TrayCmd::LimiterOff => mdm_ui::TrayAction::Limiter(false),
                TrayCmd::Scheduler => mdm_ui::TrayAction::Scheduler,
                TrayCmd::StartQueue => mdm_ui::TrayAction::StartQueue,
                TrayCmd::StopQueue => mdm_ui::TrayAction::StopQueue,
                TrayCmd::Options => mdm_ui::TrayAction::Options,
                TrayCmd::ShowDownload(id) => mdm_ui::TrayAction::ShowDownload(id),
                TrayCmd::Show
                | TrayCmd::MiniMode
                | TrayCmd::Click(_)
                | TrayCmd::Exit => unreachable!(),
            };
            wake_window(cx);
            mdm_ui::queue_tray_action(action);
        }
    }
}

/// Commands handled before the GPUI app starts. Native messaging is a helper
/// mode: no window, no single-instance lock, just stdin/stdout.
fn cli_command() -> Option<Result<(), String>> {
    match std::env::args().nth(1).as_deref() {
        Some("--register") => Some(register::register().map(|paths| {
            println!("已注册浏览器扩展联动：\n{paths}");
        })),
        Some("--unregister") => Some(register::unregister().map(|paths| {
            println!("已移除注册表项：\n{paths}");
        })),
        Some("--browser-status") => {
            println!("{}", if register::registered() { "已注册" } else { "未注册" });
            Some(Ok(()))
        }
        _ => None,
    }
}

/// The first argument that looks like a web address, if any.
fn link_from_args() -> Option<String> {
    std::env::args().skip(1).find(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower.starts_with("http://")
            || lower.starts_with("https://")
            // A .torrent opened with MDM (Finder, another program's "Open
            // with", the command line) opens the Add torrent sheet (#3077).
            || (lower.ends_with(".torrent") && std::path::Path::new(arg).is_file())
    })
}

/// `--categories <list>` / `MDM_CATEGORIES`, as upstream's headless mode
/// takes it. The GPUI build accepts it too, so a server-style launch routes
/// extensions into the folders it names.
fn categories_setting() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let given = args.iter().enumerate().find_map(|(i, arg)| {
        if arg == "--categories" {
            args.get(i + 1).cloned()
        } else {
            arg.strip_prefix("--categories=").map(str::to_owned)
        }
    });
    given
        .or_else(|| std::env::var("MDM_CATEGORIES").ok())
        .filter(|value| !value.trim().is_empty())
}

fn main() {
    // The command line, upstream's shape (#25: one download engine shipped, not
    // two): the `misterdownloadmanager-cli` launcher starts this program with
    // `--cli` (or names it in a link), and the commands run here, headless — no
    // window, no single-instance lock, just the shared data folder and the
    // command's exit code.
    if let Some(launch) = mdm_cli::launched(std::env::args_os().collect()) {
        mdm_ipc::set_data_dir(mdm_core::store::data_dir());
        // The commands end with 0 or 1 (`ExitCode::to_u8` is not usable here).
        if mdm_cli::main(launch.args) == std::process::ExitCode::SUCCESS {
            return;
        }
        std::process::exit(1);
    }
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
    let message = match link_from_args() {
        Some(url) => Message::Download(url),
        None => Message::Wake,
    };
    let Some(instance) = single_instance::Instance::claim(&message) else {
        eprintln!("another copy is already running; handing it the link");
        return;
    };
    // One program owns the list: the original app takes the same OS lock, so a
    // launch while the other one runs hands its link over instead of two
    // programs writing one list. The lock is held until this one quits.
    let Some(_lock) = mdm_ipc::instance_lock() else {
        eprintln!("the original app is running; handing it the link");
        single_instance::release();
        single_instance::hand_over(&message);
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
        // The original's own identity: notifications, the Dock and the menu
        // bar name one program, whichever interface is running.
        cx.set_app_identity(
            "io.github.anefzaoui.misterdownloadmanager",
            "Mister Download Manager",
        );
        cx.activate(true);
        // Browser integration, as every start of the original does it: the
        // helper's `--repair` writes a manifest a browser has none of, and
        // leaves the ones that already lead to it. A portable copy writes
        // nothing outside its folder, so it registers nothing either. On a
        // thread of its own, as there: a browser's folders can be slow, and
        // the window must not wait for them.
        if mdm_core::store::portable_dir().is_none() {
            std::thread::Builder::new()
                .name("register-browsers".into())
                .spawn(|| {
                    if let Err(why) = register::repair() {
                        eprintln!("browser integration: {why}");
                    }
                })
                .ok();
        }
        // The platform id goes stale when the traffic light closes the window;
        // the Dock and menu bar must then open a fresh one.
        cx.on_window_closed(|cx, id| {
            if mdm_ui::mini_window_closed(id.as_u64()) {
                return;
            }
            if !mdm_ui::clear_main_window(id.as_u64()) {
                return;
            }
            // The original quits on a plain close when "Keep running when
            // closing the window" is off; the panel closing is not a quit.
            let settings = mdm_core::settings::load().unwrap_or_default();
            if !settings.close_to_tray {
                mdm_ui::save_tray_snapshot();
                cx.quit();
            }
        })
        .detach();
        // Leave the browser's helper nothing stale to connect to on quit.
        cx.on_app_quit(|_| async {
            mdm_ui::prepare_quit();
            mdm_ui::save_tray_snapshot();
            mdm_core::remote::stop();
            mdm_core::aria2::stop();
        })
        .detach();
        let mut settings = mdm_core::settings::load().unwrap_or_default();
        if let Some(spec) = categories_setting() {
            // The flag wins over the saved list, as in upstream's headless
            // mode; save it so the window's shell sees the same categories.
            settings.custom_categories = mdm_core::custom_categories::parse(&spec);
            if let Err(why) = mdm_core::settings::save(&settings) {
                eprintln!("the categories could not be saved: {why}");
            }
        }
        mdm_ui::open_main_window(cx);
        // Mini mode left open last time opens beside the main window (#3056).
        mdm_ui::restore_mini_mode(cx);
        mdm_ui::start_remote(sink.clone());
        // aria2's RPC is a process listener, like the remote page: it keeps
        // answering while the window is closed. Its questions come back over
        // the same command channel, answered by the shell on its next tick.
        mdm_core::aria2::start(&mdm_ui::runtime_handle(), sink, &settings);
        // The menu-bar icon belongs to the process, not to the window: it
        // stays after the traffic light closes the list.
        let mut tray = tray::Tray::new();
        // Upstream's window tests use the same kind of switch to make the
        // menu-bar state observable off-screen: print the native item's frame,
        // and open the panel without having to click the real menu bar.
        if std::env::var_os("MDM_TRAY_DEBUG").is_some() {
            eprintln!(
                "tray icon rect: {:?}",
                tray.as_ref().and_then(|icon| icon.rect())
            );
        }
        if std::env::var_os("MDM_TEST_TRAY_PANEL").is_some() {
            mdm_ui::toggle_tray_panel(cx, None);
        }
        // The shortcut of Options → General belongs to the process, not to the
        // window: it is taken here, re-taken when the settings page changes it,
        // and a press shows or hides the window.
        let (hotkey_tx, hotkey_rx) = std::sync::mpsc::channel();
        let mut hotkey_spec = String::new();
        // Kept for as long as the process runs: dropping one gives its
        // combination back, so replacing it re-takes the shortcut.
        let mut hotkey_hold: Option<hotkey::Registration> = None;
        let mut hidden_by_hotkey = false;
        cx.spawn(async move |cx| loop {
            mdm_ui::poll_hidden_engines();
            let settings = mdm_core::settings::load().unwrap_or_default();
            // A combination changed on the settings page is taken at once, the
            // old one given back first.
            if settings.show_hide_hotkey != hotkey_spec {
                hotkey_spec = settings.show_hide_hotkey.clone();
                // Giving the old combination back before taking the new one.
                drop(hotkey_hold.take());
                hotkey_hold = hotkey::register(&hotkey_spec, hotkey_tx.clone());
            }
            while hotkey_rx.try_recv().is_ok() {
                cx.update(|app| toggle_window(&mut hidden_by_hotkey, app));
            }
            if let Some(icon) = tray.as_mut() {
                let snapshot = mdm_ui::tray_snapshot();
                icon.sync(&snapshot, &settings);
                for cmd in icon.poll() {
                    if let TrayCmd::Click(at) = cmd {
                        // macOS reports a status item's frame in a different
                        // origin from window coordinates; only a click's own
                        // position is safe for placing the panel. With no
                        // position the panel uses the display's top-right.
                        let anchor = at.map(|(x, y)| (x as f32, y as f32));
                        cx.update(|app| {
                            hidden_by_hotkey = false;
                            click_tray(anchor, app);
                        });
                    } else {
                        cx.update(|app| {
                            hidden_by_hotkey = false;
                            run_tray_command(cmd, app);
                        });
                    }
                }
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
        })
        .detach();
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
                // A command with no window to read it — a browser handing a
                // download over after the list was closed to the menu-bar
                // icon — opens one, as a second launch does; the shell then
                // takes it on its first tick.
                if !mdm_ui::has_main_window() && mdm_ui::has_queued_commands() {
                    cx.update(|app| wake_window(app));
                }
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
