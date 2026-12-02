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
        if status.success() {
            Ok(())
        } else {
            Err(format!("lsregister exited with {status}"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on;
        Err("this system has no way for a program to declare that".to_string())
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
