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

/// The folder the archive is unpacked into: its own name, without the suffix,
/// by the shared rule (`mdm_extract::base_name`, which also names a split
/// volume after its base). `.tar.bz2` isn't a format upstream extracts; its
/// own suffix is stripped here for the system-tool fallback.
pub fn target(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let name = path.file_name()?.to_string_lossy();
    let lower = name.to_lowercase();
    let stem = if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") {
        let ext = if lower.ends_with(".tar.bz2") { ".tar.bz2" } else { ".tbz2" };
        name[..name.len() - ext.len()].to_owned()
    } else {
        mdm_extract::base_name(path)
    };
    if stem.is_empty() {
        return None;
    }
    Some(parent.join(stem))
}

/// Unpack `path` into its sibling folder. Returns the folder on success.
///
/// Every format the shared `mdm-extract` crate reads (zip, tar, tar.gz,
/// tar.xz, gz, xz, 7z and RAR, split volumes included) goes through
/// `mdm_extract::extract`: path checks, staging and safe placement are the
/// original's own. Only `.tar.bz2` (which upstream has no reader for) falls
/// back to the system's `tar`.
pub fn unpack(path: &Path, options: &Options) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, isolate, t};
    let name = isolate(&path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    ));
    let format = mdm_extract::Format::detect(path).map_err(|e| {
        fmt(t("Couldn't extract {name}: {why}"), &[("name", &name), ("why", &e.to_string())])
    })?;
    if format.is_none() {
        if kind(path) == Some(Kind::TarBz2) {
            return unpack_tar_bz2(path, options.into);
        }
        return Err(fmt(
            t("Couldn't extract {name}: {why}"),
            &[("name", &name), ("why", &t("it is not an archive MDM extracts").to_string())],
        ));
    }
    let into = options.into;
    // No password first, then each saved one in turn: an encrypted archive
    // asks for it before anything is written.
    let mut outcome = unpack_with_7zip(path, &options.tool, None, into);
    if matches!(
        outcome,
        Err(mdm_extract::Error::NeedsPassword | mdm_extract::Error::WrongPassword)
    ) {
        for password in &options.passwords {
            outcome = unpack_with_7zip(path, &options.tool, Some(password.clone()), into);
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

/// How long [`answers_as_7zip`] lets a program run before taking it for hung
/// and ending it (#2895): a breaker for a program that never ends, never the
/// time an answer is judged by. 7-Zip answers in milliseconds, but started at a
/// low priority on a busy machine it waited seconds for the processor, up to
/// 10 s measured — which a 5 s limit took for "not 7-Zip".
const HUNG: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether `exe` answers as 7-Zip's command line program (#1525, #2895): run
/// with nothing to do it lists its commands, the one this app extracts with
/// among them, and ends. An archiver's window (`7zFM`, `7zG`, PeaZip) isn't it:
/// on Windows that is read from the file, which is never run; elsewhere it is
/// run without a display, where such a program ends at once. A program still
/// running after [`HUNG`] is ended and isn't it. Never call this on the UI
/// thread: it waits for the program.
pub fn answers_as_7zip(exe: &Path) -> bool {
    if opens_a_window(exe) {
        return false;
    }
    usage(exe).is_some_and(|out| lists_extract(&out))
}

/// Whether `usage`, what a program printed with nothing to do, is 7-Zip's list
/// of commands: the one this app extracts with, however 7z, 7za, 7zz and
/// NanaZipC print it.
fn lists_extract(usage: &str) -> bool {
    usage.contains("x : eXtract files with full paths")
}

/// What `exe` prints when it is run with nothing to do, or `None` when it
/// doesn't end within [`HUNG`] (it is ended then) or can't be started.
fn usage(exe: &Path) -> Option<String> {
    use std::io::Read as _;
    let mut child = check_command(exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        // 7-Zip's errors explain nothing here, and a program that isn't it may
        // print plenty; the usage goes to stdout.
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // Read beside the wait: a program that talks more than a pipe holds would
    // otherwise wait for us while we wait for it.
    let reading = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = out.read_to_string(&mut text);
            text
        })
    });
    let start = std::time::Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(_)) => break true,
            Ok(None) if start.elapsed() < HUNG => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let text = reading.and_then(|reader| reader.join().ok());
    if ended { text } else { None }
}

/// [`usage`]'s run of `exe`: no arguments, and no display (X11's `DISPLAY`,
/// Wayland's `WAYLAND_DISPLAY`), so a program with a window ends at once where
/// there is one instead of showing it until [`HUNG`]; 7-Zip's command line
/// needs neither.
fn check_command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    cmd
}

/// Whether `exe` is a Windows program with a window, read from its file (never
/// run): a command line program, a file that isn't a Windows program, or one
/// that can't be read (an app execution alias such as NanaZip's `NanaZipC.exe`)
/// isn't.
fn opens_a_window(exe: &Path) -> bool {
    use std::io::Read as _;
    let mut head = Vec::new();
    std::fs::File::open(exe)
        .and_then(|file| file.take(64 * 1024).read_to_end(&mut head))
        .is_ok()
        && windows_gui(&head)
}

/// Whether `head`, the start of a file, is a Windows program whose subsystem is
/// "Windows GUI" (2): the DOS header's `MZ`, at its offset 0x3C where the
/// `PE\0\0` signature is, then the 20-byte file header and the optional header,
/// whose subsystem is at its byte 68 (PE32 and PE32+ alike).
fn windows_gui(head: &[u8]) -> bool {
    const SUBSYSTEM_WINDOWS_GUI: u16 = 2;
    let bytes = |at: usize, n: usize| head.get(at..at.checked_add(n)?);
    let word = |at: usize| bytes(at, 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let Some(pe) = bytes(0x3C, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) else {
        return false;
    };
    let pe = pe as usize;
    bytes(0, 2) == Some(&b"MZ"[..])
        && bytes(pe, 4) == Some(&b"PE\0\0"[..])
        && pe
            .checked_add(4 + 20 + 68)
            .and_then(word)
            .is_some_and(|subsystem| subsystem == SUBSYSTEM_WINDOWS_GUI)
}

/// Reads a downloaded archive back, as Options → Archives asks. ZIP, 7z and
/// RAR (split volumes too) go through the shared `mdm_extract::check::test`
/// (in-process for a ZIP, 7-Zip otherwise); the tar/gz/xz family, which the
/// shared check doesn't read, still uses the system's own tester. Err: what
/// the tool said, cut to a row's length.
pub fn verify(path: &Path, tool: Option<&Path>) -> Result<(), String> {
    let Some(kind) = kind(path) else {
        return Ok(());
    };
    if matches!(kind, Kind::Zip | Kind::SevenZip | Kind::Rar) {
        let found = tool
            .map(Path::to_path_buf)
            .or_else(mdm_extract::find_7zip);
        let result = mdm_extract::check::test(
            path,
            &mdm_extract::check::Test {
                tool: found.as_deref(),
                cancel: None,
                progress: None,
            },
        );
        return match result {
            Ok(mdm_extract::Verdict::Whole) => Ok(()),
            Ok(mdm_extract::Verdict::Damaged(damage)) => {
                let said = if damage.entries.is_empty() {
                    damage.said
                } else {
                    format!("{}: {}", damage.entries.join(", "), damage.said)
                };
                Err(said.trim().chars().take(160).collect())
            }
            Err(mdm_extract::Error::Unsupported) => Ok(()),
            Err(e) => Err(e.to_string().trim().chars().take(160).collect()),
        };
    }
    let (program, flag): (PathBuf, &str) = match kind {
        Kind::Gz | Kind::TarGz => (PathBuf::from("gzip"), "-t"),
        Kind::TarBz2 => (PathBuf::from("bzip2"), "-t"),
        Kind::TarXz | Kind::Xz => (PathBuf::from("xz"), "-t"),
        // A plain tar has no checksum to test.
        Kind::Tar => return Ok(()),
        _ => unreachable!("handled by the shared check"),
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

/// `.tar.bz2` isn't a format `mdm-extract` reads: the system's `tar` unpacks
/// it beside the archive, with the same folder choice as the shared policy.
fn unpack_tar_bz2(path: &Path, into: Into) -> Result<PathBuf, String> {
    use crate::i18n::{fmt, isolate, t};
    let name = isolate(&path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    ));
    let own_folder = matches!(into, Into::Folder) || (matches!(into, Into::Smart)
        && several_things(path, Kind::TarBz2));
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
                t("{file} is already there"),
                &[("file", &dest.display().to_string())],
            ));
        }
        std::fs::create_dir_all(&dest).map_err(|e| {
            fmt(
                t("The folder could not be created: {error}"),
                &[("error", &e.to_string())],
            )
        })?;
    }
    let result = Command::new("tar")
        .arg("-xjf")
        .arg(path)
        .arg("-C")
        .arg(&dest)
        .output()
        .map_err(|e| {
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
            &[("name", &name), ("why", &why.chars().take(160).collect::<String>())],
        ));
    }
    Ok(dest)
}

/// Does the archive hold more than one thing at its top? Only the `.tar.bz2`
/// fallback needs this (the shared extractor decides it for every format it
/// reads), listed with `tar`; when that fails, a folder is made, as before.
fn several_things(path: &Path, kind: Kind) -> bool {
    if !matches!(kind, Kind::TarBz2) {
        return true;
    }
    let Ok(output) = Command::new("tar").arg("-tjf").arg(path).output() else {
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

    /// #2895: 7-Zip's usage is recognised by the command this app extracts
    /// with, whichever program of the family printed it.
    #[test]
    fn the_usage_is_recognised_by_the_command_mdm_needs() {
        let usage = "\n7-Zip (z) 24.09 (x64) : Copyright (c) 1999-2024 Igor Pavlov : 2024-11-29\n\n\
             Usage: 7z <command> [<switches>...] <archive_name> [<file_names>...]\n\n\
             <Commands>\n  a : Add files to archive\n  b : Benchmark\n  d : Delete files from archive\n  \
             e : Extract files from archive (without using directory names)\n  \
             h : Calculate hash values for files\n  i : Show information about supported formats\n  \
             l : List contents of archive\n  rn : Rename files in archive\n  t : Test integrity of archive\n  \
             u : Update files to archive\n  x : eXtract files with full paths\n";
        assert!(lists_extract(usage));
        // An archiver that isn't 7-Zip's command line: a GUI's banner, or an
        // empty answer.
        assert!(!lists_extract("PeaZip 9.7.0\n"));
        assert!(!lists_extract(""));
        // The `e` command alone isn't it: only the full-path one is.
        assert!(!lists_extract("  e : Extract files from archive\n"));
    }

    /// #2895: a program that doesn't answer as 7-Zip's command line is
    /// refused, and one that can't be started doesn't wait out the limit.
    #[test]
    fn a_program_that_does_not_answer_as_7zip_is_refused() {
        assert!(!answers_as_7zip(Path::new("no-such-7z")));
        // A real program that ends at once, printing nothing.
        assert!(!answers_as_7zip(Path::new("/bin/echo")));
    }

    /// The real 7-Zip found on this computer answers as 7-Zip (the program
    /// picked in Options → Archives is judged the same way).
    #[test]
    fn the_7zip_found_here_answers_as_7zip() {
        if let Some(exe) = seven_zip() {
            assert!(!opens_a_window(&exe), "{}", exe.display());
            assert!(answers_as_7zip(&exe), "{}", exe.display());
        }
    }

    /// The start of a Windows program: `MZ`, the PE header at 0x80, the
    /// `subsystem` in its optional header (`machine`: x64's, PE32+'s header).
    fn pe_head(subsystem: u16) -> Vec<u8> {
        let mut head = vec![0u8; 0x200];
        head[..2].copy_from_slice(b"MZ");
        head[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        head[0x80..0x84].copy_from_slice(b"PE\0\0");
        head[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        head[0x98..0x9A].copy_from_slice(&0x20Bu16.to_le_bytes());
        head[0x80 + 92..0x80 + 94].copy_from_slice(&subsystem.to_le_bytes());
        head
    }

    /// A program with a window (an archiver's, picked by mistake) is known from
    /// its header and never run; a command line program, or anything that isn't
    /// a whole Windows program, is.
    #[test]
    fn a_program_with_a_window_is_known_from_its_header() {
        assert!(windows_gui(&pe_head(2)));
        assert!(!windows_gui(&pe_head(3)), "a command line program");
        let mut cut = pe_head(2);
        cut.truncate(0x80 + 93);
        assert!(!windows_gui(&cut), "cut short");
        let mut far = pe_head(2);
        far[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!windows_gui(&far), "a header beyond the file");
        assert!(!windows_gui(b"#!/bin/sh\necho\n"));
        assert!(!windows_gui(b""));
        // This test's own program: a console one, on every system it runs on.
        let me = std::env::current_exe().unwrap();
        assert!(!opens_a_window(&me), "{}", me.display());
        assert!(!opens_a_window(Path::new("no-such-program.exe")));
        // Windows' File Explorer is a program with a window, read only.
        if let Some(windows) = std::env::var_os("SystemRoot") {
            let explorer = Path::new(&windows).join("explorer.exe");
            assert!(opens_a_window(&explorer), "{}", explorer.display());
            let cmd = Path::new(&windows).join("System32").join("cmd.exe");
            assert!(!opens_a_window(&cmd), "{}", cmd.display());
        }
    }

    /// The check runs a program without a display: on Linux one with a window
    /// ends at once instead of showing it (`usage` sets the environment).
    #[test]
    fn the_check_runs_a_program_without_a_display() {
        let cmd = check_command(Path::new("7z"));
        let envs: Vec<_> = cmd.get_envs().collect();
        for var in ["DISPLAY", "WAYLAND_DISPLAY"] {
            assert!(
                envs.contains(&(std::ffi::OsStr::new(var), None)),
                "{var} kept"
            );
        }
    }
}
