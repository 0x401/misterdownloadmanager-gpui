//! Native Win32 window state the GPUI window API does not expose.
//!
//! Windows has no "order out" call: hiding the window to the notification
//! area is `ShowWindow(hwnd, SW_HIDE)` and bringing it back is
//! `ShowWindow(..., SW_SHOWNORMAL)` (restoring it first if it was minimized)
//! plus `SetForegroundWindow`. The window's handle is GPUI's own (`HWND` from
//! the raw window handle), and every call runs on the main thread where the
//! window lives.

#![allow(unsafe_code)]

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, SW_HIDE, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, ShowWindowAsync,
};

fn native_window(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

/// Whether Windows has this window in the minimized state.
pub(crate) fn is_minimized(window: &Window) -> bool {
    let Some(hwnd) = native_window(window) else {
        return false;
    };
    // SAFETY: `hwnd` is the live window handle GPUI gave us, called on the
    // main thread.
    unsafe { IsIconic(hwnd) != 0 }
}

/// Take the window out of the taskbar's minimized state before showing it.
pub(crate) fn deminiaturize(window: &Window) {
    if let Some(hwnd) = native_window(window)
        && is_minimized(window)
    {
        // SAFETY: as above; SW_RESTORE un-minimizes the window.
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
        }
    }
}

/// Hide the window to the notification area without closing it: the shell
/// stays alive (its tick keeps watching the clipboard and the command
/// channel) and the same window comes back with [`show`].
pub(crate) fn hide(window: &Window) {
    let Some(hwnd) = native_window(window) else {
        return;
    };
    // SAFETY: `hwnd` is GPUI's live window handle.
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}

/// Bring a window hidden with [`hide`] back and make it the foreground window.
/// A window that was minimized before it was hidden comes out of the
/// taskbar's minimized state first.
pub(crate) fn show(window: &Window) {
    deminiaturize(window);
    let Some(hwnd) = native_window(window) else {
        return;
    };
    // SAFETY: `hwnd` is GPUI's live window handle. `ShowWindowAsync` only
    // posts the show request, so a window shown from another process's
    // message (a second launch) never blocks waiting on this thread.
    unsafe {
        ShowWindowAsync(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}