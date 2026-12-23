//! The app's own check at every start (#2544): what MDM needs to run is asked
//! cheaply as the app starts, and what is missing is offered in the window
//! with what can be done about it (Check again, Open folder, Help, Not now).
//!
//! On this port the start check asks the helpers' folder (where yt-dlp, ffmpeg
//! and the other helper programs go): can it be made and written to, and can
//! programs run from it? A check the user turned off with "Don't show this
//! again" stays in the settings (`start_checks_off`); a fixed one is shown
//! again should it break later.

use std::path::{Path, PathBuf};

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Ok(String),
    Missing(Lack),
    /// Not a need here, or not something this program can ask.
    Skipped(&'static str),
}

/// Why something is missing: a cause the window explains in its own words,
/// and the details for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lack {
    pub cause: &'static str,
    pub detail: String,
}

impl Lack {
    pub fn missing(cause: &'static str, detail: impl Into<String>) -> Found {
        Found::Missing(Lack {
            cause,
            detail: detail.into(),
        })
    }
}

/// The helpers' folder: `tools` inside MDM's data folder.
pub fn helpers_dir() -> Option<PathBuf> {
    mdm_ipc::data_dir().map(|dir| dir.join("tools"))
}

/// The helpers' folder checked: made if it isn't there, a small file written
/// and removed, and (on macOS and Linux) whether its drive lets programs run.
pub fn helpers_in(dir: &Path) -> Found {
    let shown = dir.display();
    if let Err(e) = std::fs::create_dir_all(dir) {
        return Lack::missing("not-writable", format!("{shown} can't be made: {e}"));
    }
    let probe = dir.join(format!(".mdm-write-check-{}", std::process::id()));
    if let Err(e) = std::fs::write(&probe, b"MDM") {
        return Lack::missing("not-writable", format!("{shown} takes no file: {e}"));
    }
    let _ = std::fs::remove_file(&probe);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if mounted_noexec(dir) == Some(true) {
        return Lack::missing(
            "noexec",
            format!("{shown} is on a drive mounted noexec: no program runs from it"),
        );
    }
    Found::Ok(format!("{shown} can be used"))
}

/// Asks the helpers' folder at this start.
pub fn check_helpers() -> (Found, Option<PathBuf>) {
    match helpers_dir() {
        Some(dir) => (helpers_in(&dir), Some(dir)),
        None => (
            Lack::missing("no-data-folder", "MDM has no data folder"),
            None,
        ),
    }
}

/// Whether the drive `dir` is on is mounted `noexec`; `None` when it can't
/// be told.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(unsafe_code)]
pub fn mounted_noexec(dir: &Path) -> Option<bool> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    #[cfg(target_os = "linux")]
    {
        // SAFETY: a plain C struct, all zeros a valid value; statvfs fills it
        // for the NUL-terminated path and reads nothing else.
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
            return None;
        }
        Some(st.f_flag & libc::ST_NOEXEC != 0)
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: as above, with statfs (macOS's statvfs has no noexec flag).
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(path.as_ptr(), &mut st) } != 0 {
            return None;
        }
        Some(st.f_flags & libc::MNT_NOEXEC as u32 != 0)
    }
}

/// Free bytes available to the user on the filesystem holding `dir`, for the
/// BT dialog's 磁盘剩余 line. `None` when it can't be read.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(unsafe_code)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    #[cfg(target_os = "linux")]
    {
        // SAFETY: a plain C struct, statvfs fills it for the NUL-terminated path.
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
            return None;
        }
        Some(st.f_bavail as u64 * st.f_frsize as u64)
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: as above, with statfs (macOS's statvfs has no noexec flag).
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(path.as_ptr(), &mut st) } != 0 {
            return None;
        }
        Some(st.f_bavail as u64 * st.f_bsize as u64)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available: u64 = 0;
    // SAFETY: `wide` is a NUL-terminated path and `available` is a writable
    // 64-bit output; the other two outputs are not asked for.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn free_space(_dir: &Path) -> Option<u64> {
    None
}

/// The words for the helpers' folder missing for `lack`'s cause; `None` for a
/// cause with no words of its own. `folder`: the folder as the text says it.
pub fn explain_helpers(lack: &Lack, folder: Option<&Path>) -> Option<(&'static str, String)> {
    let folder = folder
        .map(|f| crate::i18n::ltr(&f.display().to_string()))
        .unwrap_or_default();
    let title = crate::i18n::mark("Helpers' folder");
    let text = match lack.cause {
        "not-writable" => crate::i18n::fmt(
            crate::i18n::t("MDM can't save files in its helpers' folder ({folder}), so it can't download or update yt-dlp, ffmpeg and its other helpers there, and videos may not download. Check that your user may write there and that its drive has free space, then choose Check again."),
            &[("folder", &folder)],
        ),
        "noexec" => crate::i18n::fmt(
            crate::i18n::t("MDM's helpers' folder ({folder}) is on a drive that doesn't let programs run (mounted noexec), so yt-dlp, ffmpeg and MDM's other helpers can't start, and videos won't download. Mount the drive without noexec, or start MDM with its data folder on another drive (MDM_DATA_DIR), then choose Check again."),
            &[("folder", &folder)],
        ),
        "no-data-folder" => crate::i18n::t("MDM found no folder for its data (your user folder's application data), so it has nowhere to keep yt-dlp, ffmpeg and its other helpers, and videos won't download. Check that your user folder is there and can be written to, then choose Check again.").to_owned(),
        _ => return None,
    };
    Some((title, text))
}

/// Where a help page goes: the project's troubleshooting notes.
pub const HELP_URL: &str =
    "https://github.com/anefzaoui/misterdownloadmanager/blob/main/docs/troubleshooting.md";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_can_be_written_is_usable() {
        let root = std::env::temp_dir().join(format!("mdm-startcheck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("tools");
        assert!(matches!(helpers_in(&dir), Found::Ok(_)));
        assert!(dir.join(".mdm-write-check-test").exists() == false);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_said_not_writable() {
        // A file where the folder should be: it can't be made.
        let root = std::env::temp_dir().join(format!("mdm-startcheck-file-{}", std::process::id()));
        let _ = std::fs::remove_file(&root);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::write(&root, b"x").unwrap();
        let dir = root.join("tools");
        match helpers_in(&dir) {
            Found::Missing(lack) => assert_eq!(lack.cause, "not-writable"),
            other => panic!("expected missing, got {other:?}"),
        }
        let _ = std::fs::remove_file(&root);
    }

    #[test]
    fn every_cause_has_words() {
        let dir = PathBuf::from("/tmp/mdm-tools");
        for cause in ["not-writable", "noexec", "no-data-folder"] {
            let lack = Lack {
                cause,
                detail: String::new(),
            };
            assert!(explain_helpers(&lack, Some(&dir)).is_some(), "{cause}");
        }
        let unknown = Lack {
            cause: "else",
            detail: String::new(),
        };
        assert!(explain_helpers(&unknown, None).is_none());
    }
}
