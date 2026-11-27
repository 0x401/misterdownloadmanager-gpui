//! Mister Download Manager (GPUI) — the desktop program.
//!
//! One copy runs at a time: a second launch asks the first to show its window
//! and leaves. The platform shell (tray, Dock progress, Finder events) moves
//! in from the egui program's `unix.rs` during M1.

mod single_instance;

fn main() {
    let Some(instance) = single_instance::Instance::claim() else {
        eprintln!("another copy is already running; asking it to show the window");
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
        mdm_ui::open_main_window(cx);

        // A later launch writes to our socket; bring the window forward.
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if instance.take_wake() {
                    cx.update(|app| app.activate(true));
                }
            }
        })
        .detach();
    });
}
