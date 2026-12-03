//! Unpack a finished archive into a folder beside it.
//!
//! Zip and the tar family use the system's `ditto`/`unzip`/`tar`. 7z, RAR
//! (including split volumes), and single gz/xz files use the upstream
//! `mdm-extract` crate: it finds an installed 7-Zip, checks each entry's path,
//! extracts into a staging folder and only then moves the files into place.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The archive types we unpack, in the order they are tried.
pub fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.ends_with(".zip") {
        Some(Kind::Zip)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Some(Kind::TarGz)
    } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") {
        Some(Kind::TarBz2)
    } else if name.ends_with(".tar.xz") || name.ends_with(".txz") {
        Some(Kind::TarXz)
    } else if name.ends_with(".tar") {
        Some(Kind::Tar)
    } else if let Some(volume) = mdm_extract::volume_key(&name) {
        // `x.7z.001`, `movie.part1.rar`, `x.r00`, …
        match volume.kind {
            mdm_extract::VolumeKind::RarPart | mdm_extract::VolumeKind::RarOld => Some(Kind::Rar),
            mdm_extract::VolumeKind::Split => {
                if volume.base.to_lowercase().ends_with(".zip") {
                    Some(Kind::Zip)
                } else {
                    Some(Kind::SevenZip)
                }
            }
        }
    } else if name.ends_with(".7z") {
        Some(Kind::SevenZip)
    } else if name.ends_with(".rar") {
        Some(Kind::Rar)
    } else if name.ends_with(".gz") {
        Some(Kind::Gz)
    } else if name.ends_with(".xz") {
        Some(Kind::Xz)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    SevenZip,
    Rar,
    Gz,
    Xz,
}

/// What Options → Archives asks for when an archive finishes.
#[derive(Clone, Default)]
pub struct Options {
    /// Where the contents go.
    pub into: Into,
    /// 7-Zip's program when one was chosen; None finds it.
    pub tool: Option<PathBuf>,
    /// Passwords tried in order when the archive is encrypted.
    pub passwords: Vec<String>,
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("into", &self.into)
            .field("tool", &self.tool)
            .field("passwords", &self.passwords.len())
            .finish()
    }
}

/// Where a finished archive's contents go (Options → Archives).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Into {
    /// A folder named after it when it holds several things at its top: one
    /// folder or one file goes straight into the archive's folder.
    #[default]
    Smart,
    /// Always a folder named after it.
    Folder,
    /// Straight into the archive's folder.
    Here,
}

impl Into {
    /// The setting's number, as Options → Archives stores it.
    pub fn from_setting(value: u8) -> Self {
        match value {
            1 => Into::Folder,
            2 => Into::Here,
            _ => Into::Smart,
        }
    }
}

/// The folder the archive is unpacked into: its own name, without the suffix.
pub fn target(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let name = path.file_name()?.to_string_lossy();
    let stem = name
        .strip_suffix(".tar.gz")
        .or_else(|| name.strip_suffix(".tar.bz2"))
        .or_else(|| name.strip_suffix(".tar.xz"))
        .or_else(|| name.strip_suffix(".tgz"))
        .or_else(|| name.strip_suffix(".tbz2"))
        .or_else(|| name.strip_suffix(".txz"))
        .or_else(|| name.strip_suffix(".zip"))
        .or_else(|| name.strip_suffix(".7z"))
        .or_else(|| name.strip_suffix(".rar"))
        .or_else(|| name.strip_suffix(".gz"))
        .or_else(|| name.strip_suffix(".xz"))
        .or_else(|| name.strip_suffix(".tar"))
        .unwrap_or(&name);
    if stem.is_empty() {
        return None;
    }
    Some(parent.join(stem))
}

/// Unpack `path` into its sibling folder. Returns the folder on success.
pub fn unpack(path: &Path, options: &Options) -> Result<PathBuf, String> {
    let into = options.into;
    use crate::i18n::{fmt, isolate, t};
    let kind = kind(path).ok_or_else(|| t("it is not an archive MDM extracts").to_string())?;
    let name = isolate(&path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    ));

    match kind {
        Kind::SevenZip | Kind::Rar | Kind::Gz | Kind::Xz => {
            // No password first, then each saved one in turn: an encrypted
            // archive asks for it before anything is written.
            let mut outcome = unpack_with_7zip(path, &options.tool, None, into);
            if matches!(
                outcome,
                Err(mdm_extract::Error::NeedsPassword | mdm_extract::Error::WrongPassword)
            ) {
                for password in &options.passwords {
                    outcome = unpack_with_7zip(
                        path,
                        &options.tool,
                        Some(password.clone()),
                        into,
                    );
                    if !matches!(
                        outcome,
                        Err(mdm_extract::Error::NeedsPassword | mdm_extract::Error::WrongPassword)
                    ) {
                        break;
                    }
                }
            }
            let report = outcome.map_err(|e| {
                let why = match &e {
                    mdm_extract::Error::NoTool => {
                        t("7z and RAR archives need 7-Zip, which isn't installed").to_string()
                    }
                    mdm_extract::Error::NeedsPassword => t("it needs a password").to_string(),
                    mdm_extract::Error::WrongPassword => t("the password is wrong").to_string(),
                    _ => e.to_string(),
                };
                fmt(
                    t("Couldn't extract {name}: {why}"),
                    &[("name", &name), ("why", &why)],
                )
            })?;
            Ok(report.folder)
        }
        _ => unpack_with_system_tools(path, kind, into),
    }
}

/// One attempt with 7-Zip (or without, when none is installed): where the
/// contents go, the program, and the password to try.
fn unpack_with_7zip(
    path: &Path,
    tool: &Option<PathBuf>,
    password: Option<String>,
    into: Into,
) -> Result<mdm_extract::Report, mdm_extract::Error> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut limits = mdm_extract::Limits::for_archive(size);
    if let Some(volume) = mdm_engine::disk::volume_of(path) {
        limits.total = limits
            .total
            .min(volume.free.saturating_sub(mdm_engine::disk::MARGIN));
    }
    let mut on_file = |_: &Path| {};
    let mut policy = mdm_extract::Policy {
        dest: path.parent().map(Path::to_path_buf).unwrap_or_default(),
        subfolder: match into {
            Into::Smart => mdm_extract::Subfolder::Smart,
            Into::Folder => mdm_extract::Subfolder::Always,
            Into::Here => mdm_extract::Subfolder::Never,
        },
        password,
        limits,
        tool: tool.clone().or_else(mdm_extract::find_7zip),
        hatchzip: None,
        in_place: false,
        runs: None,
        on_file: &mut on_file,
        cancel: None,
    };
    mdm_extract::extract(path, &mut policy)
}

/// The 7-Zip program found on this computer, if any (Options → Archives
/// shows it and lets another one be chosen).
pub fn seven_zip() -> Option<PathBuf> {
    mdm_extract::find_7zip()
}

/// Reads a downloaded archive back, as Options → Archives asks: the system's
/// own tester, or 7-Zip's. Err: what the tool said, cut to a row's length.
pub fn verify(path: &Path, tool: Option<&Path>) -> Result<(), String> {
    let Some(kind) = kind(path) else {
        return Ok(());
    };
    let (program, flag): (PathBuf, &str) = match kind {
        Kind::Zip => (PathBuf::from("unzip"), "-tq"),
        Kind::Gz | Kind::TarGz => (PathBuf::from("gzip"), "-t"),
        Kind::TarBz2 => (PathBuf::from("bzip2"), "-t"),
        Kind::TarXz | Kind::Xz => (PathBuf::from("xz"), "-t"),
        // A plain tar has no checksum to test.
        Kind::Tar => return Ok(()),
        Kind::SevenZip | Kind::Rar => {
            let Some(tool) = tool.map(Path::to_path_buf).or_else(mdm_extract::find_7zip) else {
                return Err(String::new());
            };
            (tool, "t")
        }
    };
    let output = Command::new(&program)
        .arg(flag)
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&output.stderr);
    Err(why.trim().chars().take(160).collect())
}

/// Zip and tar still use the tools the system already has, as before.
fn unpack_with_system_tools(path: &Path, kind: Kind, into: Into) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, isolate, t};
    let name = isolate(&path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    ));
    // A folder of its own only when asked for, or when the archive holds
    // several things; otherwise the contents land beside it.
    let own_folder =
        matches!(into, Into::Folder) || (matches!(into, Into::Smart) && several_things(path, kind));
    let dest = if own_folder {
        target(path).ok_or_else(|| t("The folder to extract into is unclear").to_string())?
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| t("The folder to extract into is unclear").to_string())?
    };
    if own_folder {
        if dest.exists() {
            return Err(fmt(
                t("The folder {folder} is already there"),
                &[("folder", &dest.display().to_string())],
            ));
        }
        std::fs::create_dir_all(&dest).map_err(|e| {
            fmt(
                t("The folder could not be created: {error}"),
                &[("error", &e.to_string())],
            )
        })?;
    }

    let (mut command, flag, dir_flag): (Command, &str, &str) = match kind {
        Kind::Zip => (Command::new("unzip"), "-q", "-d"),
        Kind::Tar => (Command::new("tar"), "-xf", "-C"),
        Kind::TarGz => (Command::new("tar"), "-xzf", "-C"),
        Kind::TarBz2 => (Command::new("tar"), "-xjf", "-C"),
        Kind::TarXz => (Command::new("tar"), "-xJf", "-C"),
        _ => unreachable!("handled by mdm-extract"),
    };
    command.arg(flag).arg(path).arg(dir_flag).arg(&dest);

    let result = command.output().map_err(|e| {
        fmt(
            t("Couldn't extract {name}: {why}"),
            &[("name", &name), ("why", &e.to_string())],
        )
    })?;
    if !result.status.success() {
        if own_folder {
            let _ = std::fs::remove_dir_all(&dest);
        }
        let why = String::from_utf8_lossy(&result.stderr).trim().to_string();
        return Err(fmt(
            t("Couldn't extract {name}: {why}"),
            &[
                ("name", &name),
                ("why", &why.chars().take(160).collect::<String>()),
            ],
        ));
    }
    Ok(dest)
}

/// Does the archive hold more than one thing at its top? A zip or tar is
/// listed with the system's own tool; when that fails, a folder is made, as
/// before.
fn several_things(path: &Path, kind: Kind) -> bool {
    let mut command = match kind {
        Kind::Zip => {
            let mut c = Command::new("unzip");
            c.arg("-Z1");
            c
        }
        Kind::Tar => Command::new("tar"),
        Kind::TarGz => Command::new("tar"),
        Kind::TarBz2 => Command::new("tar"),
        Kind::TarXz => Command::new("tar"),
        _ => return true,
    };
    if kind != Kind::Zip {
        command.arg("-tf");
    }
    let Ok(output) = command.arg(path).output() else {
        return true;
    };
    if !output.status.success() {
        return true;
    }
    top_levels(&String::from_utf8_lossy(&output.stdout)) > 1
}

/// How many different first names the listing has (`a/`, `a/b.txt` are one).
fn top_levels(listing: &str) -> usize {
    let mut names: Vec<&str> = Vec::new();
    for line in listing.lines() {
        let name = line.trim_start_matches("./").trim_end_matches('/');
        let Some(first) = name.split('/').next().filter(|f| !f.is_empty()) else {
            continue;
        };
        if !names.contains(&first) {
            names.push(first);
        }
    }
    names.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn recognises_archive_names() {
        assert_eq!(kind(Path::new("a.zip")), Some(Kind::Zip));
        assert_eq!(kind(Path::new("a.TAR.GZ")), Some(Kind::TarGz));
        assert_eq!(kind(Path::new("a.tar.xz")), Some(Kind::TarXz));
        assert_eq!(kind(Path::new("a.bin")), None);
    }

    #[test]
    fn recognises_archives_needing_7zip() {
        assert_eq!(kind(Path::new("pack.7z")), Some(Kind::SevenZip));
        assert_eq!(kind(Path::new("pack.7z.001")), Some(Kind::SevenZip));
        assert_eq!(kind(Path::new("movie.part1.rar")), Some(Kind::Rar));
        assert_eq!(kind(Path::new("one.gz")), Some(Kind::Gz));
        assert_eq!(kind(Path::new("one.xz")), Some(Kind::Xz));
    }

    #[test]
    fn one_top_name_means_one_thing() {
        assert_eq!(top_levels("pack/\npack/a.txt\npack/b.txt\n"), 1);
        assert_eq!(top_levels("./pack/\n./pack/a.txt\n"), 1);
        assert_eq!(top_levels("a.txt\nb.txt\n"), 2);
        assert_eq!(top_levels("a/\nb.txt\n"), 2);
        assert_eq!(top_levels(""), 0);
    }

    #[test]
    fn the_setting_picks_the_destination() {
        assert_eq!(Into::from_setting(0), Into::Smart);
        assert_eq!(Into::from_setting(1), Into::Folder);
        assert_eq!(Into::from_setting(2), Into::Here);
        assert_eq!(Into::from_setting(9), Into::Smart);
    }

    #[test]
    fn unpacks_beside_the_archive() {
        assert_eq!(
            target(Path::new("/tmp/a/archive.tar.gz")),
            Some(PathBuf::from("/tmp/a/archive"))
        );
        assert_eq!(
            target(Path::new("/tmp/a/pack.zip")),
            Some(PathBuf::from("/tmp/a/pack"))
        );
        assert_eq!(
            target(Path::new("/tmp/a/pack.7z")),
            Some(PathBuf::from("/tmp/a/pack"))
        );
    }
}
