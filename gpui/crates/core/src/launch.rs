//! Start the app with the computer (Options → General).
//!
//! On macOS this is a LaunchAgent in the user's home; portable installs are
//! refused because they promise to write nothing outside their own folder.
//! Other platforms have no implementation yet and say so.

use std::path::PathBuf;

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
        return Err("便携模式不写系统目录，无法设置开机启动。".into());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Err("这个平台尚未接入开机启动。".into())
    }
    #[cfg(target_os = "macos")]
    {
        let path = agent_path().ok_or("找不到用户主目录。")?;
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
            return Ok("已取消开机启动。".into());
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
            Ok(out) if out.status.success() => Ok("已设置开机启动。".into()),
            Ok(out) => Ok(format!(
                "配置已写入，但 launchctl 没有立即加载：{}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => Ok(format!("配置已写入，但无法调用 launchctl：{e}")),
        }
    }
}
