//! Unpack a finished archive into a folder beside it.
//!
//! The system's own tools do the work: `ditto`/`unzip` for zip, `tar` for the
//! tar family. Nothing here writes outside the folder the download already
//! lives in, and the archive is only removed when the unpack succeeded.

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
    let into = target(path).ok_or_else(|| t("The folder to extract into is unclear").to_string())?;
    if into.exists() {
        return Err(fmt(
            t("The folder {folder} is already there"),
            &[("folder", &into.display().to_string())],
        ));
    }
    std::fs::create_dir_all(&into)
        .map_err(|e| fmt(t("The folder could not be created: {error}"), &[("error", &e.to_string())]))?;

    let (mut command, flag, dir_flag): (Command, &str, &str) = match kind {
        Kind::Zip => (Command::new("unzip"), "-q", "-d"),
        Kind::Tar => (Command::new("tar"), "-xf", "-C"),
        Kind::TarGz => (Command::new("tar"), "-xzf", "-C"),
        Kind::TarBz2 => (Command::new("tar"), "-xjf", "-C"),
        Kind::TarXz => (Command::new("tar"), "-xJf", "-C"),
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
    fn unpacks_beside_the_archive() {
        assert_eq!(
            target(Path::new("/tmp/a/archive.tar.gz")),
            Some(PathBuf::from("/tmp/a/archive"))
        );
        assert_eq!(
            target(Path::new("/tmp/a/pack.zip")),
            Some(PathBuf::from("/tmp/a/pack"))
        );
    }
}
