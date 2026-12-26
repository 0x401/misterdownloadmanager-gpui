//! The external tools media downloads need: yt-dlp, ffmpeg, a JavaScript
//! runtime (Node.js or Deno) for sites like YouTube, and gallery-dl for image
//! galleries.
//!
//! State is read straight from the upstream engine's install folders, the
//! same places the stock app uses, so a copy installed by either program is
//! seen here. Installing and choosing a program are done through
//! [`crate::video::VideoHub`], which owns the async runtime.

use std::path::PathBuf;

use crate::i18n::{self, fmt, t as tr};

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
    /// The oldest release MDM can drive, when the person's own program is
    /// older than that (`mdm_tools::chosen::oldest`: yt-dlp before
    /// `OLDEST_YTDLP`, gallery-dl before `mdm_tools::gallery::OLDEST`).
    pub oldest: Option<&'static str>,
    /// A JavaScript runtime only: its name ("Node.js", "Deno"…).
    pub runtime: Option<&'static str>,
    /// A JavaScript runtime only: the Deno an earlier MDM installed, which
    /// MDM's own Node.js takes the place of.
    pub earlier_copy: bool,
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
            oldest: None,
            runtime: Some(runtime.kind.label()),
            earlier_copy: matches!(runtime.from, mdm_tools::jsruntime::Origin::Own)
                && runtime.kind != mdm_tools::jsruntime::Kind::Node,
        });
    }
    let chosen = mdm_tools::chosen::chosen(&dir, upstream_kind(kind));
    // A program the person chose is what the row is about, even one too old to
    // be used (#236: `installed()` passes over that one, and `chosen::in_use`
    // never hands it to a download).
    if let Some(mine) = &chosen {
        let oldest = mdm_tools::chosen::oldest(upstream_kind(kind))
            .filter(|_| mdm_tools::chosen::too_old(upstream_kind(kind), &mine.version));
        return Some(HelperInfo {
            version: mine.version.clone(),
            path: mine.exe.clone(),
            chosen: true,
            system: false,
            oldest,
            runtime: None,
            earlier_copy: false,
        });
    }
    let installed = match kind {
        HelperKind::YtDlp => mdm_tools::installed(&dir),
        HelperKind::Ffmpeg => mdm_tools::ffmpeg::installed(&dir),
        HelperKind::GalleryDl => mdm_tools::gallery::installed(&dir),
        HelperKind::JsRuntime => unreachable!(),
    }?;
    Some(HelperInfo {
        version: installed.version.clone(),
        path: installed.exe.clone(),
        chosen: false,
        system: installed.is_system(),
        oldest: None,
        runtime: None,
        earlier_copy: false,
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
            .map_err(|e| describe(&e));
    }
    mdm_tools::chosen::choose(&dir, upstream_kind(kind), path)
        .map(|installed| installed.version)
        .map_err(|e| describe(&e))
}

/// Why an install or a check failed, in the interface's language: the
/// original Helpers window's error line (`errors::tools` upstream).
pub fn describe(error: &mdm_tools::Error) -> String {
    use mdm_tools::Error as E;
    match error {
        E::NotTheProgram(name) => fmt(tr("this program isn't {name}"), &[("name", name)]),
        E::TooOld {
            name,
            version,
            oldest,
        } => fmt(
            tr("{name} {version} is too old: MDM needs {oldest} or newer"),
            &[("name", name), ("version", version), ("oldest", oldest)],
        ),
        E::Missing(what) => fmt(tr("the release has no {what}"), &[("what", &i18n::ltr(what))]),
        E::BadSignature => {
            tr("the release's checksum list is not signed by its publisher's key").to_owned()
        }
        E::BadChecksum => tr("the downloaded program doesn't match its signed checksum").to_owned(),
        E::Busy(name) => fmt(
            tr("{name} is being downloaded already: try again in a moment"),
            &[("name", name)],
        ),
        E::Frozen => {
            tr("this version's helpers come with the app and are updated with it").to_owned()
        }
        E::Io(e) => fmt(
            tr("its files could not be written: {error}"),
            &[("error", &e.to_string())],
        ),
        // Anything else (a network fault, a release read wrongly) as the tool
        // library words it.
        other => other.to_string(),
    }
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
