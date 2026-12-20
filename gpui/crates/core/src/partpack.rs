//! An unfinished download as one file, to go on with it on another computer
//! (#2698, #3117).
//!
//! Right-click → Export unfinished download... writes a stopped download's
//! data so far, its segments, its address and referrer and its file name to
//! `<file name>.mdmpart`; Import unfinished download... on another computer
//! reads it into a folder the person picks, and the download comes into the
//! list stopped: Resume goes on from where it stopped there.
//!
//! The file is a ZIP of two stored entries:
//!
//! - `mdm-unfinished.json`: `{ "mdm_unfinished": 1, "mdm_version": "0.6.0",
//!   "file_name", "referer", "page", "description", "resume": <the engine's
//!   resume state>, "private": ... }`. The resume state is the engine's own
//!   (`mdm_engine::state::ResumeState`: the addresses, the size, the
//!   validators, the segments), its `dest` only the file's name: no folder of
//!   the computer it came from.
//! - `data.bin`: the bytes on disk of each segment, `[start, cursor)`, one
//!   after the other in the segments' order.
//!
//! Request headers and cookies hold sign-ins: they are in it (`private`) only
//! when the person ticks it in the export window, which says so; without it, a
//! sign-in in an address is taken out too.
//!
//! Imported, the file is untrusted ([`read`]): its sizes are capped, nothing
//! in it names a place on this computer (the file's name must be a plain
//! name, and the person picks the folder), its addresses must be web or FTP
//! ones, and its segments must lie inside the file, in order, apart, and hold
//! exactly the data it carries, whose checksum is checked as it is written
//! ([`take`]). Anything else refuses the whole file with the reason, and
//! nothing of it stays on the disk.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use mdm_engine::planner::SavedSegment;
use mdm_engine::state::{ResumeState, state_path};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n::{fmt, isolate, ltr, percent, t};
use crate::task::{Category, Status, Task};

/// The format written now: `"mdm_unfinished": 1`. A file with a higher number
/// is refused (its data may be laid out in a way this version can't read).
pub const FORMAT: u64 = 1;
/// The key that says a file is an unfinished download's package, its format's
/// number.
const TAG: &str = "mdm_unfinished";
/// The package's extension: `<file name>.mdmpart`.
pub const EXTENSION: &str = "mdmpart";
/// Its entries.
const MANIFEST: &str = "mdm-unfinished.json";
const DATA: &str = "data.bin";
/// The largest description read; a real one is a few hundred bytes.
const MAX_MANIFEST: u64 = 1 << 20;
/// The largest file a package may be of (16 TiB).
pub const MAX_SIZE: u64 = 1 << 44;
/// The most segments a package may list (the engine's are a few dozen).
const MAX_SEGMENTS: usize = 4096;
/// How much is copied at a time.
const CHUNK: usize = 1 << 20;

/// A download's request data that holds sign-ins: in a package only when the
/// person ticks it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Private {
    /// Its own request headers (Connection settings), Cookie and
    /// Authorization among them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    /// The browser's cookies it was started with (`Cookie`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cookies: Option<String>,
}

impl Private {
    pub fn is_empty(&self) -> bool {
        self.headers.is_empty() && self.cookies.as_deref().is_none_or(str::is_empty)
    }
}

/// The package's description of the download.
#[derive(Serialize, Deserialize)]
struct Manifest {
    mdm_unfinished: u64,
    #[serde(default)]
    mdm_version: Option<String>,
    file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    referer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    resume: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private: Option<Private>,
}

/// Whether the download can be exported now: one of our own engine's file
/// downloads (not a torrent, video, gallery or aria2 transfer), stopped
/// part-way with bytes on disk, not moving, and an address MDM can resume.
pub fn exportable(task: &Task) -> bool {
    task.torrent_hash.is_none()
        && task.torrent_id.is_none()
        && task.video_id.is_none()
        && !task.is_video_group()
        && task.gallery_id.is_none()
        && task.aria2_gid.is_none()
        && !task.status.is_active()
        && matches!(task.status, Status::Paused | Status::Failed | Status::Queued)
        && task.done > 0
        && !task.source.is_empty()
        && url::Url::parse(&task.source)
            .ok()
            .is_some_and(|u| mdm_engine::supported(&u))
}

/// What an export takes from the list's row.
#[derive(Clone, Debug)]
pub struct Source {
    pub dest: PathBuf,
    pub file_name: String,
    pub referer: Option<String>,
    pub page: Option<String>,
    pub description: String,
    pub size: Option<u64>,
    pub downloaded: u64,
    /// What it has of request data that holds sign-ins (written only when
    /// ticked).
    pub private: Private,
}

impl Source {
    pub fn of(task: &Task) -> Source {
        Source {
            dest: task.path(),
            file_name: task.name.clone(),
            referer: task.referer.clone(),
            page: None,
            description: String::new(),
            size: task.size,
            downloaded: task.done,
            private: Private {
                headers: task.own.headers.clone(),
                cookies: task.cookies.clone().filter(|c| !c.is_empty()),
            },
        }
    }

    /// The package's name the Save dialog proposes: `<file name>.mdmpart`.
    pub fn package_name(&self) -> String {
        let name = mdm_engine::naming::sanitize(&self.file_name);
        let name = if name.trim().is_empty() {
            "download".to_owned()
        } else {
            name
        };
        format!("{name}.{EXTENSION}")
    }
}

/// Why a package isn't imported (or a download not exported).
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a ZIP, no description, a description that isn't one, or a file cut
    /// short.
    NotPackage,
    /// Exported by a newer MDM, in a format this one can't read.
    Newer(Option<String>),
    /// Its file name isn't a plain name (a folder, `..`, a drive or a device in
    /// it).
    Name,
    /// An address that isn't a web or FTP one (`file:`, `javascript:`, a
    /// magnet link...).
    Address,
    /// Its sizes don't add up: segments outside the file, overlapping or out
    /// of order, too many, a file too large, or data that isn't what the
    /// segments hold.
    Sizes,
    /// Its data couldn't be read back as it was written (a checksum that
    /// doesn't match, an end cut short).
    Damaged,
    /// Export: the download has no resume state or part file to go on from.
    NotResumable,
    /// The system's reason (a disk full, a folder that can't be written...).
    Io(String),
}

impl Refused {
    /// The reason, in the interface language.
    pub fn text(&self) -> String {
        match self {
            Refused::NotPackage => t(
                "This file isn't an unfinished download exported by Mister Download Manager, or it is cut short.",
            )
            .into(),
            Refused::Newer(version) => fmt(
                t("This file was exported by a newer Mister Download Manager ({version}): update this one to import it."),
                &[("version", &ltr(version.as_deref().unwrap_or("?")))],
            ),
            Refused::Name => t(
                "The file name in it isn't a plain file name (it has a folder or .. in it), so it isn't imported.",
            )
            .into(),
            Refused::Address => t(
                "Its address isn't a web or FTP address (http, https, ftp), so it isn't imported.",
            )
            .into(),
            Refused::Sizes => t(
                "Its sizes don't add up (the parts it lists don't match the data in it), so it isn't imported.",
            )
            .into(),
            Refused::Damaged => t(
                "Its data is damaged (it doesn't read back as it was written), so it isn't imported.",
            )
            .into(),
            Refused::NotResumable => t(
                "This download can't go on from where it stopped (its unfinished file isn't there), so there is nothing to export.",
            )
            .into(),
            Refused::Io(e) => fmt(
                t("The file could not be read or written: {error}"),
                &[("error", e)],
            ),
        }
    }
}

impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Self {
        Refused::Io(e.to_string())
    }
}

/// Whether `segments` are a `size`-byte file's: each inside it and not empty,
/// its cursor between its start and end, in order and apart, at most
/// [`MAX_SEGMENTS`].
pub fn segments_fit(size: u64, segments: &[SavedSegment]) -> bool {
    if size == 0 || size > MAX_SIZE || segments.len() > MAX_SEGMENTS {
        return false;
    }
    let mut after = 0;
    for s in segments {
        if s.start < after || s.start >= s.end || s.cursor < s.start || s.cursor > s.end {
            return false;
        }
        if s.end > size {
            return false;
        }
        after = s.end;
    }
    true
}

/// Bytes of the data the segments hold (each `[start, cursor)`).
fn held(segments: &[SavedSegment]) -> u64 {
    segments.iter().map(|s| s.cursor - s.start).sum()
}

/// A web or FTP address, as Add URL takes one for MDM's engine.
fn address_ok(u: &url::Url) -> bool {
    mdm_engine::supported(u)
}

/// The package's description for `src` with its resume state `state`:
/// without `private`, no request header, no cookie and no sign-in in any
/// address.
fn manifest(src: &Source, state: &ResumeState, private: bool) -> Result<Vec<u8>, Refused> {
    let mut resume = serde_json::to_value(state).map_err(|e| Refused::Io(e.to_string()))?;
    // Only the file's name: no folder of this computer goes along.
    resume["dest"] = Value::String(src.file_name.clone());
    let m = Manifest {
        mdm_unfinished: FORMAT,
        mdm_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        file_name: src.file_name.clone(),
        referer: src.referer.clone(),
        page: src.page.clone(),
        description: src.description.clone(),
        resume,
        private: (private && !src.private.is_empty()).then(|| src.private.clone()),
    };
    let mut v = serde_json::to_value(&m).map_err(|e| Refused::Io(e.to_string()))?;
    if !private && let Some(o) = v.as_object_mut() {
        o.remove("private");
        for (_, field) in o.iter_mut() {
            crate::listbackup::scrub_logins(field, false);
        }
    }
    serde_json::to_vec_pretty(&v).map_err(|e| Refused::Io(e.to_string()))
}

/// Progress of a copy beside the window: bytes done, and a stop asked.
#[derive(Clone, Default)]
pub struct Copying {
    pub done: Arc<AtomicU64>,
    pub stop: Arc<AtomicBool>,
}

impl Copying {
    fn add(&self, n: u64) -> Result<(), Refused> {
        self.done.fetch_add(n, Ordering::Relaxed);
        if self.stop.load(Ordering::Relaxed) {
            return Err(Refused::Io(t("Cancelled").into()));
        }
        Ok(())
    }
}

/// Export: `src`'s package written to `to` (beside the window's thread). It is
/// written under a temporary name beside `to` and named only once whole, so a
/// stop or a full disk leaves no half package behind. The bytes of data
/// written.
pub fn export(src: &Source, private: bool, to: &Path, copying: &Copying) -> Result<u64, Refused> {
    mdm_engine::naming::wait_settled(&src.dest);
    let state = ResumeState::load(&state_path(&src.dest)).map_err(|_| Refused::NotResumable)?;
    if !segments_fit(state.size, &state.segments) {
        return Err(Refused::Sizes);
    }
    let part_path = mdm_engine::naming::part_path(&src.dest);
    let mut part = std::fs::File::open(&part_path).map_err(|_| Refused::NotResumable)?;
    if part.metadata()?.len() != state.size {
        return Err(Refused::Sizes);
    }
    let text = manifest(src, &state, private)?;
    let mut tmp = to.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let written = (|| -> Result<u64, Refused> {
        let file = std::fs::File::create(&tmp)?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file(MANIFEST, stored).map_err(zip_error)?;
        zip.write_all(&text)?;
        let total = held(&state.segments);
        zip.start_file(DATA, stored.large_file(total >= u64::from(u32::MAX)))
            .map_err(zip_error)?;
        let mut buf = vec![0u8; CHUNK];
        for s in &state.segments {
            part.seek(SeekFrom::Start(s.start))?;
            let mut left = s.cursor - s.start;
            while left > 0 {
                let n = left.min(CHUNK as u64) as usize;
                part.read_exact(&mut buf[..n])?;
                zip.write_all(&buf[..n])?;
                left -= n as u64;
                copying.add(n as u64)?;
            }
        }
        let out = zip.finish().map_err(zip_error)?;
        let file = out
            .into_inner()
            .map_err(|e| Refused::Io(e.error().to_string()))?;
        file.sync_all()?;
        Ok(total)
    })();
    match written {
        Ok(total) => {
            std::fs::rename(&tmp, to)?;
            Ok(total)
        }
        Err(e) => {
            // Only the temporary file this export made.
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn zip_error(e: zip::result::ZipError) -> Refused {
    match e {
        zip::result::ZipError::Io(e) => Refused::Io(e.to_string()),
        _ => Refused::NotPackage,
    }
}

/// An unfinished download read from a package, checked ([`read`]), not on the
/// disk yet.
#[derive(Clone, Debug)]
pub struct Incoming {
    /// The package.
    pub file: PathBuf,
    pub version: Option<String>,
    pub file_name: String,
    pub referer: Option<String>,
    pub page: Option<String>,
    pub description: String,
    /// The engine's resume state (its `dest` set by [`take`]).
    pub state: ResumeState,
    /// Request headers and cookies, when the person who exported it ticked
    /// them.
    pub private: Option<Private>,
}

impl Incoming {
    /// Bytes of the file it holds.
    pub fn held(&self) -> u64 {
        held(&self.state.segments)
    }
}

/// Import, the file chosen: the package read and checked (beside the window's
/// thread). Its data is checked again as it is written ([`take`]).
pub fn read(path: &Path) -> Result<Incoming, Refused> {
    let file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(zip_error)?;
    let text = {
        let entry = zip.by_name(MANIFEST).map_err(zip_error)?;
        if entry.size() > MAX_MANIFEST || entry.compression() != zip::CompressionMethod::Stored {
            return Err(Refused::NotPackage);
        }
        let mut text = Vec::new();
        entry
            .take(MAX_MANIFEST + 1)
            .read_to_end(&mut text)
            .map_err(|_| Refused::Damaged)?;
        text
    };
    let v: Value = serde_json::from_slice(&text).map_err(|_| Refused::NotPackage)?;
    let format = v
        .get(TAG)
        .and_then(Value::as_u64)
        .ok_or(Refused::NotPackage)?;
    if format > FORMAT {
        let version = v
            .get("mdm_version")
            .and_then(Value::as_str)
            .map(str::to_owned);
        return Err(Refused::Newer(version));
    }
    let m: Manifest = serde_json::from_value(v).map_err(|_| Refused::NotPackage)?;
    let mut state: ResumeState =
        serde_json::from_value(m.resume).map_err(|_| Refused::NotPackage)?;
    if state.version != mdm_engine::state::VERSION {
        return Err(Refused::Newer(m.mdm_version));
    }
    if !crate::listbackup::plain_file_name(&m.file_name) {
        return Err(Refused::Name);
    }
    if !address_ok(&state.url) || !address_ok(&state.final_url) {
        return Err(Refused::Address);
    }
    if !segments_fit(state.size, &state.segments) {
        return Err(Refused::Sizes);
    }
    let want = held(&state.segments);
    {
        let data = zip.by_name(DATA).map_err(zip_error)?;
        if data.compression() != zip::CompressionMethod::Stored
            || data.size() != want
            || data.compressed_size() != want
            || want > len
        {
            return Err(Refused::Sizes);
        }
    }
    // Set by `take`; nothing of the computer it came from.
    state.dest = PathBuf::from(&m.file_name);
    Ok(Incoming {
        file: path.to_owned(),
        version: m.mdm_version,
        file_name: m.file_name,
        referer: m
            .referer
            .filter(|r| url::Url::parse(r).is_ok_and(|u| address_ok(&u))),
        page: m
            .page
            .filter(|p| url::Url::parse(p).is_ok_and(|u| address_ok(&u))),
        description: m.description,
        state,
        private: m.private.filter(|p| !p.is_empty()),
    })
}

/// `place` numbered: `dir/stem (n).ext`.
fn numbered(place: &Path, n: u32) -> PathBuf {
    let stem = place
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = match place.extension() {
        Some(ext) => format!("{stem} ({n}).{}", ext.to_string_lossy()),
        None => format!("{stem} ({n})"),
    };
    place.with_file_name(name)
}

/// The place in `folder` an import saves to: the file's name, numbered when
/// that name, its part file or its resume state is there already (nothing
/// there is ever replaced).
fn free_place(folder: &Path, name: &str) -> Option<PathBuf> {
    let first = folder.join(name);
    let taken = |p: &Path| {
        p.exists() || mdm_engine::naming::part_path(p).exists() || state_path(p).exists()
    };
    std::iter::once(first.clone())
        .chain((2..1000).map(|n| numbered(&first, n)))
        .find(|p| !taken(p))
}

/// Import, the folder chosen: the part file made in `folder` (beside the
/// window's thread), the package's data written at its places, its checksum
/// checked, then its resume state. On any failure nothing of it stays (only
/// the files this import made are removed). Its place.
pub fn take(inc: &Incoming, folder: &Path, copying: &Copying) -> Result<PathBuf, Refused> {
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(Refused::Io(t("The folder isn't there.").into()));
    }
    let dest = free_place(folder, &inc.file_name).ok_or(Refused::Name)?;
    let _reserved = mdm_engine::naming::reserve(&dest)
        .ok_or_else(|| Refused::Io(t("The file is in use").into()))?;
    let part_path = mdm_engine::naming::part_path(&dest);
    let mut part = mdm_engine::state::create_part(&dest, inc.state.size)?;
    let written = (|| -> Result<(), Refused> {
        let file = std::fs::File::open(&inc.file)?;
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(zip_error)?;
        let mut data = zip.by_name(DATA).map_err(zip_error)?;
        if data.size() != inc.held() || data.compression() != zip::CompressionMethod::Stored {
            return Err(Refused::Sizes);
        }
        let mut buf = vec![0u8; CHUNK];
        for s in &inc.state.segments {
            part.seek(SeekFrom::Start(s.start))?;
            let mut left = s.cursor - s.start;
            while left > 0 {
                let n = left.min(CHUNK as u64) as usize;
                data.read_exact(&mut buf[..n]).map_err(|_| Refused::Damaged)?;
                part.write_all(&buf[..n])?;
                left -= n as u64;
                copying.add(n as u64)?;
            }
        }
        // At its end the entry's reader checks its CRC-32.
        let mut end = [0u8; 1];
        if data.read(&mut end).map_err(|_| Refused::Damaged)? != 0 {
            return Err(Refused::Damaged);
        }
        part.sync_all()?;
        let mut state = inc.state.clone();
        state.dest = dest.clone();
        state.write(&state_path(&dest))?;
        Ok(())
    })();
    match written {
        Ok(()) => Ok(dest),
        Err(e) => {
            drop(part);
            // Only what this import made: its part file and resume state.
            let _ = std::fs::remove_file(&part_path);
            let _ = std::fs::remove_file(state_path(&dest));
            Err(e)
        }
    }
}

/// The list's row for an import written at `dest`: stopped, its bytes so far
/// counted, its address, referrer and page, and its request headers and
/// cookies when the package has them.
pub fn task(inc: &Incoming, id: u64, dest: PathBuf) -> Task {
    let dir = dest
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dest.clone());
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| inc.file_name.clone());
    let mut task = Task::new(id, name, dir);
    task.source = inc.state.url.as_str().to_owned();
    task.host = crate::store::host_of(&task.source);
    task.size = Some(inc.state.size);
    task.done = inc.held();
    task.status = Status::Paused;
    task.checksum = inc
        .state
        .checksum
        .as_ref()
        .map(|hash| hash.display())
        .unwrap_or_default();
    task.referer = inc.referer.clone();
    let category = Category::of(&task.name);
    task.category = category;
    if let Some(p) = &inc.private {
        task.own.headers = p.headers.clone();
        task.cookies = p.cookies.clone();
    }
    task
}

/// A size and a share of it: `1.20 GB of 2.00 GB (60%)`.
fn so_far(done: u64, size: u64) -> String {
    let share = if size == 0 {
        0.0
    } else {
        done as f64 / size as f64
    };
    fmt(
        t("{done} of {size} ({percent})"),
        &[
            ("done", &ltr(&crate::bytes(done))),
            ("size", &ltr(&crate::bytes(size))),
            ("percent", &ltr(&percent(share, 0))),
        ],
    )
}

/// What the notice says once a package was saved.
pub fn saved_text(path: &Path, src: &Source) -> String {
    fmt(
        t("Saved to {file}, with {so_far} downloaded. Import it on the other computer with Tasks → Import → Unfinished download..."),
        &[
            (
                "file",
                &isolate(
                    &path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
            ),
            ("so_far", &so_far(src.downloaded, src.size.unwrap_or(0))),
        ],
    )
}

/// What the notice says once an import is in the list.
pub fn imported_text(inc: &Incoming) -> String {
    fmt(
        t("{file} is in the list, stopped at {percent}: Resume goes on from there."),
        &[
            ("file", &isolate(&inc.file_name)),
            (
                "percent",
                &ltr(&percent(
                    inc.held() as f64 / inc.state.size.max(1) as f64,
                    0,
                )),
            ),
        ],
    )
}

/// The Export unfinished download window's lines above its check box.
pub fn export_lines(src: &Source) -> Vec<String> {
    let mut out = vec![fmt(
        t("{file}: {so_far} downloaded."),
        &[
            ("file", &isolate(&src.file_name)),
            ("so_far", &so_far(src.downloaded, src.size.unwrap_or(0))),
        ],
    )];
    out.push(t("The file holds the data downloaded so far, its address, referrer and file name. On another computer, Tasks → Import → Unfinished download... goes on from where it stopped.").into());
    out
}

/// The note under "Include request headers and cookies".
pub fn private_note(src: &Source) -> &'static str {
    if src.private.is_empty() {
        t("This download has no request headers or cookies of its own.")
    } else {
        t("They hold private data: whoever has the file can use your sign-ins on that site.")
    }
}

/// The Import unfinished download window's lines above the folder.
pub fn import_lines(inc: &Incoming) -> Vec<String> {
    let host = inc.state.url.host_str().unwrap_or_default();
    let mut out = vec![fmt(
        t("{file}: {so_far} downloaded from {site}, exported by Mister Download Manager {version}."),
        &[
            ("file", &isolate(&inc.file_name)),
            ("so_far", &so_far(inc.held(), inc.state.size)),
            ("site", &ltr(host)),
            ("version", &ltr(inc.version.as_deref().unwrap_or("?"))),
        ],
    )];
    if inc.private.is_some() {
        out.push(t("It holds request headers or cookies (private data, sign-ins) from the computer it was exported on: they are used for this download only.").into());
    }
    out.push(t("It comes into the list stopped: Resume goes on from where it stopped. If the file changed on the server since, it starts again from the beginning.").into());
    out
}

/// The package's file name with its extension, as the Save dialog proposes it:
/// `<name>.mdmpart`, and `<name>.mdmpart` in the Open dialog too.
pub fn package_filter() -> (&'static str, &'static str) {
    ("MDM unfinished download", EXTENSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-partpack-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state(dest: &Path, size: u64, segments: Vec<SavedSegment>) -> ResumeState {
        let url = url::Url::parse("https://files.example.test/big.bin").unwrap();
        let mut s = ResumeState::new(url.clone(), url, dest.to_path_buf(), size, Default::default());
        s.segments = segments;
        s
    }

    #[test]
    fn a_package_round_trips_its_data_and_checks_sizes() {
        let dir = scratch("roundtrip");
        let dest = dir.join("big.bin");
        // A 10-byte file with bytes 0..=3 and 6..=7 present.
        let part = mdm_engine::naming::part_path(&dest);
        std::fs::write(&part, b"ABCD\x00\x00EF\x00\x00").unwrap();
        let segs = vec![
            SavedSegment { start: 0, cursor: 4, end: 5 },
            SavedSegment { start: 5, cursor: 7, end: 10 },
        ];
        state(&dest, 10, segs.clone()).write(&state_path(&dest)).unwrap();
        let mut task = Task::new(1, "big.bin", &dir);
        task.source = "https://files.example.test/big.bin".into();
        task.size = Some(10);
        task.done = 6;
        task.status = Status::Paused;
        task.own.headers = vec![("Cookie".into(), "sid=S3CRET".into())];
        let src = Source::of(&task);
        assert!(exportable(&task));
        let pkg = dir.join(src.package_name());
        let copying = Copying::default();
        let n = export(&src, false, &pkg, &copying).unwrap();
        assert_eq!(n, 6);
        let inc = read(&pkg).unwrap();
        assert_eq!(inc.file_name, "big.bin");
        assert_eq!(inc.held(), 6);
        assert!(inc.private.is_none());

        let out = scratch("roundtrip-out");
        let placed = take(&inc, &out, &copying).unwrap();
        assert_eq!(placed, out.join("big.bin"));
        assert!(mdm_engine::naming::part_path(&placed).exists());
        assert!(state_path(&placed).exists());
        let back = ResumeState::load(&state_path(&placed)).unwrap();
        assert_eq!(back.segments, segs);
        assert_eq!(back.size, 10);

        // Private data only when asked.
        let pkg2 = dir.join("with-private.mdmpart");
        export(&src, true, &pkg2, &copying).unwrap();
        let inc2 = read(&pkg2).unwrap();
        assert!(inc2.private.as_ref().is_some_and(|p| !p.headers.is_empty()));
    }

    #[test]
    fn sizes_that_do_not_add_up_are_refused() {
        let ok = vec![
            SavedSegment { start: 0, cursor: 4, end: 5 },
            SavedSegment { start: 5, cursor: 7, end: 10 },
        ];
        assert!(segments_fit(10, &ok));
        assert!(!segments_fit(9, &ok), "outside the file");
        let overlapping = vec![
            SavedSegment { start: 0, cursor: 2, end: 6 },
            SavedSegment { start: 5, cursor: 6, end: 9 },
        ];
        assert!(!segments_fit(10, &overlapping));
        let good = vec![SavedSegment { start: 0, cursor: 3, end: 4 }];
        assert!(segments_fit(4, &good));
        let cursor_past_end = vec![SavedSegment { start: 0, cursor: 5, end: 4 }];
        assert!(!segments_fit(4, &cursor_past_end));
    }
}
