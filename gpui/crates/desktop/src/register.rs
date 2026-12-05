//! The browser extension's native messaging host — the original's own.
//!
//! One host serves both interfaces: the extension asks for
//! `com.misterdownloadmanager.host`, and the helper behind that name speaks
//! the original's command channel (`ipc.json`), which this program serves as
//! the original does. So there is nothing of ours to register: this module
//! finds the original's helper (`misterdownloadmanager-nmhost`, shipped beside
//! this program) and lets it do the registration it already knows how to do —
//! every browser's folder, the registry on Windows, the store extension.

use std::path::PathBuf;

/// The helper's program name, the original's own.
fn name() -> String {
    format!(
        "misterdownloadmanager-nmhost{}",
        std::env::consts::EXE_SUFFIX
    )
}

/// This program's folder.
fn own_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    exe.parent().map(std::path::Path::to_path_buf)
}

/// The helper: the original's own, shipped beside this program. Nothing else
/// is registered: a copy in `~/.local/bin` can be an older build of this
/// program's own (now removed) helper, and pointing a browser at it would
/// break the one host both interfaces share.
fn helper() -> Result<PathBuf, String> {
    let beside = own_dir()
        .map(|dir| dir.join(name()))
        .filter(|path| path.is_file());
    beside.ok_or_else(|| {
        format!(
            "找不到浏览器辅助程序 {}：它应与主程序在同一目录（安装包会一并放入）",
            name()
        )
    })
}

/// Run the helper with one of its own flags and return what it said.
fn run(flag: &str) -> Result<String, String> {
    let helper = helper()?;
    let out = std::process::Command::new(&helper)
        .arg(flag)
        .output()
        .map_err(|e| format!("{}: {e}", helper.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if why.is_empty() { stdout } else { why });
    }
    Ok(stdout)
}

/// Register with every browser on this machine (the helper's own `--register`).
pub fn register() -> Result<String, String> {
    run("--register")
}

/// What the original runs at every start (`extension::repair_at_start`): the
/// helper's `--repair`, which writes a manifest a browser is missing and
/// leaves the ones that already lead to this helper alone. A registration that
/// leads nowhere is written again by it too, so a start is all the setup the
/// original asks of anyone.
pub fn repair() -> Result<String, String> {
    run("--repair")
}

/// Take the host's manifests away again.
pub fn unregister() -> Result<String, String> {
    run("--unregister")
}

/// Whether a browser on this machine reads a host manifest that leads to a
/// helper that is really there.
pub fn registered() -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    mdm_ipc::browsers::host_dirs(&home, &config, cfg!(target_os = "macos"), false, None)
        .into_iter()
        .any(|(dir, _)| {
            let manifest = dir.join(mdm_ipc::browsers::HOST_MANIFEST);
            mdm_ipc::browsers::manifest_program(&manifest).is_some_and(|program| program.is_file())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helpers_name_is_the_originals() {
        assert!(name().starts_with("misterdownloadmanager-nmhost"));
    }
}
