//! Register our binary as the browser's `com.misterdownloadmanager.host`.
//!
//! The store extension asks the browser for that host; the browser reads a
//! manifest from each installed browser's own NativeMessagingHosts folder.
//! We write the same manifest the stock app does, but pointing at this binary
//! with `--nmhost`, so downloads land in our app on a fresh machine too.

use std::path::{Path, PathBuf};

const HOST: &str = "com.misterdownloadmanager.host";
/// Chrome Web Store, plus the ID the unpacked/older build uses.
const CHROMIUM_ORIGINS: &[&str] = &[
    "chrome-extension://ejoleppdfgjdndddcjoehopknmlglojp/",
    "chrome-extension://oogbclbbninliongijffeeggalppliok/",
];
const FIREFOX_ID: &str = "integration@misterdownloadmanager.com";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Chromium,
    Gecko,
}

/// The folders a browser on this machine actually reads. Only folders whose
/// parent exists are used: writing a new one wouldn't make a browser look.
fn folders(home: &Path) -> Vec<(PathBuf, Family)> {
    let support = home.join("Library/Application Support");
    let chromium = [
        "Google/Chrome",
        "Chromium",
        "Microsoft Edge",
        "BraveSoftware/Brave-Browser",
        "Vivaldi",
        "Opera Software/Opera Stable",
    ];
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    {
        for name in chromium {
            let dir = support.join(name).join("NativeMessagingHosts");
            if dir.parent().is_some_and(Path::is_dir) {
                out.push((dir, Family::Chromium));
            }
        }
        // Brave and a few forks read Chrome's folder rather than their own.
        let chrome = support.join("Google/Chrome/NativeMessagingHosts");
        if chrome.parent().is_some_and(Path::is_dir)
            && !out.iter().any(|(dir, _)| dir == &chrome)
        {
            out.push((chrome, Family::Chromium));
        }
        for name in ["Mozilla", "LibreWolf"] {
            let dir = support.join(name).join("NativeMessagingHosts");
            if dir.parent().is_some_and(Path::is_dir) {
                out.push((dir, Family::Gecko));
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        if let Some(appdata) = appdata {
            for name in [
                "Google/Chrome",
                "Chromium",
                "Microsoft/Edge",
                "BraveSoftware/Brave-Browser",
                "Vivaldi",
                "Opera Software/Opera Stable",
            ] {
                let dir = appdata.join(name).join("NativeMessagingHosts");
                if dir.parent().is_some_and(Path::is_dir) {
                    out.push((dir, Family::Chromium));
                }
            }
            let mozilla = appdata.join("Mozilla/NativeMessagingHosts");
            if mozilla.parent().is_some_and(Path::is_dir) {
                out.push((mozilla, Family::Gecko));
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        for name in [
            "google-chrome",
            "chromium",
            "microsoft-edge",
            "BraveSoftware/Brave-Browser",
            "vivaldi",
        ] {
            let dir = config.join(name).join("NativeMessagingHosts");
            if dir.parent().is_some_and(Path::is_dir) {
                out.push((dir, Family::Chromium));
            }
        }
        let mozilla = home.join(".mozilla/native-messaging-hosts");
        if mozilla.parent().is_some_and(Path::is_dir) {
            out.push((mozilla, Family::Gecko));
        }
    }
    out
}

fn manifest(program: &Path, family: Family) -> serde_json::Value {
    let mut value = serde_json::json!({
        "name": HOST,
        "description": "Mister Download Manager (GPUI) browser helper",
        "path": program,
        "type": "stdio",
    });
    match family {
        Family::Chromium => {
            value["allowed_origins"] = serde_json::json!(CHROMIUM_ORIGINS);
        }
        Family::Gecko => {
            value["allowed_extensions"] = serde_json::json!([FIREFOX_ID]);
        }
    }
    value
}

/// The helper beside this program. The manifest must name the dedicated
/// binary: browsers start a native host by path with **no arguments**, so the
/// main program's `--nmhost` flag is unreachable from a browser.
fn built_helper() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let helper = exe
        .parent()
        .ok_or_else(|| "找不到程序所在目录".to_string())?
        .join(format!("misterdownloadmanager-nmhost{}", std::env::consts::EXE_SUFFIX));
    if !helper.is_file() {
        return Err(format!("找不到浏览器辅助程序：{}", helper.display()));
    }
    Ok(helper)
}

/// A copy of the helper in the user's home folder, for the case where the
/// program itself lives somewhere a sandboxed browser may not execute from
/// (an external volume such as /Volumes/… is the common one).
fn safe_helper() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local/bin")
        .join(format!("misterdownloadmanager-nmhost{}", std::env::consts::EXE_SUFFIX))
}

/// Whether a path is on an external volume, which an App Sandbox browser
/// cannot launch a helper from.
fn needs_copy(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with("/Volumes/") || text.starts_with("/mnt/") || text.starts_with("/media/")
}

/// The path to put in the manifest, copying the helper when required. A copy
/// is refreshed when the built one changes (an app update).
fn our_helper() -> Result<PathBuf, String> {
    let built = built_helper()?;
    if !needs_copy(&built) {
        return Ok(built);
    }
    let copy = safe_helper();
    if let Some(dir) = copy.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let stale = match (std::fs::metadata(&built), std::fs::metadata(&copy)) {
        (Ok(source), Ok(dest)) => {
            source.len() != dest.len()
                || source.modified().ok() > dest.modified().ok()
        }
        _ => true,
    };
    if stale {
        std::fs::copy(&built, &copy)
            .map_err(|e| format!("复制辅助程序到 {} 失败：{e}", copy.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o755));
        }
    }
    // The copy lives elsewhere; tell it where the main program is so it can
    // start the app when a browser hands it a download.
    if let Some(dir) = copy.parent() {
        let _ = std::fs::write(
            dir.join("app-path"),
            std::fs::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
                .unwrap_or_else(|_| std::env::current_exe().unwrap())
                .to_string_lossy()
                .as_bytes(),
        );
    }
    Ok(copy)
}

/// Remove a helper copy we made in the home folder.
fn remove_helper_copy() {
    let copy = safe_helper();
    let _ = std::fs::remove_file(&copy);
    if let Some(dir) = copy.parent() {
        let _ = std::fs::remove_file(dir.join("app-path"));
        let _ = std::fs::remove_dir(dir); // only succeeds when empty
    }
}

/// Where the original manifests are kept while ours are installed. A file
/// named `<key>.json` holds the bytes we replaced; `<key>.none` means there
/// was no manifest before (so unregistering removes ours entirely).
fn backup_dir() -> PathBuf {
    mdm_core::store::data_dir().join("host-backups")
}

/// A safe file name for one browser's manifest folder.
fn key(folder: &Path) -> String {
    let mut name: String = folder
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    name.truncate(120);
    name
}

/// Whether a manifest file points at one of our helper paths.
fn points_to_us(manifest_path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(manifest_path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let Some(path) = value.get("path").and_then(|p| p.as_str()) else {
        return false;
    };
    let built = built_helper().ok();
    [built.as_ref().map(|p| p.to_string_lossy().to_string()), Some(safe_helper().to_string_lossy().to_string())]
        .into_iter()
        .flatten()
        .any(|candidate| candidate == path)
}

/// Register with every browser installed on this machine.
/// Returns one line per manifest written.
pub fn register() -> Result<String, String> {
    let program = our_helper()?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "找不到用户目录".to_string())?;
    let dir = backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut done = Vec::new();
    for (folder, family) in folders(&home) {
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("{HOST}.json"));
        let backup = dir.join(format!("{}.json", key(&folder)));
        let absent_mark = dir.join(format!("{}.none", key(&folder)));
        // Our own manifest is never worth backing up: if the backup already
        // points at us, the user removed the original since last time, so
        // start fresh from what is on disk now.
        let ours = std::fs::read_to_string(&backup)
            .is_ok_and(|text| text.contains("misterdownloadmanager-nmhost"));
        if ours {
            let _ = std::fs::remove_file(&backup);
            let _ = std::fs::remove_file(&absent_mark);
        }
        // Save what was there before, once: a second registration must not
        // overwrite the original with our own manifest. If what is on disk
        // already points at us (a broken half-registration with its backup
        // lost), treat it as "there was nothing before" so that removing
        // deletes it instead of restoring a link to a helper that is gone.
        if !backup.exists() && !absent_mark.exists() {
            if points_to_us(&path) {
                std::fs::write(&absent_mark, b"")
                    .map_err(|e| format!("{}: {e}", dir.display()))?;
            } else {
                match std::fs::read(&path) {
                    Ok(bytes) => std::fs::write(&backup, bytes)
                        .map_err(|e| format!("{}: {e}", backup.display()))?,
                    Err(_) => std::fs::write(&absent_mark, b"")
                        .map_err(|e| format!("{}: {e}", dir.display()))?,
                }
            }
        }
        let json = serde_json::to_vec_pretty(&manifest(&program, family))
            .map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
        done.push(path.display().to_string());
    }
    if done.is_empty() {
        return Err("没有找到已安装的浏览器".into());
    }
    Ok(done.join("\n"))
}

/// Remove our manifests, putting back whatever was there before.
pub fn unregister() -> Result<String, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "找不到用户目录".to_string())?;
    let dir = backup_dir();
    let mut done = Vec::new();
    for (folder, _) in folders(&home) {
        let path = folder.join(format!("{HOST}.json"));
        let backup = dir.join(format!("{}.json", key(&folder)));
        let was_absent = dir.join(format!("{}.none", key(&folder))).exists();
        if backup.is_file() {
            std::fs::copy(&backup, &path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let _ = std::fs::remove_file(&backup);
            done.push(format!("{}（已还原）", path.display()));
        } else if was_absent {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(dir.join(format!("{}.none", key(&folder))));
            done.push(format!("{}（原本没有，已移除）", path.display()));
        } else if points_to_us(&path) {
            // No backup at all, but it points at us: remove the stale link.
            let _ = std::fs::remove_file(&path);
            done.push(format!("{}（无备份的联动，已移除）", path.display()));
        }
    }
    // Only drop our copy once no manifest still points at it.
    let any_left = folders(&home).into_iter().any(|(folder, _)| {
        points_to_us(&folder.join(format!("{HOST}.json")))
    });
    if !any_left {
        remove_helper_copy();
    }
    Ok(done.join("\n"))
}

/// A manifest counts as ours only when its `path` is the helper we ship —
/// the stock app's helper has the same file name, so matching on the name
/// alone reports "registered" while the browser still talks to the old app.
pub fn registered() -> bool {
    let Ok(built) = built_helper() else {
        return false;
    };
    let candidates = [built.to_string_lossy().to_string(), safe_helper().to_string_lossy().to_string()];
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    folders(&home).into_iter().any(|(folder, _)| {
        std::fs::read_to_string(folder.join(format!("{HOST}.json")))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| value.get("path")?.as_str().map(str::to_owned))
            .is_some_and(|path| candidates.iter().any(|c| c == &path))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_name_our_binary_and_the_store_extensions() {
        let chrome = manifest(Path::new("/bin/app"), Family::Chromium);
        assert_eq!(chrome["path"], "/bin/app");
        assert!(chrome["allowed_origins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str().unwrap().contains("ejoleppdfgjdndddcjoehopknmlglojp")));
        assert!(chrome.get("allowed_extensions").is_none());

        let firefox = manifest(Path::new("/bin/app"), Family::Gecko);
        assert_eq!(firefox["allowed_extensions"][0], FIREFOX_ID);
        assert!(firefox.get("allowed_origins").is_none());
    }
}
