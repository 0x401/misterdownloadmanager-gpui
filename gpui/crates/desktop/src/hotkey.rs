//! The global shortcut that shows or hides the window (Options → General).
//!
//! The program registers it for the whole system and is told when it is
//! pressed; the shell writes the combination, [`mdm_core::hotkey`] reads and
//! spells it, and this module takes it with the system. macOS uses Carbon's
//! `RegisterEventHotKey`, the same call the original program uses; Windows
//! uses `RegisterHotKey` on a thread of its own with a message loop, since
//! `WM_HOTKEY` arrives in the queue of the thread that registered it; a
//! system where no shortcut can be taken says so and the settings page greys
//! its box.

use std::sync::mpsc::Sender;

/// A shortcut held for as long as this value lives; dropping it gives the
/// combination back to the system.
pub(crate) struct Registration {
    /// The system's hold on the combination. Kept, never read: dropping it is
    /// what gives the combination back.
    #[cfg(target_os = "macos")]
    _os: Option<macos::HotKey>,
    #[cfg(windows)]
    _os: Option<windows::HotKey>,
}

/// Takes `spec` (empty or unparsable: None) for the whole system, telling
/// `fired` each time it is pressed. A combination another program already
/// holds registers nothing and is reported as taken, for the settings page to
/// say so.
pub(crate) fn register(spec: &str, fired: Sender<()>) -> Option<Registration> {
    if spec.trim().is_empty() {
        mdm_core::hotkey::set_taken(false);
        return None;
    }
    let shortcut = mdm_core::hotkey::Shortcut::parse(spec)?;
    #[cfg(target_os = "macos")]
    {
        let os = macos::HotKey::register(shortcut, fired);
        mdm_core::hotkey::set_taken(os.is_none());
        os.map(|os| Registration { _os: Some(os) })
    }
    #[cfg(windows)]
    {
        let os = windows::HotKey::register(shortcut, fired);
        mdm_core::hotkey::set_taken(os.is_none());
        os.map(|os| Registration { _os: Some(os) })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        // No shortcut is taken here: the settings page greys the box, so this
        // is only reached with a combination the original left saved.
        let _ = fired;
        mdm_core::hotkey::set_taken(false);
        Some(Registration {})
    }
}

/// Carbon's global hotkey: one combination, and an event handler on the
/// application's own event target that says when it is pressed.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos {
    use std::ffi::c_void;
    use std::sync::mpsc::Sender;

    use mdm_core::hotkey::Shortcut;

    type OSStatus = i32;
    type EventTargetRef = *mut c_void;
    type EventHandlerCallRef = *mut c_void;
    type EventRef = *mut c_void;
    type EventHandlerRef = *mut c_void;
    type EventHotKeyRef = *mut c_void;
    type EventHandlerUPP =
        unsafe extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct EventTypeSpec {
        event_class: u32,
        event_kind: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct EventHotKeyID {
        signature: u32,
        id: u32,
    }

    const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
    const HOTKEY_SIGNATURE: u32 = u32::from_be_bytes(*b"MDMH");

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> EventTargetRef;
        fn InstallEventHandler(
            in_target: EventTargetRef,
            in_handler: EventHandlerUPP,
            in_num_types: u32,
            in_list: *const EventTypeSpec,
            in_user_data: *mut c_void,
            out_ref: *mut EventHandlerRef,
        ) -> OSStatus;
        fn RemoveEventHandler(in_handler_ref: EventHandlerRef) -> OSStatus;
        fn RegisterEventHotKey(
            in_hot_key_code: u32,
            in_hot_key_modifiers: u32,
            in_hot_key_id: EventHotKeyID,
            in_target: EventTargetRef,
            in_options: u32,
            out_ref: *mut EventHotKeyRef,
        ) -> OSStatus;
        fn UnregisterEventHotKey(in_hot_key_ref: EventHotKeyRef) -> OSStatus;
    }

    /// What the event handler carries: where a press goes.
    struct CallbackCtx {
        fired: Sender<()>,
    }

    unsafe extern "C" fn hotkey_handler(
        _next: EventHandlerCallRef,
        _event: EventRef,
        user_data: *mut c_void,
    ) -> OSStatus {
        if !user_data.is_null() {
            // SAFETY: `user_data` points to the `Box<CallbackCtx>` owned by
            // `HotKey` until after `RemoveEventHandler` runs in its `Drop`.
            let cb = unsafe { &*(user_data as *const CallbackCtx) };
            // The window is woken by whoever reads the channel; nowhere else
            // can this thread ask for a frame.
            let _ = cb.fired.send(());
        }
        0
    }

    pub(super) struct HotKey {
        hotkey_ref: EventHotKeyRef,
        handler_ref: EventHandlerRef,
        _cb: Box<CallbackCtx>,
    }

    impl HotKey {
        /// Registers `shortcut` on the application's event target; None when
        /// another program holds it (or Carbon refused), and the caller says so.
        pub(super) fn register(shortcut: Shortcut, fired: Sender<()>) -> Option<Self> {
            let mut cb = Box::new(CallbackCtx { fired });
            let user_data = (&mut *cb as *mut CallbackCtx).cast::<c_void>();
            let spec = EventTypeSpec {
                event_class: K_EVENT_CLASS_KEYBOARD,
                event_kind: K_EVENT_HOT_KEY_PRESSED,
            };
            let mut handler_ref: EventHandlerRef = std::ptr::null_mut();
            let mut hotkey_ref: EventHotKeyRef = std::ptr::null_mut();

            // SAFETY: called on the main thread, from the program's own loop,
            // before the handler is ever asked to run; the handler's data lives
            // as long as this value.
            unsafe {
                let target = GetApplicationEventTarget();
                if target.is_null() {
                    return None;
                }
                let status = InstallEventHandler(
                    target,
                    hotkey_handler,
                    1,
                    &spec,
                    user_data,
                    &mut handler_ref,
                );
                if status != 0 || handler_ref.is_null() {
                    eprintln!("global hotkey: InstallEventHandler failed ({status})");
                    return None;
                }
                let id = EventHotKeyID {
                    signature: HOTKEY_SIGNATURE,
                    id: 1,
                };
                let registered = RegisterEventHotKey(
                    shortcut.key.carbon_vk(),
                    shortcut.carbon_modifiers(),
                    id,
                    target,
                    0,
                    &mut hotkey_ref,
                );
                if registered != 0 || hotkey_ref.is_null() {
                    let _ = RemoveEventHandler(handler_ref);
                    eprintln!(
                        "global hotkey: RegisterEventHotKey({}) failed ({registered})",
                        shortcut.canonical()
                    );
                    return None;
                }
            }
            Some(Self {
                hotkey_ref,
                handler_ref,
                _cb: cb,
            })
        }
    }

    impl Drop for HotKey {
        fn drop(&mut self) {
            // SAFETY: gives the combination back and removes the handler before
            // `_cb` (which the handler points at) is dropped.
            unsafe {
                if !self.hotkey_ref.is_null() {
                    let _ = UnregisterEventHotKey(self.hotkey_ref);
                    self.hotkey_ref = std::ptr::null_mut();
                }
                if !self.handler_ref.is_null() {
                    let _ = RemoveEventHandler(self.handler_ref);
                    self.handler_ref = std::ptr::null_mut();
                }
            }
        }
    }
}

/// Windows' global hotkey: `RegisterHotKey` on a thread of its own.
///
/// `WM_HOTKEY` is posted to the message queue of the thread that registered
/// the combination (with no window, `hwnd` is null), so that thread runs a
/// `GetMessageW` loop and forwards each press over `fired`. Dropping the
/// value posts `WM_QUIT` to the thread, which then gives the combination back
/// with `UnregisterHotKey` and ends.
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::sync::mpsc::Sender;

    use mdm_core::hotkey::Shortcut;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
    };

    /// The id this program's one shortcut is registered under.
    const HOTKEY_ID: i32 = 1;

    pub(super) struct HotKey {
        thread: Option<std::thread::JoinHandle<()>>,
        thread_id: u32,
    }

    impl HotKey {
        /// Takes `shortcut` for the whole system; None when another program
        /// already holds it (or Windows refused), and the caller says so.
        pub(super) fn register(shortcut: Shortcut, fired: Sender<()>) -> Option<Self> {
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("mdm-hotkey".into())
                .spawn(move || {
                    // SAFETY: MSG is a plain C struct; all zeros is a valid value.
                    let mut msg: MSG = unsafe { std::mem::zeroed() };
                    // Create this thread's message queue before registering:
                    // Windows posts WM_HOTKEY to it, and a posted message
                    // before the queue exists would be lost.
                    // SAFETY: `msg` is writable, no window is filtered for.
                    unsafe {
                        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    }
                    // SAFETY: plain call on the current thread.
                    let thread_id = unsafe { GetCurrentThreadId() };
                    // SAFETY: registers a system-wide hotkey for this thread
                    // (no window handle: the message comes to the queue).
                    let ok = unsafe {
                        RegisterHotKey(
                            std::ptr::null_mut(),
                            HOTKEY_ID,
                            shortcut.win32_modifiers(),
                            shortcut.key.win32_vk(),
                        )
                    };
                    if ok == 0 {
                        let _ = ready_tx.send(None);
                        return;
                    }
                    let _ = ready_tx.send(Some(thread_id));
                    loop {
                        // SAFETY: `msg` is writable; a null window reads this
                        // thread's own queue.
                        let got = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                        if got <= 0 {
                            break;
                        }
                        if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                            // The window is woken by whoever reads the channel;
                            // nowhere else can this thread ask for a frame.
                            let _ = fired.send(());
                        }
                    }
                    // SAFETY: gives the combination back before the thread ends.
                    unsafe {
                        UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                    }
                })
                .ok()?;
            let thread_id = ready_rx.recv().ok()??;
            Some(Self {
                thread: Some(thread),
                thread_id,
            })
        }
    }

    impl Drop for HotKey {
        fn drop(&mut self) {
            // SAFETY: posts WM_QUIT to the listener thread's queue; its
            // GetMessageW returns 0, it unregisters the hotkey and ends.
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}
