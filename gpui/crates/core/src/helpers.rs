//! The external tools media downloads need: yt-dlp, ffmpeg, a JavaScript
//! runtime (Node.js or Deno) for sites like YouTube, and gallery-dl for image
//! galleries.
//!
//! State is read straight from the upstream engine's install folders, the
//! same places the stock app uses, so a copy installed by either program is
//! seen here. Installing and choosing a program are done through
//! [`crate::video::VideoHub`], which owns the async runtime.

use std::path::PathBuf;

/// The helpers our video path uses. The JavaScript runtime is a third one:
/// yt-dlp needs it to list every quality on sites like YouTube (#852).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperKind {
    YtDlp,
    Ffmpeg,
    JsRuntime,
    GalleryDl,
}

impl HelperKind {
    pub fn label(self) -> &'static str {
        match self {
            HelperKind::YtDlp => "yt-dlp",
            HelperKind::Ffmpeg => "ffmpeg",
            HelperKind::JsRuntime => "Node.js",
            HelperKind::GalleryDl => "gallery-dl",
        }
    }

    /// Whether this helper can be pointed at a program the person already has.
    /// yt-dlp and ffmpeg use the shared `chosen` store; a runtime is chosen
    /// through the `jsruntime` module instead.
    pub fn has_chosen_program(self) -> bool {
        !matches!(self, HelperKind::JsRuntime)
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
        HelperKind::GalleryDl => mdm_tools::chosen::Helper::GalleryDl,
        HelperKind::JsRuntime => unreachable!("a runtime is chosen through jsruntime"),
    }
}

/// The helper in use now: a program the person chose, our own install, or
/// one on the system PATH. A runtime is found the way yt-dlp finds one; that
/// lookup may have to ask a program for its version, so it may take a moment.
pub fn status(kind: HelperKind) -> Option<HelperInfo> {
    let dir = tools_dir();
    if kind == HelperKind::JsRuntime {
        let tools = mdm_tools::installed(&dir);
        let runtime = mdm_tools::jsruntime::current(
            Some(&dir),
            tools.as_ref().map(|t| t.exe.as_path()),
        )?;
        return Some(HelperInfo {
            version: runtime.version.clone().unwrap_or_default(),
            path: runtime.exe,
            chosen: matches!(runtime.from, mdm_tools::jsruntime::Origin::Chosen),
            system: matches!(runtime.from, mdm_tools::jsruntime::Origin::System),
        });
    }
    let chosen = mdm_tools::chosen::chosen(&dir, upstream_kind(kind));
    let installed = match kind {
        HelperKind::YtDlp => mdm_tools::installed(&dir),
        HelperKind::Ffmpeg => mdm_tools::ffmpeg::installed(&dir),
        HelperKind::GalleryDl => mdm_tools::gallery::installed(&dir),
        HelperKind::JsRuntime => unreachable!(),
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

/// Use `path` as `kind` from now on, once it has answered as that program
/// (`--version`, which starts it): the version it said, or why it isn't that
/// program. Runs the program, so call it off the window's thread.
pub fn choose_program(kind: HelperKind, path: &std::path::Path) -> Result<String, String> {
    let dir = tools_dir();
    if kind == HelperKind::JsRuntime {
        return mdm_tools::jsruntime::choose(&dir, path)
            .map(|runtime| runtime.version.unwrap_or_default())
            .map_err(|e| e.to_string());
    }
    mdm_tools::chosen::choose(&dir, upstream_kind(kind), path)
        .map(|installed| installed.version)
        .map_err(|e| e.to_string())
}

/// Whether MDM downloads a copy of its own for this system and processor.
/// Where it doesn't (gallery-dl on macOS and Linux on ARM, ffmpeg off
/// Windows), the person's package manager installs it and the Helpers page
/// takes its path instead of offering an install that could only fail.
pub fn can_install(kind: HelperKind) -> bool {
    match kind {
        HelperKind::YtDlp => mdm_tools::ytdlp_asset().is_some(),
        HelperKind::Ffmpeg => mdm_tools::ffmpeg::available(),
        HelperKind::JsRuntime => mdm_tools::jsruntime::available(),
        HelperKind::GalleryDl => mdm_tools::gallery::asset().is_some(),
    }
}

/// Whether a JavaScript runtime yt-dlp can use is available on this computer.
/// Wrapped so the UI never has to name the upstream runtime module.
pub fn js_runtime_available() -> bool {
    mdm_tools::jsruntime::available()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(HelperKind::YtDlp.label(), "yt-dlp");
        assert_eq!(HelperKind::Ffmpeg.label(), "ffmpeg");
        assert_eq!(HelperKind::JsRuntime.label(), "Node.js");
        assert_eq!(HelperKind::GalleryDl.label(), "gallery-dl");
    }

    #[test]
    fn a_runtime_is_chosen_through_its_own_module() {
        assert!(HelperKind::YtDlp.has_chosen_program());
        assert!(HelperKind::Ffmpeg.has_chosen_program());
        assert!(!HelperKind::JsRuntime.has_chosen_program());
        assert!(HelperKind::GalleryDl.has_chosen_program());
    }

    /// The Helpers page only offers an install where MDM has a build of its
    /// own: never gallery-dl's on macOS, where the button used to fail without
    /// a word.
    #[test]
    fn only_a_helper_mdm_builds_here_is_installable() {
        for kind in [
            HelperKind::YtDlp,
            HelperKind::Ffmpeg,
            HelperKind::JsRuntime,
            HelperKind::GalleryDl,
        ] {
            assert_eq!(
                can_install(kind),
                match kind {
                    HelperKind::YtDlp => mdm_tools::ytdlp_asset().is_some(),
                    HelperKind::Ffmpeg => mdm_tools::ffmpeg::available(),
                    HelperKind::JsRuntime => mdm_tools::jsruntime::available(),
                    HelperKind::GalleryDl => mdm_tools::gallery::asset().is_some(),
                },
                "{}",
                kind.label()
            );
        }
        if cfg!(target_os = "macos") {
            assert!(!can_install(HelperKind::GalleryDl), "gallery-dl has no macOS build");
            assert!(can_install(HelperKind::YtDlp), "yt-dlp has one");
        }
    }
}
