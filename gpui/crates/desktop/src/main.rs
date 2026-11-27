//! Mister Download Manager (GPUI) — the desktop program.
//!
//! For now this only opens the window. The platform shell (tray, single
//! instance, Dock progress, Finder events) moves in from the egui program's
//! `unix.rs` during M1.

fn main() {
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
    });
}
