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

/// Where a finished archive's contents go (Options → Archives).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Into {
    /// A folder named after it when it holds several things at its top: one
    /// folder or one file goes straight into the archive's folder.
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
pub fn unpack(path: &Path, into: Into) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, t};
    let kind = kind(path).ok_or_else(|| t("This isn't an archive this can extract").to_string())?;

    match kind {
        Kind::SevenZip | Kind::Rar | Kind::Gz | Kind::Xz => {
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
                password: None,
                limits,
                tool: mdm_extract::find_7zip(),
                hatchzip: None,
                in_place: false,
                runs: None,
                on_file: &mut on_file,
                cancel: None,
            };
            let report = mdm_extract::extract(path, &mut policy).map_err(|e| {
                let why = match &e {
                    mdm_extract::Error::NoTool => {
                        t("7z and RAR archives need 7-Zip, and none was found").to_string()
                    }
                    mdm_extract::Error::NeedsPassword => t("needs a password").to_string(),
                    mdm_extract::Error::WrongPassword => t("wrong password").to_string(),
                    _ => e.to_string(),
                };
                fmt(t("Couldn't extract it: {why}"), &[("why", &why)])
            })?;
            Ok(report.folder)
        }
        _ => unpack_with_system_tools(path, kind, into),
    }
}

/// Zip and tar still use the tools the system already has, as before.
fn unpack_with_system_tools(path: &Path, kind: Kind, into: Into) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, t};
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
            t("Could not run the extractor: {why}"),
            &[("why", &e.to_string())],
        )
    })?;
    if !result.status.success() {
        if own_folder {
            let _ = std::fs::remove_dir_all(&dest);
        }
        let why = String::from_utf8_lossy(&result.stderr).trim().to_string();
        return Err(fmt(
            t("Couldn't extract it: {why}"),
            &[("why", &why.chars().take(160).collect::<String>())],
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
