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
    point_at_self(&helper)?;
    run_helper(&helper, flag)
}

/// [`run`], for a helper already found.
fn run_helper(helper: &std::path::Path, flag: &str) -> Result<String, String> {
    let out = std::process::Command::new(helper)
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

/// Tell the helper which program to start when none runs.
///
/// The helper starts `misterdownloadmanager` beside itself
/// (`crates/nmhost/src/main.rs::deliver`), or the program `app-path` beside it
/// names. A build that keeps a name of its own — this one is
/// `misterdownloadmanager-gpui`, and so is every dev build — would otherwise
/// start whatever copy of the original sits beside it, or nothing. A packaged
/// copy is named as the original is and writes nothing (the file would sit
/// inside the bundle, which a signature covers).
fn point_at_self(helper: &std::path::Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let original = format!("misterdownloadmanager{}", std::env::consts::EXE_SUFFIX);
    if exe.file_name().is_some_and(|name| name == original.as_str()) {
        return Ok(());
    }
    let Some(dir) = helper.parent() else {
        return Ok(());
    };
    let file = dir.join("app-path");
    std::fs::write(&file, format!("{}\n", exe.display()))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// Whether every browser's manifest that is there names `helper` — this
/// build's. A manifest naming another copy of MDM (the original build beside
/// this one, an installed copy) is not ours, and its downloads are not ours.
fn names_us(helper: &std::path::Path) -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return true;
    };
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    for (dir, _) in
        mdm_ipc::browsers::host_dirs(&home, &config, cfg!(target_os = "macos"), false, None)
    {
        let manifest = dir.join(mdm_ipc::browsers::HOST_MANIFEST);
        if manifest.is_file() && !mdm_ipc::browsers::names_program(&manifest, helper) {
            return false;
        }
    }
    true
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
///
/// One that leads to another copy of MDM is left alone by the helper, and
/// rightly so for the original: two copies are both legitimate. This program
/// is the copy the person is using, though, and a browser that keeps handing
/// its downloads to the original beside it looks broken. So a manifest naming
/// another copy is taken over, as this program's own "Set it up" button does.
pub fn repair() -> Result<String, String> {
    let helper = helper()?;
    point_at_self(&helper)?;
    let said = run_helper(&helper, "--repair")?;
    if names_us(&helper) {
        return Ok(said);
    }
    let taken = run_helper(&helper, "--register")?;
    Ok(format!("{said}\n{taken}"))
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

    /// A build whose program keeps a name of its own (every dev build) tells
    /// the helper to start it, rather than whatever `misterdownloadmanager`
    /// sits beside the helper.
    #[test]
    fn a_build_with_a_name_of_its_own_is_named_beside_the_helper() {
        let dir = std::env::temp_dir().join(format!("mdm-app-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let helper = dir.join(name());
        std::fs::write(&helper, b"").unwrap();
        point_at_self(&helper).unwrap();
        let said = std::fs::read_to_string(dir.join("app-path")).unwrap();
        let exe = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
        assert_eq!(said.trim(), exe.display().to_string());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
