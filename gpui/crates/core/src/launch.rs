//! Start the app with the computer (Options → General), and the torrent
//! types' handlers.
//!
//! On macOS this is a LaunchAgent in the user's home; on Windows the
//! `Run` value under the current user's registry key (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`),
//! and the torrent types are written under `HKCU\Software\Classes`, so no
//! administrator is needed. Portable installs are refused because they
//! promise to write nothing outside their own folder. Other platforms have
//! no implementation yet and say so.

#[cfg(target_os = "macos")]
use std::path::PathBuf;

/// Whether this copy can declare the torrent types at all: only one inside an
/// .app bundle, whose Info.plist carries the declaration.
pub fn associations_possible() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::env::current_exe().is_ok_and(|exe| {
            exe.ancestors()
                .any(|path| path.extension().is_some_and(|ext| ext == "app"))
        })
    }
    // Per-user classes are always writable for the current user.
    #[cfg(windows)]
    {
        true
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

/// Options → Torrent settings: tells LaunchServices this copy opens magnet
/// links and .torrent files, so the system offers it in "Open with". Only a
/// copy inside an .app bundle can: the declaration lives in its Info.plist.
pub fn associate_torrent_types(on: bool) -> Result<(), String> {
    set_torrent_handlers(on, true)
}

/// Torrent settings' two switches (#2669): `on` whether MDM opens `.torrent`
/// files and points the system at itself for them, `magnets` whether it also
/// takes magnet links. `magnets` false leaves MDM out of magnet links' handler
/// while .torrent files stay as `on` has them, as the original's
/// `set_torrent_handlers` does: the browser add-on stops offering MDM magnets
/// through the shared `torrent_no_magnets` setting, and macOS Launch Services
/// is not pointed at MDM for the `magnet` scheme again.
pub fn set_torrent_handlers(on: bool, magnets: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().map_err(|why| why.to_string())?;
        let bundle = exe
            .ancestors()
            .find(|path| path.extension().is_some_and(|ext| ext == "app"))
            // Only reachable when the switch was forced on, which the page
            // never offers: the system's own words are enough here.
            .ok_or_else(|| "not running from an app bundle".to_string())?;
        let tool = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
        let status = std::process::Command::new(tool)
            .arg(if on { "-f" } else { "-u" })
            .arg(bundle)
            .status()
            .map_err(|why| why.to_string())?;
        if !status.success() {
            return Err(format!("lsregister exited with {status}"));
        }
        if on {
            let failed = ls_defaults::set(magnets);
            if failed != 0 {
                return Err(format!(
                    "Launch Services did not take MDM for magnet links ({failed})"
                ));
            }
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        windows::set_torrent_handlers(on, magnets)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = on;
        let _ = magnets;
        Err("this system has no way for a program to declare that".to_string())
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod ls_defaults {
    use std::ffi::{c_void, CString};

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            string: *const i8,
            encoding: u32,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSSetDefaultHandlerForURLScheme(
            scheme: *const c_void,
            handler: *const c_void,
        ) -> i32;
        fn LSSetDefaultRoleHandlerForContentType(
            content_type: *const c_void,
            role: u32,
            handler: *const c_void,
        ) -> i32;
    }

    const UTF8: u32 = 0x0800_0100;
    /// kLSRolesAll: viewer, editor, shell.
    const ALL_ROLES: u32 = 0xFFFF_FFFF;
    /// The bundle id Info.plist declares (`package_app.sh`).
    const BUNDLE_ID: &str = "io.github.anefzaoui.misterdownloadmanager";
    const TORRENT_TYPE: &str = "org.bittorrent.torrent";

    /// Makes MDM the system's default for `.torrent` files and, when
    /// `magnets`, for magnet links (upstream's `make_default`, #2669). Returns
    /// 0 or the first non-zero Launch Services status.
    #[allow(unsafe_code)]
    pub fn set(magnets: bool) -> i32 {
        fn cf(text: &str) -> Option<*const c_void> {
            let c = CString::new(text).ok()?;
            // SAFETY: a valid NUL-terminated UTF-8 string; kCFAllocatorDefault is null.
            let s = unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8) };
            (!s.is_null()).then_some(s)
        }
        let (Some(id), Some(scheme), Some(torrent)) = (
            cf(BUNDLE_ID),
            cf("magnet"),
            cf(TORRENT_TYPE),
        ) else {
            return -1;
        };
        // SAFETY: all three strings are live CFStringRefs until released below.
        let (magnet_status, file_status) = unsafe {
            let m = if magnets {
                LSSetDefaultHandlerForURLScheme(scheme, id)
            } else {
                0
            };
            let f = LSSetDefaultRoleHandlerForContentType(torrent, ALL_ROLES, id);
            CFRelease(id);
            CFRelease(scheme);
            CFRelease(torrent);
            (m, f)
        };
        if magnet_status != 0 {
            magnet_status
        } else {
            file_status
        }
    }
}

/// Whether a start-with-computer entry can be made here and now.
pub fn supported() -> bool {
    if crate::store::portable_dir().is_some() {
        return false;
    }
    cfg!(any(target_os = "macos", windows))
}

#[cfg(target_os = "macos")]
const LABEL: &str = "com.misterdownloadmanager.gpui";

#[cfg(target_os = "macos")]
fn agent_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")),
    )
}

/// Change the setting. `true` writes the agent; `false` removes it. Returns a
/// message fit for the settings page, or an error when the platform can't do
/// it.
pub fn set(enabled: bool) -> Result<String, String> {
    if crate::store::portable_dir().is_some() {
        let why = crate::i18n::t(
            "A portable copy writes nothing outside its folder, so it can't start with the system.",
        );
        return Err(why.into());
    }
    #[cfg(windows)]
    {
        windows::set_startup(enabled)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = enabled;
        Err(crate::i18n::t("This platform has no launch at startup yet.").into())
    }
    #[cfg(target_os = "macos")]
    {
        let path = agent_path().ok_or_else(|| crate::i18n::t("No home folder was found."))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{e}"))?;
        }
        if !enabled {
            let _ = std::process::Command::new("launchctl")
                .args(["unload", &path.to_string_lossy()])
                .status();
            if path.exists() {
                std::fs::remove_file(&path).map_err(|e| format!("{e}"))?;
            }
            return Ok(crate::i18n::t("No longer starts with the system.").into());
        }
        let exe = std::env::current_exe().map_err(|e| format!("{e}"))?;
        let exe = exe.to_string_lossy();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n\
             <key>Label</key><string>{LABEL}</string>\n\
             <key>ProgramArguments</key><array><string>{exe}</string></array>\n\
             <key>RunAtLoad</key><true/>\n\
             <key>KeepAlive</key><false/>\n\
             </dict></plist>\n"
        );
        std::fs::write(&path, plist).map_err(|e| format!("{e}"))?;
        let result = std::process::Command::new("launchctl")
            .args(["load", &path.to_string_lossy()])
            .output();
        match result {
            Ok(out) if out.status.success() => {
                Ok(crate::i18n::t("Starts with the system from now on.").into())
            }
            Ok(out) => Ok(crate::i18n::fmt(
                crate::i18n::t("Agent written, but launchctl did not load it: {why}"),
                &[("why", &String::from_utf8_lossy(&out.stderr).trim())],
            )),
            Err(e) => Ok(crate::i18n::fmt(
                crate::i18n::t("Agent written, but launchctl could not run: {why}"),
                &[("why", &e.to_string())],
            )),
        }
    }
}

/// Windows: the current user's registry (`HKCU`), where an app may write its
/// own startup entry and its classes without administrator rights.
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt as _;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegSetValueExW,
    };

    /// The `Run` key: values here start with the user's session.
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// The name of this program's value under `RUN_KEY`.
    const RUN_VALUE: &str = "Mister Download Manager";
    /// The per-user classes root.
    const CLASSES: &str = r"Software\Classes";
    /// `.torrent`'s own class name (the ProgID), ours so an "off" leaves
    /// other programs' classes alone.
    const TORRENT_PROGID: &str = "MisterDownloadManager.torrent";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wide_os(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Writes `data` (a string) as `name` (None: the key's default value)
    /// under `HKCU\\<subkey>`, making the key if needed.
    fn set_value(subkey: &str, name: Option<&str>, data: &str) -> Result<(), String> {
        let key_path = wide(subkey);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: `key_path` is NUL-terminated; `key` is a writable output;
        // no class or security attributes are asked for.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key_path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({subkey}) failed ({status})"));
        }
        let name = name.map(wide);
        let data = wide(data);
        // SAFETY: `key` is open for writing; `name` (when present) and `data`
        // are NUL-terminated UTF-16 buffers alive for the call; REG_SZ takes
        // the bytes including the final NUL.
        let status = unsafe {
            RegSetValueExW(
                key,
                name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                0,
                REG_SZ,
                data.as_ptr().cast::<u8>(),
                (data.len() * 2) as u32,
            )
        };
        // SAFETY: the key is ours and not used again.
        unsafe {
            RegCloseKey(key);
        }
        if status != ERROR_SUCCESS {
            Err(format!("RegSetValueExW({subkey}) failed ({status})"))
        } else {
            Ok(())
        }
    }

    /// Removes `name` under `HKCU\\<subkey>`; a value that isn't there is
    /// already removed.
    fn delete_value(subkey: &str, name: &str) -> Result<(), String> {
        let key_path = wide(subkey);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: `key_path` is NUL-terminated and `key` is a writable output.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key_path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({subkey}) failed ({status})"));
        }
        let value_name = wide(name);
        // SAFETY: `key` is open for writing and `value_name` is NUL-terminated.
        let status = unsafe { RegDeleteValueW(key, value_name.as_ptr()) };
        // SAFETY: the key is ours and not used again.
        unsafe {
            RegCloseKey(key);
        }
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("RegDeleteValueW({subkey}) failed ({status})"))
        }
    }

    /// Removes a whole key and what is under it; a key that isn't there is
    /// already removed.
    fn delete_tree(subkey: &str) {
        let path = wide(subkey);
        // SAFETY: `path` is NUL-terminated and names a key under HKCU.
        let status: WIN32_ERROR = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
        let _ = status;
    }

    /// Options → General: "Start with the computer".
    pub(super) fn set_startup(enabled: bool) -> Result<String, String> {
        if !enabled {
            delete_value(RUN_KEY, RUN_VALUE)?;
            return Ok(crate::i18n::t("No longer starts with the system.").into());
        }
        let exe = std::env::current_exe().map_err(|e| format!("{e}"))?;
        let command = format!("\"{}\"", exe.display());
        set_value(RUN_KEY, Some(RUN_VALUE), &command)?;
        Ok(crate::i18n::t("Starts with the system from now on.").into())
    }

    /// Torrent settings' switches: `.torrent` files open with this copy and,
    /// when `magnets`, so do `magnet:` links. Written under the user's own
    /// classes (`HKCU\\Software\\Classes`); `on == false` removes what was
    /// written.
    pub(super) fn set_torrent_handlers(on: bool, magnets: bool) -> Result<(), String> {
        let magnet_key = format!(r"{CLASSES}\magnet");
        let torrent_class = format!(r"{CLASSES}\{TORRENT_PROGID}");
        if !on {
            delete_tree(&torrent_class);
            delete_tree(&format!(r"{CLASSES}\.torrent"));
            delete_tree(&magnet_key);
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|e| format!("{e}"))?;
        let exe_text = wide_os(exe.as_os_str());
        let command = String::from_utf16_lossy(
            &exe_text[..exe_text.len().saturating_sub(1)],
        );
        let open = format!("\"{command}\" \"%1\"");

        set_value(&format!(r"{CLASSES}\.torrent"), None, TORRENT_PROGID)?;
        set_value(&torrent_class, None, "BitTorrent metainfo")?;
        set_value(
            &format!(r"{torrent_class}\shell\open\command"),
            None,
            &open,
        )?;

        if magnets {
            set_value(&magnet_key, None, "URL:Magnet link")?;
            set_value(&magnet_key, Some("URL Protocol"), "")?;
            set_value(&format!(r"{magnet_key}\shell\open\command"), None, &open)?;
        } else {
            delete_tree(&magnet_key);
        }
        Ok(())
    }
}
