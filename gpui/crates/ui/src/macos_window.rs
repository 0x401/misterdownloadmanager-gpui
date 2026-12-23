//! Native AppKit window state the GPUI window API does not expose.
//!
//! GPUI reports occlusion (which includes a covered window), not whether the
//! user pressed the yellow minimize button. The window handle is the view
//! AppKit gave GPUI, so its `window` answers `isMiniaturized` directly; the
//! only unsafe is sending those two messages to AppKit on the main thread.

#![allow(unsafe_code)]

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn native_window(window: &Window) -> Option<*mut objc2::runtime::AnyObject> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: GPUI's macOS backend exposes its NSView as the raw handle, and
    // all callers run on the main thread where AppKit objects live.
    unsafe {
        let view = handle
            .ns_view
            .as_ptr()
            .cast::<objc2::runtime::AnyObject>();
        let ns_window: *mut objc2::runtime::AnyObject = objc2::msg_send![view, window];
        (!ns_window.is_null()).then_some(ns_window)
    }
}

/// Whether AppKit has this window in the Dock's minimized state.
pub(crate) fn is_minimized(window: &Window) -> bool {
    let Some(ns_window) = native_window(window) else {
        return false;
    };
    // SAFETY: `isMiniaturized` is a BOOL getter on the window.
    unsafe {
        let minimized: objc2::runtime::Bool = objc2::msg_send![ns_window, isMiniaturized];
        minimized.as_bool()
    }
}

/// Take the window out of the Dock's minimized strip before closing it.
pub(crate) fn deminiaturize(window: &Window) {
    let Some(ns_window) = native_window(window) else {
        return;
    };
    // SAFETY: `deminiaturize:` is an NSWindow method and nil is its documented
    // sender for programmatic restoration.
    unsafe {
        let _: () = objc2::msg_send![
            ns_window,
            deminiaturize: std::ptr::null_mut::<objc2::runtime::AnyObject>()
        ];
    }
}

/// Hide the window to the menu-bar icon without closing it: the shell stays
/// alive (its tick keeps watching the clipboard and the command channel) and
/// the same window comes back with [`show`].
pub(crate) fn hide(window: &Window) {
    let Some(ns_window) = native_window(window) else {
        return;
    };
    // SAFETY: `orderOut:` is an NSWindow method; nil is its documented sender.
    unsafe {
        let _: () = objc2::msg_send![
            ns_window,
            orderOut: std::ptr::null_mut::<objc2::runtime::AnyObject>()
        ];
    }
}

/// Bring a window hidden with [`hide`] back and make it key. A window that
/// was minimized before it was hidden comes out of the Dock's minimized strip
/// first.
pub(crate) fn show(window: &Window) {
    if is_minimized(window) {
        deminiaturize(window);
    }
    let Some(ns_window) = native_window(window) else {
        return;
    };
    // SAFETY: `makeKeyAndOrderFront:` is an NSWindow method; nil is its
    // documented sender.
    unsafe {
        let _: () = objc2::msg_send![
            ns_window,
            makeKeyAndOrderFront: std::ptr::null_mut::<objc2::runtime::AnyObject>()
        ];
    }
}
