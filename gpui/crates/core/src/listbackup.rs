//! The download list as one file (#2723, #3051): Tasks → Export → Download
//! list backup... writes every download (its address, folder, file name,
//! category, state and sizes), the user's categories and the settings to a
//! file; Tasks → Import → Download list backup... reads one back, here or on
//! another computer.
//!
//! ```json
//! { "mdm_list_backup": 1, "mdm_version": "0.6.0", "saved": "...",
//!   "list_version": 2, "items": [...], "queues": [...], "categories": [...],
//!   "settings": { ... } }
//! ```
//!
//! Never in it: a password, a sign-in or a token. The settings go as Options'
//! own export writes them (`settingsio.rs`), and each download goes without a
//! sign-in in its addresses or a header that carries one ([`scrub_item`]).
//!
//! An import only adds: the downloads not in the list yet (the same address
//! saved to the same file is the same download), each with an id of its own;
//! the categories this list doesn't have, by name. A backup may come from
//! someone else, so nothing in it starts by itself or saves where a file
//! could run by itself ([`settle`]): an unfinished download comes in stopped,
//! and a download whose place isn't a plain file in a plain folder (a system
//! folder, a startup folder, a device's name), or whose folder isn't on this
//! computer, saves to its category's folder here instead. Nothing in the
//! list changes, a running download least of all, and nothing is removed.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};

use crate::custom_categories::CustomCategory;
use crate::i18n::{fmt, integer, isolate, ltr, t, tn};
use crate::settings::Settings;
use crate::task::{Category, Status, Task};

/// The format written now: `"mdm_list_backup": 1`. A file with a higher
/// number is read as far as it goes.
pub const FORMAT: u64 = 1;
/// The key that says a file is MDM's list backup, its format's number.
const TAG: &str = "mdm_list_backup";
/// The file's name proposed by Export.
pub const FILE_NAME: &str = "mdm-download-list.json";
/// The largest backup read: a list of 100 000 downloads with their logs is
/// some 100 MB.
pub const MAX_BYTES: u64 = 512 << 20;

/// A key that carries a sign-in in a download's own request headers.
fn secret_header(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "cookie"
        || n == "authorization"
        || n == "proxy-authorization"
        || n.contains("token")
        || n.contains("secret")
        || n.contains("pass")
}

/// An address with a sign-in in it, without it: `socks5://me:pw@host` and
/// `me:pw@host:1080` become `socks5://host` and `host:1080`.
fn without_login(text: &str, address: bool) -> Option<String> {
    let t = text.trim();
    if !t.contains('@') {
        return None;
    }
    if let Some((scheme, rest)) = t.split_once("://") {
        if let Ok(mut url) = url::Url::parse(t) {
            if url.username().is_empty() && url.password().is_none() {
                return None;
            }
            url.set_username("").ok()?;
            url.set_password(None).ok()?;
            return Some(url.to_string());
        }
        return without_userinfo(rest, true).map(|rest| format!("{scheme}://{rest}"));
    }
    without_userinfo(t, address)
}

fn without_userinfo(rest: &str, any: bool) -> Option<String> {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (user, host) = authority.rsplit_once('@')?;
    let host_like = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_:[]".contains(c));
    let user_like = !user.is_empty() && !user.contains(['\\', ' ', '\t']);
    (host_like && user_like && (any || user.contains(':'))).then(|| format!("{host}{tail}"))
}

/// Every string in `v` with a sign-in in it, without it.
pub(crate) fn scrub_logins(v: &mut Value, address: bool) {
    match v {
        Value::String(s) => {
            if let Some(clean) = without_login(s, address) {
                *s = clean;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| scrub_logins(v, address)),
        Value::Object(o) => o.values_mut().for_each(|v| scrub_logins(v, address)),
        _ => {}
    }
}

/// The download as a backup keeps it: no sign-in in any of its addresses,
/// and none of its own request headers that carry one.
fn scrub_item(v: &mut Value) {
    if let Some(own) = v.get_mut("own").and_then(Value::as_object_mut) {
        if let Some(Value::Array(headers)) = own.get_mut("headers") {
            headers.retain(|h| {
                !h.get(0)
                    .and_then(Value::as_str)
                    .is_some_and(secret_header)
            });
        }
        if let Some(proxy) = own.get_mut("proxy") {
            scrub_logins(proxy, true);
        }
    }
    scrub_logins(v, false);
}

/// The backup's text: `items` (those a private window added only when the
/// list keeps them, as the list file does), `categories`, and `settings`
/// without a secret.
pub fn export(tasks: &[Task], settings: &Settings) -> String {
    let keep_private = settings.keep_private_downloads;
    let rows: Vec<Task> = tasks
        .iter()
        .filter(|task| keep_private || !task.private)
        .cloned()
        .collect();
    let rows: Vec<Value> = crate::store::backup_items(&rows)
        .into_iter()
        .filter_map(|mut v| {
            // Running here; there it waits for its Start (its data stays on
            // this computer).
            if let Some(status) = v.get_mut("status")
                && status.as_str() == Some("Downloading")
            {
                *status = Value::from("Stopped");
            }
            scrub_item(&mut v);
            Some(v)
        })
        .collect();
    let categories: Vec<Value> = settings
        .custom_categories
        .iter()
        .filter_map(|c| serde_json::to_value(c).ok())
        .collect();
    let settings: Value =
        Value::Object(crate::settingsio::exported_object(settings));
    let mut top = Map::new();
    top.insert(TAG.into(), Value::from(FORMAT));
    top.insert("mdm_version".into(), Value::from(env!("CARGO_PKG_VERSION")));
    top.insert(
        "saved".into(),
        Value::from(crate::store::stamp(crate::task::now_seconds())),
    );
    top.insert("list_version".into(), Value::from(crate::store::LIST_VERSION));
    top.insert("items".into(), Value::Array(rows));
    top.insert("queues".into(), Value::Array(Vec::new()));
    top.insert("categories".into(), Value::Array(categories));
    top.insert("settings".into(), settings);
    let mut text = serde_json::to_string_pretty(&Value::Object(top)).unwrap_or_default();
    text.push('\n');
    text
}

/// A backup that was read ([`read`]).
#[derive(Debug)]
pub struct Incoming {
    /// Its format's number.
    pub format: u64,
    /// The MDM that wrote it, as it says.
    pub version: Option<String>,
    pub items: Vec<Task>,
    pub categories: Vec<CustomCategory>,
    /// Its settings as Options' export writes them (a text for Options'
    /// import review); None when it has none.
    pub settings: Option<String>,
    /// Rows this MDM couldn't read (a newer MDM's): left out.
    pub unread: usize,
}

impl Incoming {
    /// Whether a newer MDM wrote it: a newer format, or a newer version.
    pub fn newer(&self) -> bool {
        self.format > FORMAT
            || self
                .version
                .as_deref()
                .is_some_and(|v| crate::settingsio::newer_version(v, env!("CARGO_PKG_VERSION")))
    }
}

/// Why a file isn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Nothing in it.
    Empty,
    /// Something else than MDM's list backup.
    NotBackup,
    /// Larger than a backup could be ([`MAX_BYTES`]).
    TooLarge,
    /// A newer MDM's, and none of its downloads reads here: that MDM's
    /// version, as it says.
    Newer(String),
}

impl Refused {
    /// What to tell the person.
    pub fn text(&self) -> String {
        match self {
            Refused::Empty => t("There is nothing to import: the file is empty.").into(),
            Refused::NotBackup => t(
                "This file isn't a Mister Download Manager download list. Save one with Tasks → Export → Download list backup... in the other MDM.",
            )
            .into(),
            Refused::TooLarge => {
                t("This file is too large to be a download list.").into()
            }
            Refused::Newer(version) => fmt(
                t(
                    "This download list was saved by a newer Mister Download Manager ({version}), and this version can't read its downloads. Update MDM, then import it again.",
                ),
                &[("version", &ltr(version))],
            ),
        }
    }
}

/// `text` read as a list backup.
pub fn read(text: &str) -> Result<Incoming, Refused> {
    if text.len() as u64 > MAX_BYTES {
        return Err(Refused::TooLarge);
    }
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(Refused::Empty);
    }
    let value: Value = serde_json::from_str(text).map_err(|_| Refused::NotBackup)?;
    let top = value.as_object().ok_or(Refused::NotBackup)?;
    let format = top
        .get(TAG)
        .and_then(Value::as_u64)
        .filter(|f| *f >= 1)
        .ok_or(Refused::NotBackup)?;
    let version = top
        .get("mdm_version")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let list = |key: &str| -> &[Value] {
        top.get(key)
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
    };
    let rows = list("items");
    let mut unread = 0;
    let items: Vec<Task> = rows
        .iter()
        .filter_map(|v| {
            // A row that brings a sign-in by hand gets none in (the same
            // scrub as Export's).
            let mut v = v.clone();
            scrub_item(&mut v);
            let read = crate::store::task_from_item(&v);
            unread += usize::from(read.is_none());
            read
        })
        .collect();
    let incoming = Incoming {
        format,
        items,
        categories: list("categories")
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect(),
        settings: top
            .get("settings")
            .filter(|s| s.is_object())
            .map(Value::to_string),
        unread,
        version,
    };
    if incoming.items.is_empty() && incoming.unread > 0 && incoming.newer() {
        return Err(Refused::Newer(
            incoming
                .version
                .clone()
                .unwrap_or_else(|| format.to_string()),
        ));
    }
    Ok(incoming)
}

/// The backup file at `path`, as text: no more than a backup could be and
/// one byte, so a larger file is said to be too large ([`read`]).
pub fn read_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Where a row's file goes: one file's path, or the folder its files land in.
fn dest_of(task: &Task) -> PathBuf {
    if task.torrent_hash.is_some() {
        task.dir.clone()
    } else {
        task.path()
    }
}

/// The same download: the same address saved to the same file (a path's
/// letters compared as the system compares them: Windows' and macOS' file
/// names ignore case).
fn key(task: &Task) -> (String, String) {
    let dest = dest_of(task).to_string_lossy().replace('\\', "/");
    let dest = if cfg!(any(windows, target_os = "macos")) {
        dest.to_lowercase()
    } else {
        dest
    };
    (task.source.clone(), dest)
}

/// What an import does to the list now.
#[derive(Default)]
pub struct Plan {
    /// The downloads added, each with its new id.
    pub add: Vec<Task>,
    /// The backup's downloads already in the list (or twice in the backup):
    /// left as they are.
    pub same: usize,
    /// The user's categories after the import: those here, then the backup's
    /// other ones (by name).
    pub categories: Vec<CustomCategory>,
    /// How many categories are new.
    pub new_categories: usize,
    /// How many of the added downloads save to their category's folder here
    /// instead of the place the file gives ([`settle`]): a place not safe,
    /// or a folder not on this computer.
    pub moved: usize,
    /// The next id after them.
    pub next_id: u64,
}

/// What importing `incoming` into the list now (`tasks`, `categories`, the
/// next free id `next_id`) adds. Nothing there changes but by addition.
/// `home` is the folder a new download of a category goes to here: an added
/// download whose place isn't safe saves there.
pub fn plan(
    incoming: &Incoming,
    tasks: &[Task],
    categories: &[CustomCategory],
    next_id: u64,
    home: &dyn Fn(Category) -> PathBuf,
) -> Plan {
    let shut = Shut::now();
    // The categories: the backup's by name to this list's, each one this list
    // lacks added.
    let mut cats = categories.to_vec();
    let mut new_categories = 0;
    for c in &incoming.categories {
        let name = c.name.trim().to_lowercase();
        if name.is_empty() || cats.iter().any(|h| h.name.trim().to_lowercase() == name) {
            continue;
        }
        let mut c = c.clone();
        if let Some(folder) = &c.folder
            && !shut.allows_folder(folder)
        {
            c.folder = None;
        }
        cats.push(c);
        new_categories += 1;
    }
    // The downloads: those not here yet, each with a new id.
    let mut seen: HashSet<(String, String)> = tasks.iter().map(key).collect();
    let mut taken: HashSet<String> = tasks.iter().map(|i| key(i).1).collect();
    let mut next = next_id.max(tasks.iter().map(|i| i.id + 1).max().unwrap_or(1));
    let mut add = Vec::new();
    let (mut same, mut moved) = (0, 0);
    for i in &incoming.items {
        let mut i = i.clone();
        let was = key(&i);
        let away = settle(&mut i, &shut, home);
        let now = key(&i);
        if seen.contains(&was) || seen.contains(&now) {
            same += 1;
            continue;
        }
        if away {
            let first = dest_of(&i);
            let mut n = 0;
            while taken.contains(&key(&i).1) && !seen.contains(&key(&i)) {
                n += 1;
                i.name = numbered(&i.name, n);
            }
            if seen.contains(&key(&i)) {
                same += 1;
                continue;
            }
            let _ = first;
        }
        taken.insert(key(&i).1);
        seen.insert(was);
        seen.insert(now);
        seen.insert(key(&i));
        moved += usize::from(away);
        i.id = next;
        next += 1;
        i.torrent_id = None;
        i.video_id = None;
        i.gallery_id = None;
        i.aria2_gid = None;
        i.retry = None;
        i.waits_for_address = false;
        add.push(i);
    }
    Plan {
        add,
        same,
        categories: cats,
        new_categories,
        moved,
        next_id: next,
    }
}

/// `name` numbered: `stem (n).ext`.
fn numbered(name: &str, n: u32) -> String {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_owned());
    match path.extension() {
        Some(ext) => format!("{stem} ({n}).{}", ext.to_string_lossy()),
        None => format!("{stem} ({n})"),
    }
}

/// Imported row `i`, made so that it does nothing by itself and reaches no
/// file but its own (a backup may come from someone else): unfinished, it is
/// stopped; what would run as it starts or finishes is left out; and a place
/// that isn't safe ([`Shut::allows`]), or whose folder isn't on this computer,
/// becomes its category's folder here (`home`), its name made plain. True
/// when it was moved there.
fn settle(i: &mut Task, shut: &Shut, home: &dyn Fn(Category) -> PathBuf) -> bool {
    if i.status != Status::Done {
        i.status = Status::Paused;
    }
    i.waits_for_address = false;
    i.error = if i.status == Status::Done { i.error.clone() } else { None };
    let dest = dest_of(i);
    let gone = dest.parent().is_none_or(|d| !d.is_dir());
    let away = gone || !shut.allows(&dest);
    if away {
        let name = fallback_name(i);
        let dir = home(i.category);
        if i.torrent_hash.is_some() {
            i.dir = dir.join(&name);
        } else {
            i.dir = dir;
        }
        i.name = name;
    }
    away
}

/// The plain name an imported download takes in its category's folder: its
/// file's, made plain (no folder, drive or device in it), else its name in
/// the list's.
fn fallback_name(i: &Task) -> String {
    let dest = dest_of(i);
    let from = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| i.name.clone());
    let name = mdm_engine::naming::sanitize(&from);
    if plain_file_name(&name) {
        name
    } else {
        "download".into()
    }
}

/// Whether `name` is a file name an imported download may have: one plain
/// name (no folder, drive or stream in it, no trailing dot or space), not a
/// device's (CON, NUL, COM1...): as MDM itself names a file.
pub fn plain_file_name(name: &str) -> bool {
    mdm_engine::folder::plain_name(name)
        && name != ".."
        && mdm_engine::naming::sanitize(name) == name
        && !mdm_engine::naming::is_windows_reserved(name)
}

/// The folders an imported download never saves into: the system's own, and
/// those whose files run by themselves (startup folders, autostart,
/// LaunchAgents); and the hidden files and folders of the user's home.
struct Shut {
    folders: Vec<PathBuf>,
    home: Option<PathBuf>,
}

impl Shut {
    fn now() -> Shut {
        let mut folders = Vec::new();
        for d in [
            "/bin",
            "/boot",
            "/dev",
            "/etc",
            "/private/etc",
            "/var/spool/cron",
            "/lib",
            "/lib32",
            "/lib64",
            "/libx32",
            "/proc",
            "/sbin",
            "/sys",
            "/usr",
            "/System",
            "/Library",
            "/Applications",
        ] {
            folders.push(PathBuf::from(d));
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(home) = &home {
            folders.push(home.join("Library").join("LaunchAgents"));
            folders.push(home.join(".config").join("autostart"));
        }
        Shut { folders, home }
    }

    /// Whether an imported download may save at `place`: a whole path, every
    /// folder in it plain, no `..`, its file a plain name
    /// ([`plain_file_name`]), and in none of [`Shut`]'s folders.
    fn allows(&self, place: &Path) -> bool {
        self.allows_path(place, true)
    }

    /// Whether an imported category's folder may be kept: the same checks,
    /// the last name being a folder.
    fn allows_folder(&self, place: &Path) -> bool {
        self.allows_path(place, false)
    }

    fn allows_path(&self, place: &Path, file: bool) -> bool {
        if !place.is_absolute() {
            return false;
        }
        let mut last = None;
        for c in place.components() {
            match c {
                Component::Prefix(_) => return false,
                Component::RootDir => {}
                Component::CurDir | Component::ParentDir => return false,
                Component::Normal(n) => {
                    let Some(n) = n.to_str() else { return false };
                    if n.is_empty() || n.chars().any(char::is_control) {
                        return false;
                    }
                    last = Some(n);
                }
            }
        }
        let Some(last) = last else {
            return false;
        };
        if file && !plain_file_name(last) {
            return false;
        }
        if !file && last == ".." {
            return false;
        }
        let hidden = self
            .home
            .as_deref()
            .and_then(|h| strip(place, h))
            .is_some_and(|rest| rest.first().is_some_and(|n| n.starts_with('.')));
        !hidden && !self.folders.iter().any(|d| strip(place, d).is_some())
    }
}

/// `place`'s names below `dir`, when it is in it (letter case aside where
/// the system ignores it); None when it isn't.
fn strip(place: &Path, dir: &Path) -> Option<Vec<String>> {
    let fold = |c: Component| {
        let s = c.as_os_str().to_string_lossy();
        if cfg!(any(windows, target_os = "macos")) {
            s.to_lowercase()
        } else {
            s.into_owned()
        }
    };
    let d: Vec<String> = dir.components().map(fold).collect();
    let p: Vec<String> = place.components().map(fold).collect();
    (d.len() >= 2 && p.len() >= d.len() && p[..d.len()] == d[..]).then(|| p[d.len()..].to_vec())
}

/// The Import download list window's lines: what the file is, then what
/// Import does with `plan`.
pub fn lines(file: &Path, incoming: &Incoming, plan: &Plan) -> Vec<String> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let total = incoming.items.len() as u64;
    let holds = tn(
        total,
        "{file} was saved by Mister Download Manager {version} and holds {n} download.",
        "{file} was saved by Mister Download Manager {version} and holds {n} downloads.",
    );
    let mut out = vec![fmt(
        &holds,
        &[
            ("file", &isolate(&name)),
            (
                "version",
                &ltr(incoming.version.as_deref().unwrap_or("?")),
            ),
        ],
    )];
    if plan.add.is_empty() {
        out.push(t("Every download in this file is in your list already.").into());
    } else {
        out.push(tn(
            plan.add.len() as u64,
            "Import adds {n} download to the list.",
            "Import adds {n} downloads to the list.",
        ));
    }
    if plan.moved > 0 {
        out.push(tn(
            plan.moved as u64,
            "{n} download will save to its category's folder on this computer instead: its folder in the file isn't here or isn't one downloads may go to.",
            "{n} downloads will save to their category's folder on this computer instead: their folders in the file aren't here or aren't ones downloads may go to.",
        ));
    }
    if !plan.add.is_empty() {
        out.push(
            t("Nothing imported starts by itself: unfinished downloads come in stopped and new queues with their schedule off (turn it on in the queue's settings).")
                .into(),
        );
    }
    if plan.same > 0 && !plan.add.is_empty() {
        out.push(tn(
            plan.same as u64,
            "{n} download is in the list already and stays as it is.",
            "{n} downloads are in the list already and stay as they are.",
        ));
    }
    if plan.new_categories > 0 {
        out.push(fmt(t("New queues: {queues}. New categories: {categories}."), &[
            ("queues", &integer(0)),
            ("categories", &integer(plan.new_categories as u64)),
        ]));
    }
    if incoming.unread > 0 {
        out.push(tn(
            incoming.unread as u64,
            "{n} download was saved by a newer MDM in a way this version can't read: it is left out.",
            "{n} downloads were saved by a newer MDM in a way this version can't read: they are left out.",
        ));
    }
    out.push(
        t("Nothing in your list is changed or removed. Passwords and sign-ins are never in the file.")
            .into(),
    );
    out
}

/// What the notice says once a backup was saved.
pub fn saved_text(path: &Path, n: usize) -> String {
    let saved = tn(
        n as u64,
        "{n} download saved to {file}, with the queues, categories and settings (no passwords or sign-ins).",
        "{n} downloads saved to {file}, with the queues, categories and settings (no passwords or sign-ins).",
    );
    fmt(
        &saved,
        &[(
            "file",
            &isolate(
                &path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        )],
    )
}

/// What the notice says once an import added `added` downloads (`same` were
/// there already).
pub fn imported_text(added: usize, same: usize) -> String {
    let mut text = tn(
        added as u64,
        "{n} download added to the list.",
        "{n} downloads added to the list.",
    );
    if same > 0 {
        text.push(' ');
        text.push_str(&tn(
            same as u64,
            "{n} was in the list already.",
            "{n} were in the list already.",
        ));
    }
    text
}

/// The file's saved settings object, for the "Also import the settings"
/// checkbox.
pub fn has_settings(incoming: &Incoming) -> bool {
    incoming.settings.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "S3CRET";

    fn dl(rest: &str) -> PathBuf {
        Path::new("/tmp/mdm-listbackup-test").join(rest)
    }

    fn home(_c: Category) -> PathBuf {
        dl("Downloads")
    }

    fn row(id: u64, url: &str, dest: &str, status: Status) -> Task {
        let path = dl(dest);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| dl(""));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut task = Task::new(id, name, dir);
        task.source = url.to_owned();
        task.status = status;
        task.size = Some(1000 + id);
        task.done = if status == Status::Done { 1000 + id } else { id * 10 };
        task
    }

    #[test]
    fn a_backup_round_trips_and_never_holds_a_sign_in() {
        let mut tasks = vec![
            row(1, "https://files.example.test/queued.zip", "queued.zip", Status::Queued),
            row(2, "https://files.example.test/done.pdf", "Documents/done.pdf", Status::Done),
        ];
        tasks[0].own.headers = vec![
            ("Cookie".into(), "sid=1".into()),
            ("X-Test".into(), "kept".into()),
        ];
        tasks[0].own.proxy = Some(format!("http://bob:{FAKE}@127.0.0.1:3128"));
        tasks[1].source = format!("https://ann:{FAKE}@files.example.test/done.pdf");
        let settings = Settings::default();
        let text = export(&tasks, &settings);
        assert!(!text.contains(FAKE), "{text}");
        assert!(text.contains("\"mdm_list_backup\": 1"));
        let incoming = read(&text).unwrap();
        assert_eq!(incoming.items.len(), 2);
        assert_eq!(incoming.items[1].status, Status::Done);
        assert_eq!(incoming.items[1].name, "done.pdf");
        assert!(incoming.items[0].own.headers.iter().all(|(k, _)| k != "Cookie"));
        assert!(incoming.items[0].own.proxy.as_deref().is_some_and(|p| !p.contains(FAKE)));

        // Importing into an empty list adds both, stopped where unfinished.
        let first = plan(&incoming, &[], &[], 1, &home);
        assert_eq!(first.add.len(), 2);
        assert_eq!(first.add[0].status, Status::Paused);
        assert_eq!(first.add[1].status, Status::Done);
        // Importing again adds nothing.
        let again = plan(&incoming, &first.add, &first.categories, first.next_id, &home);
        assert!(again.add.is_empty());
        assert_eq!(again.same, 2);
    }

    #[test]
    fn refused_files_say_why() {
        assert_eq!(read("   ").unwrap_err(), Refused::Empty);
        assert_eq!(read("{}").unwrap_err(), Refused::NotBackup);
        assert_eq!(read("{\"mdm_list_backup\": 9, \"mdm_version\": \"9.9.9\", \"items\": [{\"x\": 1}]}").unwrap_err(), Refused::Newer("9.9.9".into()));
    }

    #[test]
    fn unsafe_places_save_to_the_category_folder_instead() {
        std::fs::create_dir_all(dl("safe")).unwrap();
        let text = format!(
            "{{\"mdm_list_backup\": 1, \"mdm_version\": \"0.6.0\", \"items\": [{{\"id\": 5, \"url\": \"https://x.test/a.zip\", \"file_name\": \"a.zip\", \"dest\": \"/usr/a.zip\", \"status\": \"Downloading\", \"category\": \"General\"}}, {{\"id\": 6, \"url\": \"https://x.test/b.zip\", \"file_name\": \"b.zip\", \"dest\": \"{}\", \"status\": \"Complete\", \"category\": \"General\"}}]}}",
            dl("safe/b.zip").display()
        );
        let incoming = read(&text).unwrap();
        assert_eq!(incoming.items.len(), 2);
        let first = plan(&incoming, &[], &[], 1, &home);
        assert_eq!(first.moved, 1, "the system folder one moves");
        let moved = first.add.iter().find(|t| t.name == "a.zip").unwrap();
        assert_eq!(moved.dir, home(Category::Other));
        assert_eq!(moved.status, Status::Paused);
    }
}
