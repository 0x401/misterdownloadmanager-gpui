//! The download list on disk — the original's own `downloads.json`.
//!
//! The egui program and this one read and write one list, so the folder is the
//! original's (`~/Library/Application Support/misterdownloadmanager`) and the
//! file is its document:
//!
//! ```json
//! { "version": 3, "saved_by": "0.6.1", "next_id": 13, "items": [ … ],
//!   "columns": { … }, "settings": { … }, "queues": [ … ] }
//! ```
//!
//! Like upstream 0.6.1, every save writes `downloads.json.newest.bak`, a copy
//! older MDMs never touch, and a list saved by a newer MDM's copy is never
//! written over here. A damaged list is put aside as `.corrupt-<stamp>.bak`,
//! the newest readable generation opens, and the start says what happened.
//!
//! Every field this program knows is mapped to and from its own [`Task`]; every
//! field it does not know (a torrent's spec, a video's, a package's, a row's log)
//! is carried through untouched, and on save only what this program actually
//! changed is written back. So a row the original saved comes back exactly as it
//! was, and a row this program added is a row the original can open.
//!
//! `settings` lives in the same document (the original keeps it there), so
//! [`shared_settings`] and [`patch_shared_settings`] read and write that object
//! without touching anything else in the file.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::task::{Category, Status, Task};

/// The document's name inside the data folder.
const FILE: &str = "downloads.json";

/// The list format the original writes now (#2730: 3).
const VERSION: u64 = 3;

/// How long after an older MDM put a 0.6.0 list aside its downloads are still
/// brought back; how many older lists are kept beside the restored one.
const ASIDE_RECENT: u64 = 30 * 24 * 3600;
const OLDER_KEPT: usize = 3;

/// A `data` folder beside the executable turns this into a portable copy:
/// the list, the settings and the single-instance socket all live there, so
/// the whole program can be carried on a USB stick. Decided once at startup.
pub fn portable_dir() -> Option<PathBuf> {
    static PORTABLE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PORTABLE
        .get_or_init(|| {
            let dir = std::env::current_exe().ok()?.parent()?.join("data");
            if !dir.is_dir() {
                return None;
            }
            let probe = dir.join(".write-test");
            let writable = std::fs::write(&probe, b"").is_ok();
            let _ = std::fs::remove_file(&probe);
            writable.then_some(dir)
        })
        .clone()
}

/// Where the list lives: the original's own folder, worked out by the command
/// channel (`MDM_DATA_DIR` when set, a portable copy's `data` folder, else the
/// platform's application-support folder). One source of truth, so the CLI,
/// the MCP server and both programs open the same list.
pub fn data_dir() -> PathBuf {
    mdm_ipc::data_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// The list's file.
pub fn path() -> PathBuf {
    data_dir().join(FILE)
}

/// `rows` as the original's item objects for a list backup (#3051): the item
/// the list file keeps where it has one (with what this program changed), a
/// fresh one otherwise.
pub fn backup_items(rows: &[Task]) -> Vec<Value> {
    let doc = read_doc(&path());
    let empty = Vec::new();
    let before = doc.get("items").and_then(Value::as_array).unwrap_or(&empty);
    rows.iter()
        .filter_map(|row| {
            let origin = before
                .iter()
                .find(|item| item.get("id").and_then(Value::as_u64) == Some(row.id));
            match origin.and_then(Value::as_object) {
                Some(origin) => Some(Value::Object(patch(origin, row))),
                None => fresh(row).map(Value::Object),
            }
        })
        .collect()
}

/// The row an item of a list backup reads as (#3051); None when it isn't a
/// row this program can use (no address or file name).
pub fn task_from_item(value: &Value) -> Option<Task> {
    let item = value.as_object()?;
    let url = item.get("url").and_then(Value::as_str)?;
    let name = item.get("file_name").and_then(Value::as_str)?;
    if url.trim().is_empty() || name.trim().is_empty() {
        return None;
    }
    Some(task_of(item))
}

/// The list format's number, for a list backup (#3051).
pub const LIST_VERSION: u64 = VERSION;

/// Why a list wasn't read as it stood; shown once at the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It didn't parse; `kept` is the file's name where it was put aside.
    Damaged { kept: String, copy: bool },
    /// It is there but couldn't be read; not saved over. `copy`: a generation opened.
    Unreadable { copy: bool },
}

impl Trouble {
    /// What the start says about it.
    pub fn said(&self) -> String {
        use crate::i18n::{fmt, ltr, t};
        match self {
            Trouble::Damaged { kept, copy: true } => {
                let file = ltr(kept);
                fmt(
                    t("The download list was damaged. An earlier copy is open; the damaged one is kept as {file}."),
                    &[("file", &file)],
                )
            }
            Trouble::Damaged { kept, copy: false } => {
                let file = ltr(kept);
                fmt(
                    t("The download list was damaged and no earlier copy could be read. MDM starts with an empty list; the damaged one is kept as {file}."),
                    &[("file", &file)],
                )
            }
            Trouble::Unreadable { copy: true } => t(
                "The download list can't be read. An earlier copy is open; changes aren't saved until it can be.",
            )
            .to_owned(),
            Trouble::Unreadable { copy: false } => t(
                "The download list can't be read. MDM starts with an empty list and doesn't save over the real one.",
            )
            .to_owned(),
        }
    }
}

fn start_trouble() -> &'static Mutex<Option<Trouble>> {
    static TROUBLE: OnceLock<Mutex<Option<Trouble>>> = OnceLock::new();
    TROUBLE.get_or_init(|| Mutex::new(None))
}

/// The damage/readability notice from the last [`load`], once.
pub fn take_trouble() -> Option<Trouble> {
    start_trouble().lock().unwrap().take()
}

/// Lists that exist but couldn't be read, or that don't read and couldn't be
/// put aside: never saved over.
fn blocked() -> &'static Mutex<HashSet<PathBuf>> {
    static BLOCKED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    BLOCKED.get_or_init(Default::default)
}

/// Lists whose `newest.bak` came from a newer MDM: never overwritten here.
fn newer_copy_held() -> &'static Mutex<HashSet<PathBuf>> {
    static HELD: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    HELD.get_or_init(Default::default)
}

/// Lists brought back by restore_newer at this start.
fn restored() -> &'static Mutex<HashSet<PathBuf>> {
    static RESTORED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    RESTORED.get_or_init(Default::default)
}

/// The last document read from each path: a damaged file put aside still has
/// its settings, columns and queues when the fallback generation is saved.
fn loaded_docs() -> &'static Mutex<HashMap<PathBuf, Map<String, Value>>> {
    static DOCS: OnceLock<Mutex<HashMap<PathBuf, Map<String, Value>>>> = OnceLock::new();
    DOCS.get_or_init(Default::default)
}

fn remember_doc(file: &Path, doc: &Map<String, Value>) {
    loaded_docs()
        .lock()
        .unwrap()
        .insert(file.to_path_buf(), doc.clone());
}

#[derive(Clone)]
enum ListData {
    Doc(Map<String, Value>),
    /// A bare array an earlier GPUI build wrote; still readable.
    Bare(Vec<Task>),
}

fn parse_list(bytes: &[u8]) -> Option<ListData> {
    let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let value: Value = serde_json::from_slice(json).ok()?;
    match value {
        Value::Object(doc) => {
            doc.get("items")?.as_array()?;
            Some(ListData::Doc(doc))
        }
        Value::Array(_) => serde_json::from_value(value).ok().map(ListData::Bare),
        _ => None,
    }
}

fn tasks_from_doc(doc: &Map<String, Value>, resume: bool) -> io::Result<Vec<Task>> {
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "downloads.json has no items",
        ));
    };
    let rows: Vec<Task> = items
        .iter()
        .filter_map(|item| item.as_object())
        .map(|item| {
            let mut row = task_of(item);
            // #3979: a row the current list saved running starts again at the
            // next start. A recovered or merged copy may predate a pause, so
            // its rows keep the flag off.
            row.resume_at_start = resume && text(item, "status") == "Downloading";
            row
        })
        .collect();
    Ok(settle(rows))
}

/// Reads the list; a damaged file is put aside and the newest generation opens.
/// The notice (if any) is left for [`take_trouble`] when called through [`load`].
pub fn load_from(file: &Path) -> io::Result<Vec<Task>> {
    load_from_noted(file).0
}

fn load_from_noted(file: &Path) -> (io::Result<Vec<Task>>, Option<Trouble>) {
    let mut trouble = None;
    let mut current = false;
    let parsed: Option<ListData> = match std::fs::read(file) {
        Ok(bytes) => match parse_list(&bytes) {
            Some(list) => {
                current = true;
                Some(list)
            }
            None => {
                let stamp = now_stamp();
                let aside = aside_path(file, &format!("{stamp}.bak"));
                let kept = if keep_aside(file, &aside) {
                    file_name(&aside)
                } else {
                    blocked().lock().unwrap().insert(file.to_path_buf());
                    file_name(file)
                };
                let copy = generation_or_aside(file, stamp);
                trouble = Some(Trouble::Damaged {
                    kept,
                    copy: copy.is_some(),
                });
                copy
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => generation_or_aside(file, now_stamp()),
        Err(_) => {
            blocked().lock().unwrap().insert(file.to_path_buf());
            let copy = newest_generation(file);
            trouble = Some(Trouble::Unreadable {
                copy: copy.is_some(),
            });
            copy
        }
    };
    let parsed = restore_newer(file, parsed);
    // A list brought back from a backup is not the current one (#3979).
    let resume = current && !restored().lock().unwrap().contains(file);
    let result = match parsed {
        Some(ListData::Doc(doc)) => {
            remember_doc(file, &doc);
            let rows = tasks_from_doc(&doc, resume);
            if restored().lock().unwrap().contains(file) {
                if let Err(e) = write_doc(file, &doc) {
                    eprintln!("the restored download list could not be saved: {e}");
                }
            }
            rows
        }
        Some(ListData::Bare(rows)) => Ok(settle(rows)),
        None => Ok(Vec::new()),
    };
    (result, trouble)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn now_stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn backup_path(p: &Path) -> PathBuf {
    p.with_extension("json.bak")
}

fn generation_path(p: &Path, n: u32) -> PathBuf {
    p.with_extension(format!("json.{n}.bak"))
}

fn aside_path(p: &Path, rest: &str) -> PathBuf {
    p.with_extension(format!("json.corrupt-{rest}"))
}

fn newest_path(p: &Path) -> PathBuf {
    p.with_extension("json.newest.bak")
}

fn older_path(p: &Path, stamp: u64) -> PathBuf {
    p.with_extension(format!("json.older-{stamp}.bak"))
}

/// Put `file`, which doesn't read, aside as `to`: renamed, or copied when
/// another program holds it open. False when neither could be.
fn keep_aside(file: &Path, to: &Path) -> bool {
    std::fs::rename(file, to)
        .or_else(|_| std::fs::copy(file, to).map(drop))
        .is_ok()
}

/// The files beside `p` named `<its name>.<mark><unix time>.bak`.
fn stamped(p: &Path, mark: &str) -> Vec<(u64, PathBuf)> {
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else {
        return Vec::new();
    };
    let prefix = format!("{}.{mark}", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stamp = name
                .strip_prefix(&prefix)?
                .strip_suffix(".bak")?
                .parse()
                .ok()?;
            Some((stamp, e.path()))
        })
        .collect()
}

fn older_lists(p: &Path) -> Vec<(u64, PathBuf)> {
    stamped(p, "older-")
}

fn aside_stamps(p: &Path) -> Vec<(u64, PathBuf)> {
    stamped(p, "corrupt-")
}

fn newest_aside(p: &Path) -> Option<(u64, Map<String, Value>, PathBuf)> {
    let mut found = aside_stamps(p);
    found.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    found.into_iter().find_map(|(stamp, f)| {
        let bytes = std::fs::read(&f).ok()?;
        match parse_list(&bytes)? {
            ListData::Doc(doc) => Some((stamp, doc, f)),
            ListData::Bare(_) => None,
        }
    })
}

fn generation_or_aside(p: &Path, stamp: u64) -> Option<ListData> {
    let mut newest = None;
    for (n, g) in [backup_path(p), generation_path(p, 1), generation_path(p, 2)]
        .iter()
        .enumerate()
    {
        let Ok(bytes) = std::fs::read(g) else {
            continue;
        };
        match parse_list(&bytes) {
            Some(list) => {
                if newest.is_none() {
                    newest = Some(list);
                }
            }
            None => {
                keep_aside(g, &aside_path(p, &format!("{stamp}.gen{n}.bak")));
            }
        }
    }
    newest
}

fn newest_generation(p: &Path) -> Option<ListData> {
    [backup_path(p), generation_path(p, 1), generation_path(p, 2)]
        .iter()
        .find_map(|g| std::fs::read(g).ok().and_then(|b| parse_list(&b)))
}

fn saved_by_of_bytes(bytes: &[u8]) -> Option<String> {
    let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let value: Value = serde_json::from_slice(json).ok()?;
    value
        .get("saved_by")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn saved_by_of_doc(doc: &Map<String, Value>) -> Option<String> {
    doc.get("saved_by")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn newer_than(a: &str, b: &str) -> bool {
    crate::settingsio::newer_version(a, b)
}

fn doc_items(doc: &Map<String, Value>) -> Vec<Value> {
    doc.get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn item_id(item: &Value) -> Option<u64> {
    item.get("id").and_then(Value::as_u64)
}

fn value_text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn same_download(a: &Value, b: &Value) -> bool {
    value_text(a, "url") == value_text(b, "url")
        && value_text(a, "dest") == value_text(b, "dest")
}

fn restore_newer(p: &Path, list: Option<ListData>) -> Option<ListData> {
    let list_doc: Option<Map<String, Value>> = match list {
        Some(ListData::Bare(rows)) => return Some(ListData::Bare(rows)),
        Some(ListData::Doc(doc)) => Some(doc),
        None => None,
    };
    let ours = env!("CARGO_PKG_VERSION");
    let newest = newest_path(p);
    let copy_bytes = std::fs::read(&newest).ok();
    let copy_by = copy_bytes.as_deref().and_then(saved_by_of_bytes);
    if copy_by.as_deref().is_some_and(|v| newer_than(v, ours)) {
        newer_copy_held().lock().unwrap().insert(p.to_path_buf());
    }
    if let Some(by) = list_doc.as_ref().and_then(saved_by_of_doc)
        && !copy_by.as_deref().is_some_and(|c| newer_than(c, &by))
    {
        return list_doc.map(ListData::Doc);
    }
    let (copy, ours_copy) = match copy_bytes {
        Some(bytes) => {
            let saved = std::fs::metadata(&newest)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(u64::MAX, |d| d.as_secs());
            let unread = aside_stamps(p).iter().any(|(stamp, _)| *stamp >= saved);
            if !(unread || list_doc.is_none()) {
                return list_doc.map(ListData::Doc);
            }
            match newest_aside(p) {
                Some((stamp, aside, _)) if stamp >= saved => (aside, true),
                _ => match parse_list(&bytes) {
                    Some(ListData::Doc(copy)) => (copy, true),
                    _ => return list_doc.map(ListData::Doc),
                },
            }
        }
        None => match newest_aside(p) {
            Some((stamp, copy, _))
                if now_stamp().saturating_sub(stamp) <= ASIDE_RECENT
                    && saved_by_of_doc(&copy).is_none()
                    && !doc_items(&copy).is_empty() =>
            {
                (copy, false)
            }
            _ => return list_doc.map(ListData::Doc),
        },
    };
    let back = merge_docs(list_doc.unwrap_or_default(), copy, ours_copy);
    restored().lock().unwrap().insert(p.to_path_buf());
    Some(ListData::Doc(back))
}

fn merge_docs(
    older: Map<String, Value>,
    copy: Map<String, Value>,
    copy_settings: bool,
) -> Map<String, Value> {
    let older_items = doc_items(&older);
    let copy_items = doc_items(&copy);
    let shared: Vec<u64> = older_items
        .iter()
        .filter(|i| {
            item_id(i).is_some_and(|id| {
                copy_items
                    .iter()
                    .any(|c| item_id(c) == Some(id) && same_download(c, i))
            })
        })
        .filter_map(item_id)
        .collect();
    let (mut back, extra) = if shared.len() > 1 {
        let top = shared.iter().copied().max().unwrap_or(0);
        let mut back = older;
        if copy_settings && let Some(settings) = copy.get("settings") {
            back.insert("settings".into(), settings.clone());
        }
        let extra: Vec<Value> = copy_items
            .iter()
            .filter(|c| item_id(c).is_some_and(|id| id > top))
            .cloned()
            .collect();
        (back, extra)
    } else if copy_settings {
        (copy, older_items)
    } else {
        (older, copy_items)
    };
    let mut back_items = doc_items(&back);
    let mut next = back
        .get("next_id")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(
            back_items
                .iter()
                .filter_map(item_id)
                .max()
                .map_or(0, |max| max.saturating_add(1)),
        )
        .max(1);
    for mut item in extra {
        if back_items.iter().any(|c| same_download(c, &item)) {
            continue;
        }
        if let Some(obj) = item.as_object_mut() {
            obj.insert("id".into(), Value::from(next));
        }
        next += 1;
        back_items.push(item);
    }
    back.insert("items".into(), Value::Array(back_items));
    back.insert("next_id".into(), Value::from(next));
    back
}

fn keep_older(p: &Path) {
    if !restored().lock().unwrap().remove(p) || !p.exists() {
        return;
    }
    let _ = std::fs::copy(p, older_path(p, now_stamp()));
    let mut kept = older_lists(p);
    kept.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    for (_, f) in kept.into_iter().skip(OLDER_KEPT) {
        let _ = std::fs::remove_file(f);
    }
}

fn keep_generations(p: &Path) {
    let Ok(bytes) = std::fs::read(p) else {
        return;
    };
    if serde_json::from_slice::<Value>(&bytes).is_err() {
        return;
    }
    let bak = backup_path(p);
    let g1 = generation_path(p, 1);
    let g2 = generation_path(p, 2);
    if g1.exists() {
        let _ = std::fs::remove_file(&g2);
        let _ = std::fs::rename(&g1, &g2);
    }
    if bak.exists() {
        let _ = std::fs::rename(&bak, &g1);
    }
    let _ = mdm_ipc::private_write(&bak, &bytes);
}

/// What a program that just started knows: nothing is running, and a row that
/// was moving is paused.
fn settle(mut rows: Vec<Task>) -> Vec<Task> {
    for row in &mut rows {
        if !row.status.is_settled() && row.status != Status::Queued {
            row.status = Status::Paused;
        }
        row.rate = 0;
        row.connections = 0;
    }
    rows
}

/// The list in the data folder; a damage/readability notice is kept for [`take_trouble`].
pub fn load() -> io::Result<Vec<Task>> {
    let file = path();
    let (result, trouble) = load_from_noted(&file);
    if trouble.is_some() {
        *start_trouble().lock().unwrap() = trouble;
    }
    result
}

/// Writes the list, creating its folder if it isn't there.
pub fn save(rows: &[Task]) -> io::Result<()> {
    save_to(&path(), rows)
}

/// Writes the list to `file`, merging every row into the document already
/// there so that fields this program doesn't know survive the round trip.
pub fn save_to(file: &Path, rows: &[Task]) -> io::Result<()> {
    let mut doc = read_doc(file);
    let empty = Vec::new();
    let before = doc.get("items").and_then(Value::as_array).unwrap_or(&empty);

    let mut items: Vec<Value> = Vec::with_capacity(rows.len());
    for row in rows {
        let origin = before
            .iter()
            .find(|item| item.get("id").and_then(Value::as_u64) == Some(row.id));
        match origin.and_then(Value::as_object) {
            Some(origin) => items.push(Value::Object(patch(origin, row))),
            None => {
                if let Some(item) = fresh(row) {
                    items.push(Value::Object(item));
                }
            }
        }
    }

    // The original hands the next row this number, so it must stay ahead of
    // every id in the list it is about to read.
    let highest = rows.iter().map(|row| row.id).max().unwrap_or(0);
    let next = doc.get("next_id").and_then(Value::as_u64).unwrap_or(1);
    doc.insert("next_id".into(), Value::from(next.max(highest + 1)));
    doc.insert("items".into(), Value::Array(items));
    write_doc(file, &doc)
}

/// The whole document as it is on disk (a fresh one when there is none).
fn read_doc(file: &Path) -> Map<String, Value> {
    if let Ok(bytes) = std::fs::read(file)
        && let Some(ListData::Doc(doc)) = parse_list(&bytes)
    {
        return doc;
    }
    loaded_docs()
        .lock()
        .unwrap()
        .get(file)
        .cloned()
        .unwrap_or_default()
}

/// Write `doc` as the current list: format 3 with `saved_by`, generations kept,
/// `newest.bak` written first unless a newer MDM's copy is held, then the list
/// itself atomically. A list that couldn't be read at start is never overwritten.
fn write_doc(file: &Path, doc: &Map<String, Value>) -> io::Result<()> {
    if blocked().lock().unwrap().contains(file) {
        return Err(io::Error::other(
            "the download list could not be read at start; not overwriting it",
        ));
    }
    let mut doc = doc.clone();
    doc.insert("version".into(), Value::from(VERSION));
    doc.insert("saved_by".into(), Value::from(env!("CARGO_PKG_VERSION")));
    let text = serde_json::to_string_pretty(&Value::Object(doc.clone()))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
        mdm_ipc::private_dir(dir)?;
    }
    keep_older(file);
    keep_generations(file);
    if !newer_copy_held().lock().unwrap().contains(file) {
        let _ = mdm_ipc::private_write(&newest_path(file), text.as_bytes());
    }
    let temp = file.with_extension("json.tmp");
    mdm_ipc::private_write(&temp, text.as_bytes())?;
    std::fs::rename(&temp, file)?;
    remember_doc(file, &doc);
    Ok(())
}

// ---- one row ------------------------------------------------------------------------------

/// The row this program shows for an item the original saved.
fn task_of(item: &Map<String, Value>) -> Task {
    let id = item.get("id").and_then(Value::as_u64).unwrap_or(0);
    let name = text(item, "file_name");
    let url = text(item, "url");
    let dest = PathBuf::from(text(item, "dest"));
    let folder = is_folder(item);
    let dir = if folder {
        dest.clone()
    } else {
        dest.parent().map(Path::to_path_buf).unwrap_or_else(|| dest.clone())
    };
    let torrent = item.get("torrent").and_then(Value::as_object);
    let mut row = Task::new(id, name, dir);
    row.source = url;
    row.host = host_of(&row.source);
    row.size = item.get("size").and_then(Value::as_u64);
    row.done = item.get("downloaded").and_then(Value::as_u64).unwrap_or(0);
    row.status = status_of(&text(item, "status"));
    row.error = item.get("error").and_then(Value::as_str).map(str::to_owned);
    row.checksum = item
        .get("checksum")
        .and_then(|hash| hash.get("hex").or_else(|| hash.get("Hex")))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_default();
    row.category = category_of(item);
    row.speed_limit = item.get("own_limit").and_then(Value::as_u64).unwrap_or(0);
    row.active_ms = item.get("active_ms").and_then(Value::as_u64).unwrap_or(0);
    row.private = flag(item, "private_window");
    row.referer = item.get("referer").and_then(Value::as_str).map(str::to_owned);
    row.waits_for_address = flag(item, "waits_for_address");
    row.manual_queue = flag(item, "manual_queue");
    row.trashed = flag(item, "trashed");
    row.trashed_at = item.get("trashed_at").and_then(Value::as_u64).unwrap_or(0);
    row.video_files = item
        .get("video_files")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    // Its own request settings (#1778, #2429): saved as the item's `own`
    // object; read leniently so a field this version doesn't know is dropped
    // rather than making the row unreadable.
    row.own = item
        .get("own")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    row.own_connections = row.own.connections;
    row.added = item
        .get("added")
        .and_then(Value::as_str)
        .and_then(stamp_seconds)
        .unwrap_or_else(|| 0);
    if let Some(torrent) = torrent {
        row.torrent_hash = Some(text(torrent, "hash")).filter(|hash| !hash.is_empty());
        // Each file's priority level (#2738), as the original saves them: an
        // array of small numbers by the file's index.
        row.torrent_priorities = torrent
            .get("priorities")
            .and_then(Value::as_array)
            .map(|levels| {
                levels
                    .iter()
                    .map(|level| level.as_u64().unwrap_or(0).min(2) as u8)
                    .collect()
            })
            .unwrap_or_default();
        row.torrent_files = torrent.get("files").and_then(Value::as_array).map(|files| {
            files
                .iter()
                .filter_map(|index| index.as_u64())
                .map(|index| index as usize)
                .collect()
        });
        row.torrent_share = torrent
            .get("share")
            .and_then(|value| serde_json::from_value(value.clone()).ok());
        row.torrent_other_seeds = torrent
            .get("other_seeds")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u64::from(u32::MAX)) as u32;
    }
    row
}

/// Whether an item's `dest` is the folder its files land in rather than one
/// file (a torrent, a gallery, the files picked out of a ZIP).
fn is_folder(item: &Map<String, Value>) -> bool {
    ["torrent", "gallery", "zip"].iter().any(|key| {
        item.get(*key).is_some_and(|value| !value.is_null())
    }) || item
        .get("video_files")
        .and_then(Value::as_array)
        .is_some_and(|files| !files.is_empty())
}

/// The item as it was, with what this program changed written into it — and
/// nothing else touched.
fn patch(origin: &Map<String, Value>, row: &Task) -> Map<String, Value> {
    let mut item = origin.clone();
    let before = task_of(origin);

    // Compared with the text on disk: an item saved "Downloading" reads as
    // paused here, so pausing it again must still write "Stopped" (#3979).
    if status_text(row.status) != text(origin, "status") {
        item.insert("status".into(), Value::from(status_text(row.status)));
    }
    if row.done != before.done {
        item.insert("downloaded".into(), Value::from(row.done));
    }
    if row.size != before.size {
        item.insert("size".into(), opt(&row.size));
    }
    if row.error != before.error {
        item.insert("error".into(), opt(&row.error));
    }
    if row.speed_limit != before.speed_limit {
        item.insert(
            "own_limit".into(),
            if row.speed_limit > 0 { Value::from(row.speed_limit) } else { Value::Null },
        );
    }
    if row.active_ms != before.active_ms {
        item.insert("active_ms".into(), Value::from(row.active_ms));
    }
    if row.name != before.name || row.dir != before.dir {
        item.insert("file_name".into(), Value::from(row.name.clone()));
        item.insert("dest".into(), Value::from(dest_text(row)));
    }
    if row.category != before.category {
        item.insert("category".into(), Value::from(category_text(row.category)));
    }
    if row.private && !before.private {
        item.insert("private_window".into(), Value::Bool(true));
    }
    if row.waits_for_address != before.waits_for_address {
        if row.waits_for_address {
            item.insert("waits_for_address".into(), Value::Bool(true));
        } else {
            item.remove("waits_for_address");
        }
    }
    if row.manual_queue != before.manual_queue {
        if row.manual_queue {
            item.insert("manual_queue".into(), Value::Bool(true));
        } else {
            item.remove("manual_queue");
        }
    }
    if row.trashed != before.trashed {
        if row.trashed {
            item.insert("trashed".into(), Value::Bool(true));
        } else {
            item.remove("trashed");
        }
    }
    if row.trashed_at != before.trashed_at {
        if row.trashed_at > 0 {
            item.insert("trashed_at".into(), Value::from(row.trashed_at));
        } else {
            item.remove("trashed_at");
        }
    }
    if row.own != before.own {
        if row.own.is_empty() {
            item.remove("own");
        } else if let Ok(value) = serde_json::to_value(&row.own) {
            item.insert("own".into(), value);
        }
    }
    // The torrent's own object: the hash once it is known (a magnet's comes
    // after its lookup), and each file's priority (#2738). A row that has no
    // object yet gets one then, so a restart can bridge the row back to the
    // session and the priorities outlive it.
    if row.torrent_hash.is_some()
        && (row.torrent_hash != before.torrent_hash
            || row.torrent_priorities != before.torrent_priorities
            || row.torrent_files != before.torrent_files
            || row.torrent_share != before.torrent_share
            || row.torrent_other_seeds != before.torrent_other_seeds)
    {
        write_torrent(&mut item, row);
    }
    if row.is_video_group()
        && let Ok(files) = serde_json::to_value(&row.video_files)
    {
        item.insert("video_files".into(), files);
    }
    item
}

/// The item's `torrent` object, brought up to what `row` says: every key the
/// original keeps (its `uploaded` count, its own `files`) is left as it was.
fn write_torrent(item: &mut Map<String, Value>, row: &Task) {
    let mut torrent = item
        .get("torrent")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(hash) = &row.torrent_hash {
        torrent.insert("hash".into(), Value::from(hash.clone()));
    }
    torrent
        .entry("folder")
        .or_insert_with(|| Value::from(dest_text(row)));
    match &row.torrent_files {
        Some(files) => {
            let files: Vec<Value> = files.iter().map(|index| Value::from(*index as u64)).collect();
            torrent.insert("files".into(), Value::Array(files));
        }
        None => {
            torrent.insert("files".into(), Value::Null);
        }
    }
    torrent.entry("uploaded").or_insert(Value::from(0));
    if row.torrent_priorities.is_empty() {
        torrent.remove("priorities");
    } else {
        let levels: Vec<Value> = row
            .torrent_priorities
            .iter()
            .map(|level| Value::from(*level))
            .collect();
        torrent.insert("priorities".into(), Value::Array(levels));
    }
    match &row.torrent_share {
        Some(share) => {
            if let Ok(value) = serde_json::to_value(share) {
                torrent.insert("share".into(), value);
            }
        }
        None => {
            torrent.remove("share");
        }
    }
    if row.torrent_other_seeds == 0 {
        torrent.remove("other_seeds");
    } else {
        torrent.insert("other_seeds".into(), Value::from(row.torrent_other_seeds));
    }
    item.insert("torrent".into(), Value::Object(torrent));
}

/// A row this program added, as the original's own item.
fn fresh(row: &Task) -> Option<Map<String, Value>> {
    // The original parses `url` as an address: a row whose address it can't
    // read would make it call the whole list damaged.
    url::Url::parse(&row.source).ok()?;
    let mut item = Map::new();
    item.insert("id".into(), Value::from(row.id));
    item.insert("url".into(), Value::from(row.source.clone()));
    item.insert("file_name".into(), Value::from(row.name.clone()));
    item.insert("dest".into(), Value::from(dest_text(row)));
    item.insert("size".into(), opt(&row.size));
    item.insert("downloaded".into(), Value::from(row.done));
    item.insert("status".into(), Value::from(status_text(row.status)));
    item.insert("category".into(), Value::from(category_text(row.category)));
    item.insert("description".into(), Value::from(String::new()));
    item.insert("last_try".into(), Value::Null);
    item.insert("error".into(), opt(&row.error));
    item.insert("resumable".into(), Value::Null);
    if row.added > 0 {
        item.insert("added".into(), Value::from(stamp(row.added)));
    }
    if row.speed_limit > 0 {
        item.insert("own_limit".into(), Value::from(row.speed_limit));
    }
    if row.private {
        item.insert("private_window".into(), Value::Bool(true));
    }
    if row.waits_for_address {
        item.insert("waits_for_address".into(), Value::Bool(true));
    }
    if row.manual_queue {
        item.insert("manual_queue".into(), Value::Bool(true));
    }
    if row.trashed {
        item.insert("trashed".into(), Value::Bool(true));
        if row.trashed_at > 0 {
            item.insert("trashed_at".into(), Value::from(row.trashed_at));
        }
    }
    if let Some(referer) = &row.referer {
        item.insert("referer".into(), Value::from(referer.clone()));
    }
    if !row.own.is_empty()
        && let Ok(value) = serde_json::to_value(&row.own)
    {
        item.insert("own".into(), value);
    }
    // A torrent this program added keeps its object as the original's rows do:
    // its hash, so a restart bridges it to the session, and its files'
    // priorities (#2738). A magnet's hash is known only after its lookup, so
    // the object is written then, by the next save.
    if row.torrent_hash.is_some() {
        write_torrent(&mut item, row);
    }
    if row.is_video_group()
        && let Ok(files) = serde_json::to_value(&row.video_files)
    {
        item.insert("video_files".into(), files);
    }
    Some(item)
}

/// Where the row's file goes: one file's path, or the folder its files land in.
fn dest_text(row: &Task) -> String {
    if row.is_folder_download() {
        return row.dir.to_string_lossy().into_owned();
    }
    row.path().to_string_lossy().into_owned()
}

// ---- the original's words for things -------------------------------------------------------

fn text(map: &Map<String, Value>, key: &str) -> String {
    map.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn flag(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn opt<T: serde::Serialize>(value: &Option<T>) -> Value {
    match value {
        Some(value) => serde_json::to_value(value).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

/// This program's word for the original's status, and back.
fn status_of(text: &str) -> Status {
    match text {
        "Queued" => Status::Queued,
        "Complete" => Status::Done,
        "Error" => Status::Failed,
        // `Downloading` too: nothing is running in a program that just started.
        _ => Status::Paused,
    }
}

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Queued => "Queued",
        Status::Connecting | Status::Running => "Downloading",
        Status::Paused => "Stopped",
        Status::Done => "Complete",
        Status::Failed => "Error",
    }
}

fn category_of(item: &Map<String, Value>) -> Category {
    match text(item, "category").as_str() {
        "Video" => Category::Video,
        "Music" => Category::Music,
        "Documents" => Category::Documents,
        "Programs" => Category::Programs,
        "Compressed" => Category::Compressed,
        // `General`, `Torrents` and the user's own categories have no row of
        // their own here; the original's word is kept as it was on save.
        _ => Category::Other,
    }
}

fn category_text(category: Category) -> &'static str {
    match category {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Programs => "Programs",
        Category::Compressed => "Compressed",
        Category::Other => "General",
    }
}

/// The original's stamp, `Nov 27 12:59:36 2026` (local time), as seconds.
const STAMP: &str = "%b %d %H:%M:%S %Y";

fn stamp_seconds(text: &str) -> Option<u64> {
    use chrono::TimeZone as _;
    let local = chrono::NaiveDateTime::parse_from_str(text.trim(), STAMP).ok()?;
    let at = chrono::Local.from_local_datetime(&local).single()?;
    u64::try_from(at.timestamp()).ok()
}

/// The original's `added`/`last_try` stamp for a time in seconds.
pub fn stamp(seconds: u64) -> String {
    use chrono::TimeZone as _;
    let at = chrono::Local.timestamp_opt(seconds as i64, 0).single();
    at.map(|at| at.format(STAMP).to_string())
        .unwrap_or_else(|| chrono::Local::now().format(STAMP).to_string())
}

/// The address's host, for the detail panel: the shared rule (lower case,
/// without a port or user name, as a site list spells it).
pub(crate) fn host_of(url: &str) -> String {
    mdm_ipc::capture::host_of(url)
}

// ---- settings, which the original keeps in the same file -----------------------------------

/// The `settings` object the original saved, for the values both programs
/// share. None: no list yet.
pub fn shared_settings() -> Option<Map<String, Value>> {
    let file = path();
    let doc = read_doc(&file);
    if doc.is_empty() && !file.is_file() {
        return None;
    }
    doc.get("settings").and_then(Value::as_object).cloned()
}

/// Writes `patch`'s keys into the document's `settings` object, leaving every
/// other key (and the whole rest of the file) as it was.
pub fn patch_shared_settings(patch: &Map<String, Value>) -> io::Result<()> {
    // A settings save with nothing shared changed must not rewrite (and
    // rotate the backups of) the whole list.
    if patch.is_empty() {
        return Ok(());
    }
    let file = path();
    if !file.is_file() {
        // No list to write into: the settings live with the list, so nothing
        // is created behind the original's back.
        return Ok(());
    }
    patch_settings_in(&file, patch)
}

fn patch_settings_in(file: &Path, patch: &Map<String, Value>) -> io::Result<()> {
    let mut doc = read_doc(file);
    let settings = doc
        .entry("settings")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(settings) = settings.as_object_mut() else {
        return Ok(());
    };
    for (key, value) in patch {
        settings.insert(key.clone(), value.clone());
    }
    write_doc(file, &doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("downloads.json")
    }

    /// What the original writes, as it writes it (a row of its own).
    const ORIGINAL: &str = r#"{
      "version": 2,
      "next_id": 9,
      "items": [
        {
          "id": 3,
          "url": "https://example.test/a.dmg",
          "file_name": "a.dmg",
          "dest": "/Users/x/Downloads/a.dmg",
          "size": 1000,
          "downloaded": 400,
          "status": "Stopped",
          "category": "General",
          "description": "",
          "last_try": "Nov 27 12:59:36 2026",
          "error": null,
          "resumable": true,
          "added": "Nov 27 12:59:36 2026",
          "own_limit": null,
          "video": null,
          "torrent": null,
          "log": [[1795921242, "added"]],
          "server": {"ip": "1.2.3.4"},
          "direct": true
        },
        {
          "id": 4,
          "url": "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
          "file_name": "a movie",
          "dest": "/Users/x/Downloads/Torrents",
          "size": 5000,
          "downloaded": 5000,
          "status": "Complete",
          "category": "Torrents",
          "description": "",
          "last_try": null,
          "error": null,
          "resumable": null,
          "added": "Nov 28 10:00:00 2026",
          "torrent": {"hash": "0123456789abcdef0123456789abcdef01234567", "folder": "/Users/x/Downloads/Torrents", "files": null, "uploaded": 77},
          "log": []
        }
      ],
      "columns": {"order": [1, 2]},
      "settings": {"max_connections": 8, "language": null, "unknown_future": {"a": 1}},
      "queues": [{"name": "main"}]
    }"#;

    #[test]
    fn the_originals_rows_are_read() {
        let file = temp("read");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();
        let rows = load_from(&file).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, 3);
        assert_eq!(rows[0].name, "a.dmg");
        assert_eq!(rows[0].dir, PathBuf::from("/Users/x/Downloads"));
        assert_eq!(rows[0].done, 400);
        assert_eq!(rows[0].status, Status::Paused);
        assert_eq!(rows[1].dir, PathBuf::from("/Users/x/Downloads/Torrents"));
        assert_eq!(rows[1].status, Status::Done);
        assert_eq!(rows[1].category, Category::Other);
        assert_eq!(
            rows[1].torrent_hash.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    /// The point of the merge: what this program doesn't know is still there.
    #[test]
    fn a_save_keeps_what_this_program_does_not_know() {
        let file = temp("keep");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        rows[0].done = 999;
        rows[0].status = Status::Running;
        save_to(&file, &rows).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let item = &doc["items"][0];
        assert_eq!(item["status"], "Downloading");
        assert_eq!(item["downloaded"], 999);
        // Untouched fields of the row, including ones only the original knows.
        assert_eq!(item["last_try"], "Nov 27 12:59:36 2026");
        assert_eq!(item["resumable"], true);
        assert_eq!(item["direct"], true);
        assert_eq!(item["server"]["ip"], "1.2.3.4");
        assert_eq!(item["log"][0][1], "added");
        // The torrent row is left exactly as it was (it wasn't changed).
        assert_eq!(doc["items"][1]["status"], "Complete");
        assert_eq!(doc["items"][1]["category"], "Torrents");
        assert_eq!(doc["items"][1]["torrent"]["uploaded"], 77);
        // The rest of the document too.
        assert_eq!(doc["columns"]["order"][1], 2);
        assert_eq!(doc["settings"]["unknown_future"]["a"], 1);
        assert_eq!(doc["queues"][0]["name"], "main");
        assert_eq!(doc["version"], 3);
        assert_eq!(doc["saved_by"], env!("CARGO_PKG_VERSION"));
        // Every save keeps a copy no older MDM writes (#3043).
        let newest = std::fs::read_to_string(newest_path(&file)).expect("newest copy");
        let newest: Value = serde_json::from_str(&newest).unwrap();
        assert_eq!(newest["version"], 3);
        assert_eq!(newest["saved_by"], env!("CARGO_PKG_VERSION"));
        assert_eq!(newest["items"].as_array().unwrap().len(), 2);
        // The original's next row is still ahead of every id.
        assert_eq!(doc["next_id"], 9);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_row_added_here_is_one_the_original_can_open() {
        let file = temp("fresh");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        let mut row = Task::new(12, "b.iso", "/Users/x/Downloads");
        row.source = "https://example.test/b.iso".into();
        row.size = Some(42);
        row.done = 42;
        row.status = Status::Done;
        rows.push(row);
        save_to(&file, &rows).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let item = &doc["items"][2];
        assert_eq!(item["id"], 12);
        assert_eq!(item["url"], "https://example.test/b.iso");
        assert_eq!(item["file_name"], "b.iso");
        assert_eq!(item["dest"], "/Users/x/Downloads/b.iso");
        assert_eq!(item["status"], "Complete");
        assert_eq!(item["category"], "Compressed");
        // Every field the original requires without a default.
        for key in ["id", "url", "file_name", "dest", "size", "downloaded", "status",
                    "category", "description", "last_try", "error", "resumable"] {
            assert!(item.get(key).is_some(), "{key} missing");
        }
        assert_eq!(doc["next_id"], 13);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_missing_file_is_an_empty_list() {
        let file = temp("none");
        assert!(load_from(&file).unwrap().is_empty());
    }

    /// #2738: each file's priority is saved in the torrent's object and read
    /// back; the object's other keys (the original's `uploaded`, its `files`)
    /// stay as they were.
    #[test]
    fn file_priorities_are_saved_and_read_back() {
        let file = temp("priorities");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        rows[1].torrent_priorities = vec![2, 0, 1];
        save_to(&file, &rows).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][1]["torrent"]["priorities"][0], 2);
        assert_eq!(doc["items"][1]["torrent"]["priorities"][2], 1);
        assert_eq!(doc["items"][1]["torrent"]["uploaded"], 77, "kept as it was");
        assert_eq!(doc["items"][1]["torrent"]["hash"], "0123456789abcdef0123456789abcdef01234567");
        let back = load_from(&file).unwrap();
        assert_eq!(back[1].torrent_priorities, vec![2, 0, 1]);
        assert_eq!(back[1].torrent_hash, rows[1].torrent_hash);

        // All Normal again: the key goes rather than an all-zero list.
        rows[1].torrent_priorities.clear();
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(doc["items"][1]["torrent"].get("priorities").is_none());

        // #2800: only some files ticked, saved as the original's `files`
        // indexes, and read back so Resume downloads the files ticked later.
        rows[1].torrent_files = Some(vec![0, 2]);
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][1]["torrent"]["files"], serde_json::json!([0, 2]));
        let back = load_from(&file).unwrap();
        assert_eq!(back[1].torrent_files, Some(vec![0, 2]));

        // All files again: null, as the original writes it.
        rows[1].torrent_files = None;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][1]["torrent"]["files"], Value::Null);
        assert_eq!(load_from(&file).unwrap()[1].torrent_files, None);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    /// A torrent this program added keeps its own object too: the original
    /// needs the hash there to see a torrent rather than a plain download.
    #[test]
    fn a_torrent_added_here_keeps_its_object() {
        let file = temp("fresh-torrent");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        let mut row = Task::new(12, "a set", "/Users/x/Downloads/Torrents");
        row.source = "magnet:?xt=urn:btih:89abcdef0123456789abcdef0123456789abcdef".into();
        row.torrent_hash = Some("89abcdef0123456789abcdef0123456789abcdef".into());
        rows.push(row);
        save_to(&file, &rows).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let item = &doc["items"][2];
        assert_eq!(item["torrent"]["hash"], "89abcdef0123456789abcdef0123456789abcdef");
        assert_eq!(item["torrent"]["folder"], "/Users/x/Downloads/Torrents");
        assert_eq!(item["torrent"]["files"], Value::Null, "every file");
        assert_eq!(item["dest"], "/Users/x/Downloads/Torrents");
        let back = load_from(&file).unwrap();
        assert_eq!(back[2].torrent_hash, Some("89abcdef0123456789abcdef0123456789abcdef".into()));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn own_request_settings_round_trip_as_the_originals_own_object() {
        let file = temp("own");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        rows[0].own = crate::ownrequest::OwnRequest {
            user_agent: Some("Mine/1".into()),
            headers: vec![("X-A".into(), "1".into())],
            proxy: Some(String::new()),
            connections: Some(4),
            mirrors: vec!["https://m.example.test/f.bin".into()],
        };
        rows[0].own_connections = Some(4);
        save_to(&file, &rows).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let own = &doc["items"][0]["own"];
        assert_eq!(own["user_agent"], "Mine/1");
        assert_eq!(own["headers"][0][0], "X-A");
        assert_eq!(own["proxy"], "");
        assert_eq!(own["connections"], 4);
        assert_eq!(own["mirrors"][0], "https://m.example.test/f.bin");
        let back = load_from(&file).unwrap();
        assert_eq!(back[0].own, rows[0].own);
        assert_eq!(back[0].own_connections, Some(4));

        // Cleared: the key leaves the item.
        rows[0].own = Default::default();
        rows[0].own_connections = None;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(doc["items"][0].get("own").is_none());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    /// #1744: a download waiting for a new address keeps the mark with the
    /// list, as the original's `waits_for_address` does.
    #[test]
    fn waiting_for_a_new_address_is_saved_and_read_back() {
        let file = temp("waiting");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        rows[0].waits_for_address = true;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][0]["waits_for_address"], true);
        let back = load_from(&file).unwrap();
        assert!(back[0].waits_for_address);
        assert!(!back[1].waits_for_address);

        rows[0].waits_for_address = false;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(doc["items"][0].get("waits_for_address").is_none());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn settings_are_patched_and_the_rest_is_kept() {
        let file = temp("settings");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();
        let mut patch = Map::new();
        patch.insert("max_connections".into(), Value::from(16));
        patch_settings_in(&file, &patch).unwrap();

        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["settings"]["max_connections"], 16);
        assert_eq!(doc["settings"]["unknown_future"]["a"], 1);
        assert_eq!(doc["items"].as_array().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn recycle_bin_mark_and_time_round_trip() {
        let file = temp("trashed");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        rows[0].trashed = true;
        rows[0].trashed_at = 1_795_000_000;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][0]["trashed"], true);
        assert_eq!(doc["items"][0]["trashed_at"], 1_795_000_000u64);
        let back = load_from(&file).unwrap();
        assert!(back[0].trashed);
        assert_eq!(back[0].trashed_at, 1_795_000_000);

        rows[0].trashed = false;
        rows[0].trashed_at = 0;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(doc["items"][0].get("trashed").is_none());
        assert!(doc["items"][0].get("trashed_at").is_none());
        let back = load_from(&file).unwrap();
        assert!(!back[0].trashed);
        assert_eq!(back[0].trashed_at, 0);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn manual_queue_mark_round_trips_and_clears() {
        let file = temp("manual-queue");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();

        let mut rows = load_from(&file).unwrap();
        rows[0].manual_queue = true;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][0]["manual_queue"], true);
        let back = load_from(&file).unwrap();
        assert!(back[0].manual_queue);

        rows[0].manual_queue = false;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(doc["items"][0].get("manual_queue").is_none());
        let back = load_from(&file).unwrap();
        assert!(!back[0].manual_queue);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn grouped_video_task_round_trips_as_one_folder_row() {
        use crate::task::VideoFile;
        let file = temp("video-group");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let dir = file.parent().unwrap().join("videos");
        let mut row = Task::new(1, "videos", dir.clone());
        row.source = "https://example.com/video".into();
        row.status = Status::Done;
        row.done = 300;
        row.size = Some(300);
        row.video_files = vec![
            VideoFile {
                hub_id: Some(7),
                name: "a.mp4".into(),
                status: Status::Done,
                done: 100,
                size: Some(100),
                rate: 0,
                error: None,
                stage: None,
            },
            VideoFile {
                hub_id: Some(8),
                name: "b.mp4".into(),
                status: Status::Done,
                done: 200,
                size: Some(200),
                rate: 0,
                error: None,
                stage: None,
            },
        ];
        save_to(&file, std::slice::from_ref(&row)).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][0]["dest"], dir.to_string_lossy().as_ref());
        assert_eq!(doc["items"][0]["video_files"].as_array().unwrap().len(), 2);
        assert!(doc["items"][0]["video_files"][0].get("hub_id").is_none());

        let back = load_from(&file).unwrap();
        assert!(back[0].is_video_group());
        assert!(back[0].is_folder_download());
        assert_eq!(back[0].dir, dir);
        assert_eq!(back[0].reveal_target(), dir);
        assert_eq!(back[0].video_files[1].name, "b.mp4");
        assert_eq!(back[0].video_files[1].hub_id, None);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn stamps_round_trip() {
        let text = "Nov 27 12:59:36 2026";
        let seconds = stamp_seconds(text).expect("read");
        assert_eq!(stamp(seconds), text);
    }
    /// #3443: a damaged list is put aside as `.corrupt-<stamp>.bak`, the newest
    /// readable generation opens, and the start notice names the kept file.
    #[test]
    fn a_damaged_list_is_kept_aside_and_the_backup_opens() {
        let file = temp("damaged");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ not json").unwrap();
        std::fs::write(backup_path(&file), ORIGINAL).unwrap();

        let (rows, trouble) = load_from_noted(&file);
        let rows = rows.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "a.dmg");
        let trouble = trouble.expect("a notice");
        match &trouble {
            Trouble::Damaged { kept, copy } => {
                assert!(kept.starts_with("downloads.json.corrupt-"), "{kept}");
                assert!(*copy);
            }
            other => panic!("unexpected trouble: {other:?}"),
        }
        assert!(trouble.said().contains("downloads.json.corrupt-"));
        assert!(!file.exists(), "the damaged file was moved aside");
        let kept = aside_path(&file, "");
        let corrupt: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(kept.file_name().unwrap().to_string_lossy().as_ref()))
            .collect();
        assert_eq!(corrupt.len(), 1);
        assert_eq!(std::fs::read_to_string(corrupt[0].path()).unwrap(), "{ not json");

        // Saving after the fallback keeps the document's other fields (settings,
        // columns, queues) that only the backup generation had.
        let mut rows = rows;
        rows[0].done = 111;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["items"][0]["downloaded"], 111);
        assert_eq!(doc["settings"]["unknown_future"]["a"], 1);
        assert_eq!(doc["columns"]["order"][1], 2);
        assert_eq!(doc["queues"][0]["name"], "main");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_damaged_list_with_no_copy_starts_empty_and_says_so() {
        let file = temp("damaged-empty");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{\"items\": not an array}").unwrap();
        let (rows, trouble) = load_from_noted(&file);
        assert!(rows.unwrap().is_empty());
        match trouble.expect("a notice") {
            Trouble::Damaged { kept, copy } => {
                assert!(kept.starts_with("downloads.json.corrupt-"), "{kept}");
                assert!(!copy);
            }
            other => panic!("unexpected trouble: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    /// #3043: an older MDM that overwrote the list leaves `newest.bak`; the
    /// next start brings its downloads back and writes the current format.
    #[test]
    fn newest_copy_comes_back_when_the_list_is_gone() {
        let file = temp("restore");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();
        let rows = load_from(&file).unwrap();
        save_to(&file, &rows).unwrap();
        assert!(newest_path(&file).is_file());

        std::fs::remove_file(&file).unwrap();
        for g in [backup_path(&file), generation_path(&file, 1), generation_path(&file, 2)] {
            let _ = std::fs::remove_file(g);
        }
        let rows = load_from(&file).unwrap();
        assert_eq!(rows.len(), 2, "downloads restored from newest.bak");
        assert_eq!(rows[0].name, "a.dmg");
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(doc["version"], 3);
        assert_eq!(doc["saved_by"], env!("CARGO_PKG_VERSION"));
        // The restored list was saved at once and had its newest copy written.
        assert!(newest_path(&file).is_file());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_newer_mdms_newest_copy_is_never_overwritten() {
        let file = temp("newer-copy");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ORIGINAL).unwrap();
        let newer = serde_json::json!({
            "version": 3,
            "saved_by": "9.9.9",
            "next_id": 1,
            "items": []
        });
        std::fs::write(newest_path(&file), newer.to_string()).unwrap();

        let rows = load_from(&file).unwrap();
        assert_eq!(rows.len(), 2);
        save_to(&file, &rows).unwrap();
        let kept: Value =
            serde_json::from_str(&std::fs::read_to_string(newest_path(&file)).unwrap()).unwrap();
        assert_eq!(kept["saved_by"], "9.9.9", "a newer MDM's copy stays untouched");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn an_unreadable_list_is_not_overwritten() {
        let file = temp("unreadable");
        std::fs::create_dir_all(&file).unwrap();
        let (rows, trouble) = load_from_noted(&file);
        assert!(rows.unwrap().is_empty());
        assert_eq!(trouble, Some(Trouble::Unreadable { copy: false }));
        let row = Task::new(1, "x.bin", file.parent().unwrap());
        assert!(save_to(&file, &[row]).is_err());
        assert!(file.is_dir(), "the unreadable path is left alone");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }


    /// #3979: only rows the current list saved running are marked to continue
    /// at the next start; a paused row isn't, and the mark never reaches disk.
    #[test]
    fn a_row_saved_running_continues_at_the_next_start() {
        let file = temp("resume");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut doc: Value = serde_json::from_str(ORIGINAL).unwrap();
        doc["items"][0]["status"] = Value::from("Downloading");
        std::fs::write(&file, doc.to_string()).unwrap();

        let rows = load_from(&file).unwrap();
        assert_eq!(rows[0].status, Status::Paused);
        assert!(rows[0].resume_at_start);
        assert!(!rows[1].resume_at_start, "a completed row is not started");

        // Saving the list doesn't write the one-time mark: the next start
        // reads the row's still-paused status.
        let mut rows = rows;
        rows[0].status = Status::Paused;
        save_to(&file, &rows).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(doc["items"][0].get("resume_at_start").is_none());
        assert_eq!(doc["items"][0]["status"], "Stopped");
        assert!(!load_from(&file).unwrap()[0].resume_at_start);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    /// #3979: a list brought back from a backup may predate a pause, so its
    /// rows are not started by themselves.
    #[test]
    fn a_recovered_list_does_not_start_its_rows() {
        let file = temp("resume-recovered");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut doc: Value = serde_json::from_str(ORIGINAL).unwrap();
        doc["items"][0]["status"] = Value::from("Downloading");
        std::fs::write(backup_path(&file), doc.to_string()).unwrap();
        std::fs::write(&file, "{ not json").unwrap();

        let (rows, trouble) = load_from_noted(&file);
        let rows = rows.unwrap();
        assert!(trouble.is_some());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].status, Status::Paused);
        assert!(!rows[0].resume_at_start);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
