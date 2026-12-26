//! Development outlines for [GPUI](https://crates.io/crates/gpui) applications:
//! a 1px red stroke along every element's bounds, so a screen's skeleton —
//! what sits where, what is misaligned, which wrapper is a wrapper at all —
//! can be reviewed at a glance instead of element by element.
//!
//! This is gpui's own `DebugBelow`: it strokes each element in `Style::paint`
//! *before* that element's background, so a box with an opaque fill hides the
//! stroke over itself and what stays visible is mostly the containers that
//! paint nothing. gpui draws it in red, its colour is not configurable, and it
//! exists in debug builds only — a release build has none of that code.
//!
//! Nothing here changes layout: it only asks gpui to draw what it was already
//! about to draw, with a stroke.
//!
//! # Use
//!
//! ```ignore
//! // Once, where the view is built (a `Context<_>` of any view type).
//! gpui_outline::setup(cx, gpui_outline::from_env("MYAPP_OUTLINE"));
//! ```
//!
//! `MYAPP_OUTLINE=1` outlines, `0` or nothing does not. That is the whole
//! integration: no element goes into the view.

use gpui::*;

/// Turns the outlines on, or off.
///
/// Call it once, where the view is constructed. With gpui's `DebugBelow` set,
/// every element strokes its own bounds before painting its background (debug
/// builds; gpui also prints the hovered element's id, as it does for any use of
/// that flag). Release builds have no such code and this changes nothing.
pub fn setup<V: 'static>(cx: &mut Context<V>, on: bool) {
    // Only in debug builds does gpui have the global at all; `remove_global`
    // panics when there is none, and "off" is the ordinary launch.
    #[cfg(debug_assertions)]
    if on {
        cx.set_global(DebugBelow);
    } else if cx.has_global::<DebugBelow>() {
        cx.remove_global::<DebugBelow>();
    }

    #[cfg(not(debug_assertions))]
    let _ = (cx, on);
}

/// The switch as an application's environment asks for it, so the variable can
/// carry the application's name: unset, empty or `0` is off, anything else on.
pub fn from_env(var: &str) -> bool {
    !matches!(std::env::var(var).unwrap_or_default().trim(), "" | "0")
}