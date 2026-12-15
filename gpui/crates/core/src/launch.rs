//! Start the app with the computer (Options → General).
//!
//! On macOS this is a LaunchAgent in the user's home; portable installs are
//! refused because they promise to write nothing outside their own folder.
//! Other platforms have no implementation yet and say so.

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
    #[cfg(not(target_os = "macos"))]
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
    #[cfg(not(target_os = "macos"))]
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
    cfg!(target_os = "macos")
}

#[cfg(not(target_os = "macos"))]
const LABEL: &str = "";

#[cfg(target_os = "macos")]
const LABEL: &str = "com.misterdownloadmanager.gpui";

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
    #[cfg(not(target_os = "macos"))]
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
