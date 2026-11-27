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
        "description": "Mister Download Manager (GPUI)",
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

/// Where this binary lives; native host manifests need an absolute path.
fn our_program() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Release builds may be a symlink into a versioned folder; the manifest
    // must name a file that stays put across runs.
    std::fs::canonicalize(&exe).map_err(|e| e.to_string())
}

/// Register with every browser installed on this machine.
/// Returns one line per manifest written.
pub fn register() -> Result<String, String> {
    let program = our_program()?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "找不到用户目录".to_string())?;
    let mut done = Vec::new();
    for (folder, family) in folders(&home) {
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("{HOST}.json"));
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

/// Remove the manifests we wrote.
pub fn unregister() -> Result<String, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "找不到用户目录".to_string())?;
    let mut done = Vec::new();
    for (folder, _) in folders(&home) {
        let path = folder.join(format!("{HOST}.json"));
        if path.is_file() && std::fs::remove_file(&path).is_ok() {
            done.push(path.display().to_string());
        }
    }
    Ok(done.join("\n"))
}

/// Is at least one of our manifests in place?
pub fn registered() -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    folders(&home).into_iter().any(|(folder, _)| folder.join(format!("{HOST}.json")).is_file())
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
