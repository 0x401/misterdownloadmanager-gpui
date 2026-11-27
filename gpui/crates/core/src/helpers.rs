//! The external tools video downloads need: yt-dlp and ffmpeg.
//!
//! State is read straight from the upstream engine's install folders, the
//! same places the stock app uses, so a copy installed by either program is
//! seen here. Installing and choosing a program are done through
//! [`crate::video::VideoHub`], which owns the async runtime.

use std::path::PathBuf;

/// The two helpers our video path actually uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperKind {
    YtDlp,
    Ffmpeg,
}

impl HelperKind {
    pub fn label(self) -> &'static str {
        match self {
            HelperKind::YtDlp => "yt-dlp",
            HelperKind::Ffmpeg => "ffmpeg",
        }
    }
}

/// What is currently usable for one helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperInfo {
    pub version: String,
    pub path: PathBuf,
    /// The person picked this program in Helpers (not the app's own copy).
    pub chosen: bool,
    /// Found on the system PATH rather than installed by the app.
    pub system: bool,
}

fn tools_dir() -> PathBuf {
    crate::store::data_dir().join("tools")
}

fn upstream_kind(kind: HelperKind) -> mdm_tools::chosen::Helper {
    match kind {
        HelperKind::YtDlp => mdm_tools::chosen::Helper::YtDlp,
        HelperKind::Ffmpeg => mdm_tools::chosen::Helper::Ffmpeg,
    }
}

/// The helper in use now: a program the person chose, our own install, or
/// one on the system PATH.
pub fn status(kind: HelperKind) -> Option<HelperInfo> {
    let dir = tools_dir();
    let chosen = mdm_tools::chosen::chosen(&dir, upstream_kind(kind));
    let installed = match kind {
        HelperKind::YtDlp => mdm_tools::installed(&dir),
        HelperKind::Ffmpeg => mdm_tools::ffmpeg::installed(&dir),
    };
    // `installed()` already prefers the chosen copy; find out which one it is
    // by comparing the two paths.
    let picked = chosen.as_ref().or(installed.as_ref())?;
    Some(HelperInfo {
        version: picked.version.clone(),
        path: picked.exe.clone(),
        chosen: chosen
            .as_ref()
            .is_some_and(|c| c.exe == picked.exe),
        system: picked.is_system(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(HelperKind::YtDlp.label(), "yt-dlp");
        assert_eq!(HelperKind::Ffmpeg.label(), "ffmpeg");
    }
}
