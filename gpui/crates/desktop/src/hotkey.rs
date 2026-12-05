//! The global shortcut that shows or hides the window (Options → General).
//!
//! The program registers it for the whole system and is told when it is
//! pressed; the shell writes the combination, [`mdm_core::hotkey`] reads and
//! spells it, and this module takes it with the system. macOS uses Carbon's
//! `RegisterEventHotKey`, the same call the original program uses; a system
//! where no shortcut can be taken says so and the settings page greys its box.

use std::sync::mpsc::Sender;

/// A shortcut held for as long as this value lives; dropping it gives the
/// combination back to the system.
pub(crate) struct Registration {
    /// The system's hold on the combination. Kept, never read: dropping it is
    /// what gives the combination back.
    #[cfg(target_os = "macos")]
    _os: Option<macos::HotKey>,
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
    #[cfg(not(target_os = "macos"))]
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
