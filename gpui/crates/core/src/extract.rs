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
            mdm_extract::VolumeKind::RarPart | mdm_extract::VolumeKind::RarOld => {
                Some(Kind::Rar)
            }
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
pub fn unpack(path: &Path) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, t};
    let kind = kind(path)
        .ok_or_else(|| t("This isn't an archive this can extract").to_string())?;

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
                subfolder: mdm_extract::Subfolder::Smart,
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
                    mdm_extract::Error::NeedsPassword => {
                        t("needs a password").to_string()
                    }
                    mdm_extract::Error::WrongPassword => {
                        t("wrong password").to_string()
                    }
                    _ => e.to_string(),
                };
                fmt(t("Couldn't extract it: {why}"), &[("why", &why)])
            })?;
            Ok(report.folder)
        }
        _ => unpack_with_system_tools(path, kind),
    }
}

/// Zip and tar still use the tools the system already has, as before.
fn unpack_with_system_tools(path: &Path, kind: Kind) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, t};
    let into = target(path).ok_or_else(|| t("The folder to extract into is unclear").to_string())?;
    if into.exists() {
        return Err(fmt(
            t("The folder {folder} is already there"),
            &[("folder", &into.display().to_string())],
        ));
    }
    std::fs::create_dir_all(&into).map_err(|e| {
        fmt(
            t("The folder could not be created: {error}"),
            &[("error", &e.to_string())],
        )
    })?;

    let (mut command, flag, dir_flag): (Command, &str, &str) = match kind {
        Kind::Zip => (Command::new("unzip"), "-q", "-d"),
        Kind::Tar => (Command::new("tar"), "-xf", "-C"),
        Kind::TarGz => (Command::new("tar"), "-xzf", "-C"),
        Kind::TarBz2 => (Command::new("tar"), "-xjf", "-C"),
        Kind::TarXz => (Command::new("tar"), "-xJf", "-C"),
        _ => unreachable!("handled by mdm-extract"),
    };
    command.arg(flag).arg(path).arg(dir_flag).arg(&into);

    let result = command.output().map_err(|e| {
        fmt(
            t("Could not run the extractor: {why}"),
            &[("why", &e.to_string())],
        )
    })?;
    if !result.status.success() {
        let _ = std::fs::remove_dir_all(&into);
        let why = String::from_utf8_lossy(&result.stderr).trim().to_string();
        return Err(fmt(
            t("Couldn't extract it: {why}"),
            &[("why", &why.chars().take(160).collect::<String>())],
        ));
    }
    Ok(into)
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
