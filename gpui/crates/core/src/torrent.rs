//! BitTorrent and magnet downloads, driven by upstream `mdm-torrent`.
//!
//! The session (librqbit, trackers, DHT, peer filtering, resume data) is the
//! original module: this file only gives the interface a small, pollable job
//! handle, the way [`crate::video::VideoHub`] and [`crate::gallery::GalleryHub`]
//! do for their engines. A magnet first asks the swarm for its file list, then
//! the same session starts it; both steps run off the window's thread.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use mdm_torrent::{
    Encryption, FileEntry, FilePriority, Lookup, LookupStatus, Meta, Peer, Phase, Source, Stats,
    Swarm, SwarmFile, TorrentError,
};

use crate::settings::{ProxyMode, ProxySettings, Settings};

/// What the list shows for one torrent.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// A magnet is asking the swarm for its file list.
    Metadata,
    Running,
    /// Everything is there and it is sharing, with no limit reached yet.
    Seeding,
    Done,
    Paused,
    Failed(String),
}

/// A snapshot the list can copy into its row.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub state: State,
    /// The name from the torrent itself, once it is known.
    pub name: String,
    /// The info hash, once the swarm answered or a file was read.
    pub hash: Option<String>,
    pub done: u64,
    pub total: u64,
    /// Bytes sent to peers in this run.
    pub uploaded: u64,
    /// The share ratio, when there is something to measure.
    pub ratio: f64,
    pub down_speed: f64,
    pub up_speed: f64,
    pub peers: usize,
    /// Other peers with the whole torrent as far as the session knows (#2746).
    pub other_seeds: u32,
    /// A per-torrent share limit reached with `Remove`/`RemoveWithFiles`
    /// (#2738): the row leaves the list once the session has let it go.
    pub share_end: Option<ShareEnd>,
    /// What a finished torrent's sharing is doing now (#2577).
    pub sharing: ShareNow,
}

/// What a finished torrent's sharing is doing now (#2577), for its row and
/// its General tab.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ShareNow {
    /// Not shared (it stopped, a limit was reached, or sharing is off).
    #[default]
    Off,
    /// Shared, until the share ratio `stops_at` (None: no ratio limit).
    On { stops_at: Option<f64> },
    /// Paused while the connection is metered (`crate::metered`).
    Metered,
    /// Waiting, not shared, for the answer to "Keep sharing?".
    Asking,
}

impl ShareNow {
    /// The list's status text for a finished torrent (None: "Complete", as
    /// any download).
    pub fn text(self) -> Option<String> {
        match self {
            ShareNow::Off | ShareNow::Asking => None,
            ShareNow::On { stops_at: None } => Some(crate::i18n::t("Sharing").to_owned()),
            ShareNow::On { stops_at: Some(r) } => Some(crate::i18n::fmt(
                crate::i18n::t("Sharing · stops at {ratio}"),
                &[("ratio", &crate::i18n::decimal(r, 2))],
            )),
            ShareNow::Metered => Some(crate::i18n::t("Paused (metered)").to_owned()),
        }
    }

    /// Being shared, or paused for a metered connection: Stop stops it.
    pub fn stoppable(self) -> bool {
        matches!(self, ShareNow::On { .. } | ShareNow::Metered)
    }
}

/// The General tab's "Sharing" row (#2577): a finished torrent's sharing now;
/// else what it will do once it finishes (`shares`: Keep sharing on and
/// answered; `asked`: "Keep sharing?" answered; `stops_at`: the share ratio
/// limit).
pub fn sharing_row(
    now: ShareNow,
    finished: bool,
    shares: bool,
    asked: bool,
    stops_at: Option<f64>,
) -> String {
    let t = |s: &'static str| crate::i18n::t(s).to_owned();
    if finished {
        return match now {
            ShareNow::On { .. } => now.text().unwrap_or_default(),
            ShareNow::Metered => t("Paused while the connection is metered"),
            ShareNow::Asking => t("Waiting for your answer"),
            ShareNow::Off => t("Not sharing"),
        };
    }
    match (shares, asked, stops_at) {
        (true, _, Some(r)) => crate::i18n::fmt(
            crate::i18n::t("Goes on after the download finishes, until a share ratio of {ratio}"),
            &[("ratio", &crate::i18n::decimal(r, 2))],
        ),
        (true, _, None) => t("Goes on after the download finishes"),
        (false, false, _) => t("You are asked when the download finishes"),
        (false, true, _) => t("Stops when the download finishes"),
    }
}

/// When a finished torrent stops being shared. Both limits off: share forever.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SharingLimits {
    pub ratio: Option<f64>,
    pub secs: Option<u64>,
    /// Stop after sharing this long without sending anything (#2738): a
    /// torrent's own limits only.
    pub idle_secs: Option<u64>,
    /// Stop once this many other seeds have the whole torrent (#2746).
    pub seeds: Option<u32>,
    /// Sharing is off (Options → Torrent settings): a finished torrent stops
    /// like any download.
    pub stop_when_done: bool,
}

impl SharingLimits {
    pub fn of(settings: &Settings) -> Self {
        Self {
            ratio: settings
                .torrent_stop_ratio_on
                .then(|| f64::from(settings.torrent_stop_ratio.max(1)) / 100.0),
            secs: settings
                .torrent_stop_minutes_on
                .then(|| u64::from(settings.torrent_stop_minutes.max(1)) * 60),
            idle_secs: None,
            seeds: settings
                .torrent_stop_seeds_on
                .then(|| settings.torrent_stop_seeds.max(1)),
            // Finished torrents go on sharing only once the person answered
            // "Keep sharing?" (#2577); until then they wait for the answer.
            stop_when_done: !settings.shares_finished(),
        }
    }

    /// Whether a finished torrent has reached either limit.
    pub fn reached(self, uploaded: u64, done: u64, secs: u64) -> bool {
        self.reached_at(uploaded, done, secs, 0, 0)
    }

    /// Whether a finished torrent has reached a limit (the ratio first), as
    /// upstream counts them (#2738, #2746).
    pub fn reached_at(
        self,
        uploaded: u64,
        done: u64,
        secs: u64,
        idle_secs: u64,
        other_seeds: u32,
    ) -> bool {
        if self.stop_when_done {
            return true;
        }
        if let Some(r) = self.ratio
            && done > 0
            && uploaded as f64 / done as f64 >= r
        {
            return true;
        }
        if self.secs.is_some_and(|limit| secs >= limit) {
            return true;
        }
        if self.idle_secs.is_some_and(|limit| idle_secs >= limit) {
            return true;
        }
        self.seeds.is_some_and(|n| other_seeds >= n)
    }
}

/// A torrent's own share limits (#2738), in place of Torrent settings' for
/// all torrents: each one that is set stops it, the first reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OwnShare {
    /// Stop at this share ratio, in hundredths (150: 1.50).
    #[serde(default)]
    pub ratio: Option<u32>,
    /// Stop after sharing this many minutes once finished.
    #[serde(default)]
    pub minutes: Option<u32>,
    /// Stop after this many minutes of sharing without sending anything.
    #[serde(default)]
    pub idle_minutes: Option<u32>,
    /// What happens then.
    #[serde(default)]
    pub then: ShareEnd,
}

impl OwnShare {
    /// As [`SharingLimits`]: the ones set, each at least its smallest value.
    pub fn limits(&self) -> SharingLimits {
        SharingLimits {
            ratio: self.ratio.map(|r| f64::from(r.max(1)) / 100.0),
            secs: self.minutes.map(|m| u64::from(m.max(1)) * 60),
            idle_secs: self.idle_minutes.map(|m| u64::from(m.max(1)) * 60),
            seeds: None,
            stop_when_done: false,
        }
    }
}

/// What happens to a finished torrent when it reaches a share limit (#2738).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShareEnd {
    /// It stops being shared and stays in the list (as Torrent settings' limits do).
    #[default]
    Stop,
    /// It goes from the list; its files stay.
    Remove,
    /// It goes from the list with the files MDM made for it.
    RemoveWithFiles,
}

/// Which seeding limit a finished torrent reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reached {
    Ratio(f64),
    Time(u64),
    Idle(u64),
    Seeds(u32),
}

/// Whether a finished torrent has reached a limit (the ratio first): its own
/// limits when they are set (#2738), else `limits` from Torrent settings.
#[allow(clippy::too_many_arguments)]
pub fn sharing_limit_reached(
    share: Option<OwnShare>,
    uploaded: u64,
    done: u64,
    secs: u64,
    idle_secs: u64,
    other_seeds: u32,
    limits: SharingLimits,
) -> Option<Reached> {
    let limits = share.map_or(limits, |s| s.limits());
    if limits.stop_when_done {
        return Some(Reached::Time(secs));
    }
    let ratio = if done == 0 {
        0.0
    } else {
        uploaded as f64 / done as f64
    };
    if let Some(r) = limits.ratio
        && done > 0
        && ratio >= r
    {
        return Some(Reached::Ratio(ratio));
    }
    if let Some(s) = limits.secs
        && secs >= s
    {
        return Some(Reached::Time(secs));
    }
    if let Some(s) = limits.idle_secs
        && idle_secs >= s
    {
        return Some(Reached::Idle(idle_secs));
    }
    if let Some(n) = limits.seeds
        && other_seeds >= n
    {
        return Some(Reached::Seeds(other_seeds));
    }
    None
}

/// What happens to `share` when it reaches a limit: its own choice, else
/// sharing stops (#2738).
pub fn share_end(share: Option<OwnShare>) -> ShareEnd {
    share.map_or(ShareEnd::Stop, |s| s.then)
}

/// Only a manual SOCKS5 proxy is usable for peers and trackers, as upstream
/// does: HTTP proxies would leave UDP trackers and DHT going around them.
/// The user's own trackers added to a new *public* torrent (#1959), as the
/// original does: the info dictionary stays byte for byte, and a private
/// torrent is left alone. `None` means private; otherwise the bytes to add
/// and how many trackers were new.
pub fn with_extra_trackers(bytes: &[u8], list: &[String]) -> Option<(Vec<u8>, usize)> {
    if mdm_torrent::trackers::private(bytes) {
        return None;
    }
    let added = mdm_torrent::trackers::add_if_public(bytes, list);
    match added {
        Some(with) => Some((
            with.clone(),
            mdm_torrent::trackers::listed(&with)
                .len()
                .saturating_sub(mdm_torrent::trackers::listed(bytes).len()),
        )),
        None => Some((bytes.to_vec(), 0)),
    }
}

/// Why a rename inside a torrent is refused, in the interface language (#3069).
pub fn plan_error(e: &mdm_torrent::rename_plugin::PlanError) -> String {
    use mdm_torrent::rename_plugin::PlanError as P;
    match e {
        P::SingleFile => crate::i18n::t("A single-file torrent keeps its name").to_owned(),
        P::NoSuchEntry => crate::i18n::t("This file isn't in the torrent").to_owned(),
        P::BadName(_) => crate::i18n::t(
            "This name can't be used: it is empty, holds a character such as / \\ : * ? \" < > |, or ends with a dot or a space",
        )
        .to_owned(),
        P::Taken(path) => crate::i18n::fmt(
            crate::i18n::t("Another file or folder of this torrent is already named {name}"),
            &[("name", &crate::i18n::isolate(path))],
        ),
    }
}

/// Rename `from` to `to` (one name changed, in the same folder) on disk,
/// never over anything there (#3069); nothing at `from` (a file not made yet):
/// nothing to do, as long as `to` is free.
fn rename_on_disk(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    let taken = || {
        crate::i18n::fmt(
            crate::i18n::t("Something named {name} is already in the torrent's folder"),
            &[(
                "name",
                &crate::i18n::isolate(&to.file_name().unwrap_or_default().to_string_lossy()),
            )],
        )
    };
    if from.symlink_metadata().is_err() {
        return if to.symlink_metadata().is_ok() {
            Err(taken())
        } else {
            Ok(())
        };
    }
    if to.symlink_metadata().is_ok() {
        let same = std::fs::canonicalize(from)
            .ok()
            .zip(std::fs::canonicalize(to).ok())
            .is_some_and(|(a, b)| a == b);
        if !same {
            return Err(taken());
        }
    }
    std::fs::rename(from, to).map_err(|e| {
        crate::i18n::fmt(
            crate::i18n::t("It couldn't be renamed on the disk: {error}"),
            &[("error", &e.to_string())],
        )
    })
}

/// A rename on disk taken back (a later step failed; #3069).
fn undo_disk(from: &std::path::Path, to: &std::path::Path) {
    if from.symlink_metadata().is_err() && to.symlink_metadata().is_ok() {
        let _ = std::fs::rename(to, from);
    }
}

/// The session's own state folder (piece maps, saved torrents).
fn session_dir() -> PathBuf {
    crate::store::data_dir().join("torrent").join("session")
}

/// The `.torrent` the session keeps for `hash`: librqbit's own state file,
/// `<data dir>/torrent/session/<hash>.torrent` (#2813). Note it is inside
/// `session/`, where librqbit's JSON persistence writes and removes it, not
/// the parent `torrent/` folder (DHT and port files only).
pub fn kept_torrent_path(hash: &str) -> PathBuf {
    session_dir().join(format!("{}.torrent", hash.to_ascii_lowercase()))
}

/// The kept `.torrent`'s bytes, when the session has one: a magnet's arrives
/// with its file list, a `.torrent`'s at once.
pub fn kept_torrent(hash: &str) -> Option<Vec<u8>> {
    mdm_torrent::read_file(&kept_torrent_path(hash)).ok()
}

/// Hash strings of every torrent librqbit saved in `dir`.
fn saved_session_hashes_in(dir: &std::path::Path) -> Vec<String> {
    let db = dir.join("session.json");
    let Ok(raw) = std::fs::read(&db) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let mut saved: Vec<String> = doc
        .get("torrents")
        .and_then(|value| value.as_object())
        .map(|torrents| {
            torrents
                .values()
                .filter_map(|entry| entry.get("info_hash").and_then(|v| v.as_str()))
                .map(|hash| hash.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();
    saved.sort();
    saved.dedup();
    saved
}

/// Take `hash` out of librqbit's saved session list in `dir` and delete its
/// saved `.torrent`/piece map (#2800 regression): when the session was stopped
/// while idle, removing a row didn't touch the saved session, so adding the
/// same torrent again found the old restored torrent and ignored the new
/// ticks.
fn forget_saved_at(dir: &std::path::Path, hash: &str) {
    let hash = hash.to_ascii_lowercase();
    let db = dir.join("session.json");
    if let Ok(raw) = std::fs::read(&db)
        && let Ok(mut doc) = serde_json::from_slice::<serde_json::Value>(&raw)
        && let Some(torrents) = doc.get_mut("torrents").and_then(|value| value.as_object_mut())
    {
        let before = torrents.len();
        torrents.retain(|_, entry| {
            !entry
                .get("info_hash")
                .and_then(|value| value.as_str())
                .is_some_and(|saved| saved.eq_ignore_ascii_case(&hash))
        });
        if torrents.len() != before
            && let Ok(out) = serde_json::to_vec(&doc)
        {
            let tmp = db.with_extension("json.tmp");
            if std::fs::write(&tmp, out).is_ok() {
                let _ = std::fs::rename(&tmp, &db);
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
    for ext in ["torrent", "bitv"] {
        let _ = std::fs::remove_file(dir.join(format!("{hash}.{ext}")));
    }
}

fn forget_saved_session(hash: &str) {
    forget_saved_at(&session_dir(), hash);
}

/// Drop saved session torrents whose rows are no longer in the list (#2800
/// regression) before the engine restores them: an earlier removal while the
/// engine was idle left them in `session.json`, ready to start again or hijack
/// the next Add of the same hash.
pub fn prune_saved_session(keep: &HashSet<String>) {
    let dir = session_dir();
    for hash in saved_session_hashes_in(&dir) {
        if !keep.contains(&hash) {
            forget_saved_at(&dir, &hash);
        }
    }
}

/// A torrent the session doesn't hold (finished and not shared, or stopped;
/// #2477, #2800): what its kept `.torrent` says, what its piece map says is
/// there, and its trackers, as the session's own [`Swarm`] would report.
/// Without a piece map, a `complete` torrent's chosen files are whole. No
/// peers or live numbers: those belong to a running session. None when the
/// kept file is gone or isn't this torrent.
pub fn kept_details(
    hash: &str,
    complete: bool,
    files: Option<&[usize]>,
) -> Option<(Swarm, u32)> {
    let bytes = kept_torrent(hash)?;
    let meta = mdm_torrent::librqbit::torrent_from_bytes(&bytes).ok()?;
    if !meta.info_hash.as_string().eq_ignore_ascii_case(hash) {
        return None;
    }
    let piece_length = meta.info.data.piece_length;
    let entries = mdm_torrent::files_from_bytes(&bytes).ok()?;
    let map = std::fs::read(mdm_torrent::piece_map_file(&session_dir(), hash)).ok();
    let mapped = map
        .as_deref()
        .and_then(|map| mdm_torrent::file_done_from_map(&bytes, map));
    let total: u64 = entries.iter().map(|entry| entry.size).sum();
    let pieces: Vec<bool> = match map.as_deref() {
        Some(map) if mapped.is_some() && piece_length > 0 => (0..total
            .div_ceil(u64::from(piece_length)))
            .map(|p| map[(p / 8) as usize] & (0x80 >> (p % 8)) != 0)
            .collect(),
        _ => Vec::new(),
    };
    let mut done = 0u64;
    let swarm_files: Vec<SwarmFile> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.padding)
        .map(|(index, entry)| {
            let chosen = files.is_none_or(|chosen| chosen.contains(&index));
            let file_done = match &mapped {
                Some(mapped) => mapped.get(index).copied().unwrap_or(0).min(entry.size),
                None if complete && chosen => entry.size,
                None => 0,
            };
            if chosen {
                done = done.saturating_add(file_done);
            }
            SwarmFile {
                index,
                path: entry.path.to_string_lossy().into_owned(),
                size: entry.size,
                done: file_done,
                chosen,
            }
        })
        .collect();
    Some((
        Swarm {
            peers: Vec::new(),
            web_seeds: Vec::new(),
            trackers: mdm_torrent::trackers::listed(&bytes),
            pieces,
            files: swarm_files,
            uploaded: 0,
            peers_seen: 0,
            // From a .torrent file, before the session runs it: no peer yet.
            seeds_live: 0,
            done,
            shared_secs: 0,
        },
        piece_length,
    ))
}

/// The name Save .torrent file as... suggests for the torrent named `name`:
/// one plain file name ending in `.torrent`.
pub fn torrent_file_name(name: &str) -> String {
    let name = mdm_engine::naming::sanitize(name);
    let stem = name.trim_end_matches(".torrent");
    let stem = if stem.is_empty() { "download" } else { stem };
    format!("{stem}.torrent")
}

/// `hash`'s kept `.torrent` written to `to` (#2813).
pub fn export_torrent(hash: &str, to: &std::path::Path) -> Result<(), String> {
    copy_kept(&kept_torrent_path(hash), to)
}

/// `from`'s bytes written to `to`: read whole first, so a `to` that is `from`
/// itself (the kept file chosen in the Save dialog) is rewritten with the same
/// bytes, never emptied.
pub fn copy_kept(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    let bytes = std::fs::read(from).map_err(|why| why.to_string())?;
    std::fs::write(to, bytes).map_err(|why| why.to_string())
}

/// Trackers typed one a line (#3073): each an http, https or udp address with
/// a host that MDM may contact (not on this computer or the local network),
/// once each. Blank lines are skipped.
pub fn parse_tracker_lines(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let tracker = url::Url::parse(line)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https" | "udp") && u.host().is_some());
        if tracker.is_none() {
            return Err(crate::i18n::fmt(
                crate::i18n::t("Not a tracker address: {line}"),
                &[("line", &crate::i18n::ltr(line))],
            ));
        }
        if !mdm_torrent::trackers::allowed(line, false) {
            return Err(crate::i18n::fmt(
                crate::i18n::t(
                    "A tracker on this computer or the local network is never contacted: {line}",
                ),
                &[("line", &crate::i18n::ltr(line))],
            ));
        }
        if !out.iter().any(|o| o == line) {
            out.push(line.to_owned());
        }
    }
    Ok(out)
}

/// Peers' addresses typed one a line (`203.0.113.5:6881`,
/// `[2001:db8::5]:6881`; #3071), each once.
pub fn parse_peer_lines(text: &str) -> Result<Vec<SocketAddr>, String> {
    let mut out: Vec<SocketAddr> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some(addr) = line
            .parse::<SocketAddr>()
            .ok()
            .filter(|a| a.port() != 0)
        else {
            return Err(crate::i18n::fmt(
                crate::i18n::t("Not a peer's address and port: {line}"),
                &[("line", &crate::i18n::ltr(line))],
            ));
        };
        if !out.contains(&addr) {
            out.push(addr);
        }
    }
    Ok(out)
}

/// Addresses banned by hand, typed one a line (#3071); a peer's port, given,
/// is left off (a ban is the whole address).
pub fn parse_banned_lines(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let ip = line
            .parse::<IpAddr>()
            .ok()
            .or_else(|| line.parse::<SocketAddr>().ok().map(|a| a.ip()));
        let Some(ip) = ip else {
            return Err(crate::i18n::fmt(
                crate::i18n::t("Not an IP address: {line}"),
                &[("line", &crate::i18n::ltr(line))],
            ));
        };
        let ip = ip.to_string();
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    Ok(out)
}

/// A typed share ratio ("2", "1.5", "0,75") in hundredths, at least 0.01;
/// None when it isn't a number above 0.
pub fn ratio_hundredths(text: &str) -> Option<u32> {
    let value: f64 = text.trim().replace(',', ".").parse().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let hundredths = (value * 100.0).round();
    (hundredths >= 1.0).then(|| (hundredths as u32).min(100_000))
}

/// How a file's level was typed for a whole folder/multi-selection? Not here.

/// The trackers `offered` brings that the list's copy of `hash` lacks (#2816).
/// Trackers on this computer or the local network are never offered.
pub fn missing_trackers(hash: &str, offered: &[String], proxied: bool) -> Vec<String> {
    let have = kept_torrent(hash)
        .map(|bytes| mdm_torrent::trackers::listed(&bytes))
        .unwrap_or_default();
    mdm_torrent::trackers::missing(&have, offered, proxied)
}

/// The trackers a magnet link or a `.torrent`'s bytes bring, as the list keeps
/// them: what a torrent added again offers (#2816).
pub fn offered_trackers(url: &str, bytes: Option<&[u8]>) -> Vec<String> {
    match bytes {
        Some(bytes) => mdm_torrent::trackers::listed(bytes),
        None => mdm_torrent::trackers::in_magnet(url),
    }
}

/// Whether the Add sheet's folder can be written to (#2828): made when it isn't
/// there, then a probe file is written and removed. `Err` is the system's own
/// reason, as the sheet quotes it.
pub fn can_write(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|why| why.to_string())?;
    let probe = dir.join(".mdm-write-test");
    std::fs::write(&probe, b"").map_err(|why| why.to_string())?;
    std::fs::remove_file(&probe).map_err(|why| why.to_string())
}

pub fn torrent_proxy(p: &ProxySettings) -> Option<String> {
    if p.mode != ProxyMode::Manual {
        return None;
    }
    let scheme = p.url.split_once("://")?.0.to_ascii_lowercase();
    if scheme != "socks5" && scheme != "socks5h" {
        return None;
    }
    let mut url = url::Url::parse(&p.url).ok()?;
    if !p.user.is_empty() {
        url.set_username(&p.user).ok()?;
    }
    if !p.password.is_empty() {
        url.set_password(Some(&p.password)).ok()?;
    }
    Some(url.to_string())
}

struct Job {
    name: String,
    hash: Option<String>,
    /// The folder the torrent writes into: its own folder for several files,
    /// the download folder for one (#3069, for renames on disk).
    folder: PathBuf,
    /// Set once the metadata step is over; before that there is no hash to
    /// pause, and stopping only drops the row's interest in the result.
    dropped: bool,
    paused: bool,
    ended: bool,
    failed: Option<String>,
    /// A finished torrent's clock starts when librqbit first says "Finished".
    finished: Option<Instant>,
    /// librqbit restarts its upload counter on every resume, so keep a total.
    uploaded_total: u64,
    last_uploaded: u64,
    last: Option<Stats>,
    /// Its own share limits (#2738); None: Torrent settings'.
    share: Option<OwnShare>,
    /// Seconds shared after finishing without sending anything (#2738).
    idle_secs: u64,
    last_tick: Option<Instant>,
    /// Other seeds as last counted while it ran (#2746).
    other_seeds: u32,
    /// Set when a share limit took it off the list (`Remove`/`RemoveWithFiles`).
    share_end: Option<ShareEnd>,
    /// Finished, paused and not shared, waiting for the answer to "Keep
    /// sharing?" (#2577).
    asking: bool,
    /// Paused because the connection is metered (#2577).
    metered: bool,
    /// Started by hand although it was finished: it goes on sharing without
    /// asking.
    manual: bool,
    /// The files chosen to download (#2800): None: all of them. Kept on the
    /// job so Resume can add a torrent the session let go with this choice.
    files: Option<Vec<usize>>,
    /// Each file's priority levels (#2738), kept to hand to the session when
    /// a torrent is added again.
    priorities: Vec<u8>,
    /// Finished and not in the session (#2800): its row is still Complete and
    /// its details come from the kept .torrent and piece map until resumed.
    offline_done: bool,
    /// Paused because its Files tab got more files ticked (#2800): it stays
    /// Paused while the session catches up, until Resume is pressed.
    paused_by_choice: bool,
    /// Its numbers came from the kept files, not a running session (#2800):
    /// fall back to these until the session reports again.
    kept_done: u64,
    kept_total: u64,
}

/// A metadata lookup in progress, polled by the Add torrent sheet. The engine
/// does the waiting off the window's thread; this handle only reads its slot.
#[derive(Clone)]
pub struct Probe {
    result: Arc<Mutex<Option<Result<Meta, String>>>>,
    progress: Arc<Lookup>,
    started: Instant,
    from_magnet: bool,
}

impl Probe {
    /// The answer, once the swarm (or the file) has answered.
    pub fn take(&self) -> Option<Result<Meta, String>> {
        self.result.lock().ok()?.take()
    }

    pub fn status(&self) -> LookupStatus {
        self.progress.status()
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn from_magnet(&self) -> bool {
        self.from_magnet
    }
}

/// Turn the sheet's ticked rows into the indexes the engine takes. `None`
/// means every file, as upstream's Add dialog passes when nothing was unticked.
pub fn chosen_files(files: &[FileEntry], chosen: &[bool]) -> Option<Vec<usize>> {
    let indexes: Vec<usize> = files
        .iter()
        .enumerate()
        .filter(|(_, file)| !file.padding)
        .filter_map(|(i, _)| chosen.get(i).copied().unwrap_or(false).then_some(i))
        .collect();
    let all = files.iter().filter(|file| !file.padding).count() == indexes.len();
    (!all).then_some(indexes)
}

/// A file's priority as the saved levels say (#2738): a file past the end of
/// `levels` is Normal, the engine's own default.
pub fn level_at(levels: &[u8], index: usize) -> FilePriority {
    match levels.get(index).copied().unwrap_or(0) {
        0 => FilePriority::Normal,
        1 => FilePriority::High,
        _ => FilePriority::Maximum,
    }
}

/// `levels` with one file's priority changed: the engine takes a file's level
/// by its index, and the trailing Normal ones are left out as upstream saves
/// them, so a change to the last file doesn't grow the list for nothing.
pub fn levels_with(levels: &[u8], index: usize, priority: FilePriority) -> Vec<u8> {
    let mut next = levels.to_vec();
    if next.len() <= index {
        // A file past the end reads as Normal, so its level is the only one
        // that has to be written; the gap in between stays Normal.
        if priority == FilePriority::Normal {
            return next;
        }
        next.resize(index + 1, 0);
    }
    next[index] = priority.level();
    while next.last() == Some(&0) {
        next.pop();
    }
    next
}

/// The levels of a whole torrent: `chosen` files get `priority`, every file
/// left out is Skip (it has no level at all, the unticked box being one
/// state), and the trailing Normal levels are dropped.
pub fn levels_from(count: usize, chosen: &[bool], priority: FilePriority) -> Vec<u8> {
    let mut levels = vec![0u8; count];
    for (index, on) in chosen.iter().enumerate().take(count) {
        if *on {
            levels[index] = priority.level();
        }
    }
    while levels.last() == Some(&0) {
        levels.pop();
    }
    levels
}

/// `levels` with several files' priorities changed at once (#2908): picked
/// rows or every file in a folder share one value.
pub fn levels_with_many(levels: &[u8], indexes: &[usize], priority: FilePriority) -> Vec<u8> {
    let mut next = levels.to_vec();
    for &index in indexes {
        if priority == FilePriority::Normal {
            if index < next.len() {
                next[index] = 0;
            }
        } else {
            if next.len() <= index {
                next.resize(index + 1, 0);
            }
            next[index] = priority.level();
        }
    }
    while next.last() == Some(&0) {
        next.pop();
    }
    next
}

/// The indexes of the files inside `folder` (a relative path in the torrent,
/// `/` between parts; the folder itself or any folder below it), as the Files
/// tab sets a folder's priority or renames it (#2908, #3069).
pub fn files_in_folder(files: &[(usize, String)], folder: &str) -> Vec<usize> {
    let folder = folder.trim_end_matches('/');
    if folder.is_empty() {
        return files.iter().map(|(index, _)| *index).collect();
    }
    let prefix = format!("{folder}/");
    files
        .iter()
        .filter(|(_, path)| path == folder || path.starts_with(&prefix))
        .map(|(index, _)| *index)
        .collect()
}

/// Everything a session is built from, kept so one can be started again after
/// the engine stopped while idle.
struct SessionPlan {
    listen: bool,
    upnp: bool,
    port: u16,
    utp: bool,
    dht: bool,
    lsd: bool,
    proxy: Option<String>,
    blocklist: Option<std::path::PathBuf>,
    /// Torrent settings → Encryption (#2654): the policy a session started
    /// again after an idle stop is given, as the entry one had.
    encryption: Encryption,
}

/// Owns the torrent session: started at launch, and again when a torrent comes
/// after the engine was stopped while idle.
pub struct TorrentHub {
    runtime: tokio::runtime::Runtime,
    /// The user's own trackers, added to every new public torrent (#1959).
    extra_trackers: Arc<Mutex<Vec<String>>>,
    plan: SessionPlan,
    /// Stop the engine when no torrent is running (Options → Torrent settings).
    stop_idle: AtomicBool,
    /// The upload cap the settings ask for, kept so a session started again
    /// after an idle stop has it too.
    upload_cap: Mutex<Option<u64>>,
    /// The global download cap (bytes/s, None = unlimited), kept for the same
    /// reason and applied to the whole torrent session.
    download_cap: Mutex<Option<u64>>,
    /// The automatic cap's last answer (`crate::sharecap`), for the session's
    /// effective upload limit.
    auto_cap: Mutex<Option<u64>>,
    /// The automatic upload cap's state (#2577).
    share_cap: Mutex<crate::sharecap::UploadCap>,
    /// The connection's answer on metered networks (`crate::metered`).
    metered_watch: crate::metered::Watch,
    /// Finished torrents paused for a metered connection (#2577).
    metered_gate: Mutex<crate::metered::Gate>,
    /// Steady clock for the automatic cap's rate.
    share_started: Instant,
    /// "Keep sharing" is on and the person was asked (#2577).
    shares_finished: AtomicBool,
    /// "Keep sharing" is on (answered or not yet).
    keep_sharing: AtomicBool,
    /// Torrent settings → "Use at most half of my upload speed".
    upload_auto: AtomicBool,
    /// Torrent settings → "Pause sharing on metered connections".
    metered_pause: AtomicBool,
    session: Mutex<Option<Arc<mdm_torrent::Torrents>>>,
    startup_error: Option<String>,
    /// Why the last start of the session failed, when it did: the interface
    /// says what went wrong instead of a bare "could not start".
    last_error: Mutex<Option<String>>,
    jobs: Arc<Mutex<HashMap<u64, Job>>>,
    /// Metadata lookups still running (the Add sheet's, before a row exists):
    /// the idle stop must not take the session out from under one.
    probes: Arc<AtomicUsize>,
    next_id: AtomicU64,
    limits: Arc<Mutex<SharingLimits>>,
    /// Peers banned by hand as last set (#2738), for a session started again.
    banned: Mutex<Vec<IpAddr>>,
    /// Things that went wrong out of sight of a click (#3069): why a rename
    /// inside a torrent failed, shown by the next tick.
    notices: Arc<Mutex<Vec<String>>>,
}

impl TorrentHub {
    pub fn new(settings: &Settings) -> Option<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mdm-torrent")
            .enable_all()
            .build()
            .ok()?;
        let mut cfg = mdm_torrent::Config::new(crate::store::data_dir().join("torrent"));
        // GPUI hands the session its own output folder; it has no app-level
        // storage grant to pass, so the storage factory must not ask for one.
        cfg.require_authorization = false;
        let proxy = settings
            .torrent_proxy
            .then(|| torrent_proxy(&settings.proxy))
            .flatten();
        cfg.proxy = proxy;
        cfg.listen = settings.torrent_incoming;
        cfg.upnp = settings.torrent_upnp;
        cfg.port = (settings.torrent_port > 0).then_some(settings.torrent_port);
        cfg.utp = settings.torrent_utp;
        cfg.dht = settings.torrent_dht;
        cfg.lsd = settings.torrent_lsd;
        cfg.encryption = settings.torrent_encryption;
        cfg.banned = settings.banned_peers();
        let blocklist = blocklist_file(&settings.torrent_blocklist, &runtime);
        cfg.blocklist = blocklist.clone();
        let (session, startup_error) = match runtime.block_on(mdm_torrent::Torrents::start(cfg)) {
            Ok(session) => (Some(Arc::new(session)), None),
            Err(why) => (None, Some(why.to_string())),
        };
        let limits = SharingLimits::of(settings);
        let download_cap = settings.speed_limit_bytes();
        if let Some(session) = &session {
            session.set_upload_limit(upload_limit(settings));
            session.set_download_limit(download_cap);
        }
        let plan = SessionPlan {
            listen: settings.torrent_incoming,
            upnp: settings.torrent_upnp,
            port: settings.torrent_port,
            utp: settings.torrent_utp,
            dht: settings.torrent_dht,
            lsd: settings.torrent_lsd,
            proxy: settings
                .torrent_proxy
                .then(|| torrent_proxy(&settings.proxy))
                .flatten(),
            blocklist,
            encryption: settings.torrent_encryption,
        };
        Some(Self {
            runtime,
            extra_trackers: Arc::new(Mutex::new(settings.torrent_extra_trackers.clone())),
            plan,
            stop_idle: AtomicBool::new(settings.torrent_stop_idle),
            upload_cap: Mutex::new(upload_limit(settings)),
            download_cap: Mutex::new(download_cap),
            auto_cap: Mutex::new(None),
            share_cap: Mutex::new(crate::sharecap::UploadCap::new(
                settings.torrent_upload_measured.clone(),
            )),
            metered_watch: crate::metered::Watch::default(),
            metered_gate: Mutex::new(crate::metered::Gate::default()),
            share_started: Instant::now(),
            shares_finished: AtomicBool::new(settings.shares_finished()),
            keep_sharing: AtomicBool::new(settings.torrent_keep_sharing),
            upload_auto: AtomicBool::new(settings.torrent_upload_auto),
            metered_pause: AtomicBool::new(settings.torrent_metered_pause),
            session: Mutex::new(session),
            startup_error: startup_error.clone(),
            last_error: Mutex::new(startup_error),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            probes: Arc::new(AtomicUsize::new(0)),
            next_id: AtomicU64::new(1),
            limits: Arc::new(Mutex::new(limits)),
            banned: Mutex::new(settings.banned_peers()),
            notices: Arc::new(Mutex::new(Vec::new())),
        })
    }

    /// Settings changed: sharing limits and the global upload cap take effect
    /// at once. The SOCKS5 choice needs a new session and is read at startup.
    pub fn update_settings(&self, settings: &Settings) {
        *self.extra_trackers.lock().unwrap() = settings.torrent_extra_trackers.clone();
        self.stop_idle
            .store(settings.torrent_stop_idle, Ordering::Relaxed);
        *self.limits.lock().unwrap() = SharingLimits::of(settings);
        self.shares_finished
            .store(settings.shares_finished(), Ordering::Relaxed);
        self.keep_sharing
            .store(settings.torrent_keep_sharing, Ordering::Relaxed);
        self.upload_auto
            .store(settings.torrent_upload_auto, Ordering::Relaxed);
        self.metered_pause
            .store(settings.torrent_metered_pause, Ordering::Relaxed);
        let auto = if settings.torrent_upload_auto {
            *self.auto_cap.lock().unwrap()
        } else {
            *self.auto_cap.lock().unwrap() = None;
            None
        };
        let effective = crate::sharecap::combine(settings.torrent_upload_limit(), auto);
        *self.upload_cap.lock().unwrap() = effective;
        let download_cap = settings.speed_limit_bytes();
        *self.download_cap.lock().unwrap() = download_cap;
        let banned = settings.banned_peers();
        if let Ok(mut list) = self.banned.lock() {
            *list = banned.clone();
        }
        if let Some(session) = self.session() {
            session.set_upload_limit(effective);
            session.set_download_limit(download_cap);
            // Encryption takes effect on the connections made from now on, so
            // the running session gets it too, not only the next one.
            session.set_encryption(settings.torrent_encryption);
            // A ban (or one lifted) holds at once in the running session.
            session.set_banned(&banned);
        }
    }

    /// The session, when one is running; reading it never starts one.
    fn session(&self) -> Option<Arc<mdm_torrent::Torrents>> {
        self.session.lock().ok()?.clone()
    }

    /// The session, started now when the engine was stopped while idle.
    fn ensure_session(&self) -> Option<Arc<mdm_torrent::Torrents>> {
        if let Some(session) = self.session() {
            return Some(session);
        }
        let mut cfg = mdm_torrent::Config::new(crate::store::data_dir().join("torrent"));
        cfg.require_authorization = false;
        cfg.proxy = self.plan.proxy.clone();
        cfg.listen = self.plan.listen;
        cfg.upnp = self.plan.upnp;
        cfg.port = (self.plan.port > 0).then_some(self.plan.port);
        cfg.utp = self.plan.utp;
        cfg.dht = self.plan.dht;
        cfg.lsd = self.plan.lsd;
        cfg.blocklist = self.plan.blocklist.clone();
        cfg.encryption = self.plan.encryption;
        cfg.banned = self.banned.lock().map(|list| list.clone()).unwrap_or_default();
        let (started, error) = match self.runtime.block_on(mdm_torrent::Torrents::start(cfg)) {
            Ok(session) => (Some(Arc::new(session)), None),
            Err(why) => (None, Some(why.to_string())),
        };
        if let Some(session) = &started {
            session.set_upload_limit(self.upload_limit_now());
            if let Ok(cap) = self.download_cap.lock() {
                session.set_download_limit(*cap);
            }
        }
        if let Ok(mut last) = self.last_error.lock() {
            *last = error;
        }
        let mut slot = self.session.lock().ok()?;
        *slot = started;
        slot.clone()
    }

    /// Why starting the session failed, in the engine's words.
    pub fn start_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .ok()
            .and_then(|error| error.clone())
    }

    /// Options → Torrent settings: with nothing running, the engine lets go of
    /// its DHT, its listening port and the session's memory.
    pub fn stop_if_idle(&self) {
        if !self.stop_idle.load(Ordering::Relaxed) {
            return;
        }
        let busy = self
            .jobs
            .lock()
            .map(|jobs| jobs.values().any(|job| !job.ended))
            .unwrap_or(true)
            || self.probes.load(Ordering::Relaxed) > 0;
        if busy {
            return;
        }
        let session = self.session.lock().ok().and_then(|mut slot| slot.take());
        // Stop it before anything can start another: the old session holds the
        // listening port and the DHT until `stop` finishes, so dropping it and
        // starting at once made the next torrent's session fail to start.
        if let Some(session) = session {
            self.runtime.block_on(session.stop());
        }
    }

    /// The upload cap the settings ask for now.
    fn upload_limit_now(&self) -> Option<u64> {
        self.upload_cap.lock().ok().and_then(|cap| *cap)
    }

    /// The finished torrents that share right now, and all the bytes every
    /// job has sent (for the automatic cap and the metered gate, #2577).
    fn sharing_hashes(&self) -> (Vec<String>, u64) {
        let mut hashes = Vec::new();
        let mut sent = 0u64;
        if let Ok(jobs) = self.jobs.lock() {
            for job in jobs.values() {
                sent = sent.saturating_add(job.uploaded_total);
                if job.finished.is_some()
                    && !job.asking
                    && !job.metered
                    && !job.ended
                    && !job.paused
                    && job.last.as_ref().is_some_and(|s| s.phase == Phase::Finished)
                {
                    if let Some(hash) = &job.hash {
                        hashes.push(hash.clone());
                    }
                }
            }
        }
        (hashes, sent)
    }

    /// Every 2 s (#2577): sharing's guard rails. The upload limit for all
    /// torrents (Torrent settings' own and the automatic cap at half the
    /// measured upload speed, the lower); sharing paused while the
    /// connection is metered and going on once it isn't. Returns the
    /// measures when they changed, to keep in the settings.
    pub fn share_tick(&self, settings: &Settings) -> Option<Vec<crate::sharecap::Measured>> {
        let (net, _answered) = self.metered_watch.now();
        let metered_on =
            settings.torrent_metered_pause && net.as_ref().is_some_and(|n| n.metered);
        let own = settings.torrent_upload_limit();
        let network =
            crate::metered::network_key(net.as_ref().map_or("", |n| n.network.as_str()));
        let (sharing_now, sent) = self.sharing_hashes();
        let changed = if settings.torrent_upload_auto {
            let unix = i64::try_from(crate::task::now_seconds()).unwrap_or(0);
            let mut cap = self.share_cap.lock().unwrap();
            let auto = cap.tick(crate::sharecap::Input {
                now: self.share_started.elapsed().as_secs_f64(),
                unix,
                sent,
                sharing: !sharing_now.is_empty() && !metered_on,
                network: &network,
                own,
            });
            *self.auto_cap.lock().unwrap() = auto;
            cap.take_changed()
        } else {
            *self.auto_cap.lock().unwrap() = None;
            None
        };
        let auto = *self.auto_cap.lock().unwrap();
        let effective = crate::sharecap::combine(own, auto);
        {
            let mut limit = self.upload_cap.lock().unwrap();
            if *limit != effective {
                *limit = effective;
                if let Some(session) = self.session() {
                    session.set_upload_limit(effective);
                }
            }
        }
        let acts = self
            .metered_gate
            .lock()
            .unwrap()
            .step(metered_on, &sharing_now);
        if !acts.pause.is_empty() || !acts.resume.is_empty() {
            if let Ok(mut jobs) = self.jobs.lock() {
                for job in jobs.values_mut() {
                    if let Some(hash) = &job.hash {
                        if acts.pause.contains(hash) {
                            job.metered = true;
                        }
                        if acts.resume.contains(hash) {
                            job.metered = false;
                        }
                    }
                }
            }
            if let Some(session) = self.session() {
                for hash in acts.pause {
                    let (session, hash) = (session.clone(), hash);
                    self.runtime.handle().spawn(async move {
                        let _ = session.pause(&hash).await;
                    });
                }
                for hash in acts.resume {
                    let (session, hash) = (session.clone(), hash);
                    self.runtime.handle().spawn(async move {
                        let _ = session.resume(&hash).await;
                    });
                }
            }
        }
        changed
    }

    /// Applies "Keep sharing" as chosen or answered (#2577): finished
    /// torrents share again (those waiting for the answer go on in the
    /// session; ones stopped meanwhile start again), or stop sharing.
    pub fn apply_sharing(&self, settings: &Settings) {
        self.update_settings(settings);
        let share = settings.shares_finished();
        let limits = *self.limits.lock().unwrap();
        let metered_paused = self
            .metered_gate
            .lock()
            .map(|gate| gate.paused())
            .unwrap_or(false);
        let mut resume = Vec::new();
        let mut pause = Vec::new();
        if let Ok(mut jobs) = self.jobs.lock() {
            for job in jobs.values_mut() {
                let Some(hash) = job.hash.clone() else {
                    continue;
                };
                let complete = job.finished.is_some()
                    || job
                        .last
                        .as_ref()
                        .is_some_and(|s| s.total > 0 && s.done >= s.total);
                if !complete || job.share_end.is_some() {
                    continue;
                }
                if share {
                    let secs = job
                        .finished
                        .map(|at| at.elapsed().as_secs())
                        .unwrap_or(0);
                    let reached = sharing_limit_reached(
                        job.share,
                        job.uploaded_total,
                        job.done().max(1),
                        secs,
                        job.idle_secs,
                        job.other_seeds,
                        limits,
                    );
                    if (job.asking || job.ended) && reached.is_none() {
                        job.asking = false;
                        job.ended = false;
                        job.metered = false;
                        resume.push(hash);
                    }
                } else if job.asking {
                    // Waiting for the answer, and the answer is no.
                    job.asking = false;
                    job.ended = true;
                } else if !job.ended {
                    job.metered = false;
                    job.ended = true;
                    pause.push(hash);
                }
            }
        }
        if let Ok(mut gate) = self.metered_gate.lock() {
            for hash in &resume {
                gate.forget(hash);
            }
            if share && metered_paused {
                // They share once the connection isn't metered any more.
                gate.keep(resume.clone());
                resume.clear();
            }
        }
        if let Some(session) = self.session() {
            for hash in resume {
                let (session, hash) = (session.clone(), hash);
                self.runtime.handle().spawn(async move {
                    let _ = session.resume(&hash).await;
                });
            }
            for hash in pause {
                let (session, hash) = (session.clone(), hash);
                self.runtime.handle().spawn(async move {
                    let _ = session.pause(&hash).await;
                });
            }
        }
    }

    /// "Keep sharing?" closed unanswered (#2577): these torrents aren't
    /// shared, and the question comes again next time.
    pub fn dismiss_asking(&self) {
        if let Ok(mut jobs) = self.jobs.lock() {
            for job in jobs.values_mut() {
                if job.asking {
                    job.asking = false;
                    job.ended = true;
                }
            }
        }
    }

    /// A torrent the saved session already knows (resume data from last run).
    pub fn has(&self, hash: &str) -> bool {
        self.session().is_some_and(|session| session.has(hash))
    }

    /// A job for a row whose torrent the saved session doesn't hold (#2800):
    /// a finished torrent kept only as its .torrent and piece map, or a
    /// stopped one whose files are still on disk. Its details come from the
    /// kept files; Resume adds it to a session again.
    pub fn restore_kept(
        &self,
        hash: String,
        name: String,
        done: bool,
        folder: PathBuf,
        files: Option<Vec<usize>>,
        priorities: Vec<u8>,
    ) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (kept_done, kept_total) = kept_details(&hash, done, files.as_deref())
            .map(|(swarm, _)| {
                (
                    swarm.done,
                    swarm
                        .files
                        .iter()
                        .filter(|file| file.chosen)
                        .map(|file| file.size)
                        .sum(),
                )
            })
            .unwrap_or((0, 0));
        let job = Job {
            name,
            hash: Some(hash),
            folder,
            dropped: false,
            paused: !done,
            ended: true,
            failed: None,
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
            share: None,
            idle_secs: 0,
            last_tick: None,
            other_seeds: 0,
            share_end: None,
            asking: false,
            metered: false,
            manual: false,
            files,
            priorities,
            offline_done: done,
            paused_by_choice: false,
            kept_done,
            kept_total,
        };
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(id, job);
        }
        id
    }

    /// The files chosen for a job (#2800), kept when a session starts again.
    pub fn set_files(&self, id: u64, files: Option<Vec<usize>>) {
        if let Ok(mut jobs) = self.jobs.lock()
            && let Some(job) = jobs.get_mut(&id)
        {
            job.files = files;
        }
    }

    /// Bridge a row restored from the list back to a torrent in the saved
    /// session. `paused` is the row's state before the restart: a torrent the
    /// person had paused stays paused, not an engine error. Its progress is read
    /// again on the next tick.
    pub fn restore(&self, hash: String, name: String, paused: bool, folder: PathBuf) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let job = Job {
            name,
            hash: Some(hash),
            folder,
            dropped: false,
            paused,
            ended: false,
            failed: None,
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
            share: None,
            idle_secs: 0,
            last_tick: None,
            other_seeds: 0,
            share_end: None,
            asking: false,
            metered: false,
            manual: false,
            files: None,
            priorities: Vec::new(),
            offline_done: false,
            paused_by_choice: false,
            kept_done: 0,
            kept_total: 0,
        };
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(id, job);
        }
        id
    }

    /// Read a local `.torrent` into the source the engine expects. A `file://`
    /// URL and a plain path are both accepted.
    pub fn file_source(text: &str) -> Option<Source> {
        let path = text.strip_prefix("file://").unwrap_or(text);
        let path = PathBuf::from(path);
        if !path.is_file() {
            return None;
        }
        let bytes = mdm_torrent::read_file(&path).ok()?;
        Some(Source::File(bytes))
    }

    fn extra_tracker_lock(&self) -> Vec<String> {
        self.extra_trackers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Ask the session for a torrent's file list before adding it. The lookup
    /// runs on the session's runtime; the Add sheet polls [`Probe`] each tick.
    /// The same 180 seconds upstream's Add torrent dialog gives a magnet.
    pub fn probe(&self, source: Source) -> Option<Probe> {
        let session = self.ensure_session()?;
        let list = self.extra_tracker_lock();
        let source = match source {
            Source::File(bytes) => match with_extra_trackers(&bytes, &list) {
                Some((with, _)) => Source::File(with),
                None => Source::File(bytes),
            },
            other => other,
        };
        let result = Arc::new(Mutex::new(None));
        let progress = Arc::new(Lookup::default());
        let from_magnet = matches!(&source, Source::Magnet(_));
        let (out, watch) = (result.clone(), progress.clone());
        let probes = self.probes.clone();
        probes.fetch_add(1, Ordering::Relaxed);
        self.runtime.handle().spawn(async move {
            let answer = session
                .metadata(&source, Duration::from_secs(180), Some(&watch))
                .await
                .map_err(|why| why.to_string());
            if let Ok(mut slot) = out.lock() {
                *slot = Some(answer);
            }
            probes.fetch_sub(1, Ordering::Relaxed);
        });
        Some(Probe {
            result,
            progress,
            started: Instant::now(),
            from_magnet,
        })
    }

    /// Start from metadata the Add sheet already looked up, so answering the
    /// swarm is not repeated after the user ticks the files. `files` indexes
    /// into `meta.files`; `None` downloads everything. `paused` is the sheet's
    /// "Later" choice — the torrent is added but does not start.
    pub fn start_meta(
        &self,
        meta: Meta,
        dir: PathBuf,
        create_subfolder: bool,
        files: Option<Vec<usize>>,
        paused: bool,
    ) -> u64 {
        // A folder typed in the new-task dialog may not exist yet.
        let _ = std::fs::create_dir_all(&dir);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let name = meta.name.clone();
        let folder = meta.folder_in_with_subfolder(&dir, create_subfolder);
        let job = Job {
            name: name.clone(),
            hash: Some(meta.info_hash.clone()),
            folder,
            dropped: false,
            paused,
            ended: false,
            failed: self.startup_error.clone(),
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
            share: None,
            idle_secs: 0,
            last_tick: None,
            other_seeds: 0,
            share_end: None,
            asking: false,
            metered: false,
            manual: false,
            files: files.clone(),
            priorities: Vec::new(),
            offline_done: false,
            paused_by_choice: false,
            kept_done: 0,
            kept_total: 0,
        };
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(id, job);
        }
        let Some(session) = self.ensure_session() else {
            return id;
        };
        add_meta(
            self.runtime.handle().clone(),
            session,
            self.jobs.clone(),
            id,
            meta,
            dir,
            create_subfolder,
            files,
            paused,
        );
        id
    }

    /// Give a torrent already in the list the trackers `list` brings (#2816):
    /// what the Add sheet offers when the same torrent is added again. The kept
    /// `.torrent` is rewritten, and a running session's copy is added again so
    /// the new trackers are used at once. `Ok` is how many were new.
    pub fn add_trackers(&self, hash: &str, list: &[String]) -> Result<usize, String> {
        let bytes = kept_torrent(hash).ok_or_else(|| crate::i18n::t("no data folder").to_owned())?;
        let with = mdm_torrent::trackers::add(&bytes, list)
            .ok_or_else(|| mdm_torrent::TorrentError::NotATorrent.to_string())?;
        let added = mdm_torrent::trackers::listed(&with)
            .len()
            .saturating_sub(mdm_torrent::trackers::listed(&bytes).len());
        if with != bytes {
            std::fs::write(kept_torrent_path(hash), &with).map_err(|why| why.to_string())?;
            // A session that doesn't run is left alone: the next one reads the
            // trackers from the kept file.
            if let Some(session) = self.session().filter(|session| session.has(hash)) {
                let hash = hash.to_owned();
                self.runtime
                    .handle()
                    .spawn(async move {
                        let _ = session.readd(&hash, &with, false).await;
                    });
            }
        }
        Ok(added)
    }

    /// Change which of the torrent's files are downloaded (#2738, #2800).
    /// `files` indexes into the torrent's file list, padding files included;
    /// `all` stores all files chosen as None, like the original. `reopen`:
    /// the torrent is finished and gains a file, so a session that holds it
    /// opens its files again on the new choice, its pieces kept, and waits
    /// paused until Resume. `pause`: hold it paused after the change.
    pub fn choose_files(&self, id: u64, files: Vec<usize>, all: bool, reopen: bool, pause: bool) {
        let Some(session) = (if reopen { self.ensure_session() } else { self.session() }) else {
            // Without a session the choice lives on the job; Resume uses it.
            if let Ok(mut jobs) = self.jobs.lock()
                && let Some(job) = jobs.get_mut(&id)
            {
                job.files = if all { None } else { Some(files) };
                if reopen {
                    job.offline_done = false;
                    job.finished = None;
                    job.paused_by_choice = true;
                    job.paused = true;
                    job.ended = true;
                }
            }
            return;
        };
        let Some((hash, bytes, should_pause)) = self.jobs.lock().ok().and_then(|mut jobs| {
            let job = jobs.get_mut(&id)?;
            let hash = job.hash.clone()?;
            job.files = if all { None } else { Some(files.clone()) };
            if reopen {
                // A finished torrent given more files (#2800) isn't finished
                // any more: it waits paused until Resume.
                job.offline_done = false;
                job.finished = None;
                job.paused_by_choice = true;
                job.paused = true;
                job.ended = true;
            } else if pause {
                job.paused = true;
                job.ended = true;
            }
            let bytes = if reopen { kept_torrent(&hash) } else { None };
            Some((hash, bytes, pause || reopen))
        }) else {
            return;
        };
        if reopen && bytes.is_none() {
            return;
        }
        if let Some((swarm, _)) =
            kept_details(&hash, false, if all { None } else { Some(&files) })
            && let Ok(mut jobs) = self.jobs.lock()
            && let Some(job) = jobs.get_mut(&id)
        {
            job.kept_done = swarm.done;
            job.kept_total = swarm
                .files
                .iter()
                .filter(|file| file.chosen)
                .map(|file| file.size)
                .sum();
        }
        let chosen: HashSet<usize> = files.into_iter().collect();
        let active = session.has(&hash);
        let jobs = self.jobs.clone();
        self.runtime.handle().spawn(async move {
            if active {
                if reopen {
                    let _ = session.choose(&hash, &chosen).await;
                    if let Some(bytes) = bytes {
                        let _ = session.readd(&hash, &bytes, false).await;
                    }
                } else {
                    let _ = session.choose(&hash, &chosen).await;
                }
                // Resume may have been pressed before the session caught up:
                // then it isn't held paused any more.
                let still_paused = jobs.lock().ok().is_some_and(|jobs| {
                    jobs.get(&id).is_some_and(|job| job.paused_by_choice || !reopen && job.paused)
                });
                if should_pause && still_paused {
                    let _ = session.pause(&hash).await;
                }
            }
        });
    }

    /// Each file's priority (#2738): a higher level's pieces are asked for
    /// first, `Skip` being the unticked box ([`Self::choose_files`]). The
    /// session follows at once, and keeps them for every later add of the
    /// same torrent; `levels` are [`levels_with`]/[`levels_from`]'s.
    pub fn set_priorities(&self, id: u64, levels: Vec<u8>) {
        let hash = self.jobs.lock().ok().and_then(|mut jobs| {
            let job = jobs.get_mut(&id)?;
            job.priorities = levels.clone();
            job.hash.clone()
        });
        let Some(hash) = hash else {
            return;
        };
        if let Some(session) = self.session() {
            session.set_priorities(&hash, levels);
        }
    }

    /// Start a magnet, or a `.torrent` whose bytes are already read, without
    /// asking the user to choose files. Kept for links that arrive without the
    /// Add sheet: metadata lookup continues in the background and shows as
    /// [`State::Metadata`] until it finishes.
    pub fn start(&self, source: Source, dir: PathBuf, name: String) -> u64 {
        let _ = std::fs::create_dir_all(&dir);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let job = Job {
            name: name.clone(),
            hash: None,
            folder: dir.clone(),
            dropped: false,
            paused: false,
            ended: false,
            failed: self.startup_error.clone(),
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
            share: None,
            idle_secs: 0,
            last_tick: None,
            other_seeds: 0,
            share_end: None,
            asking: false,
            metered: false,
            manual: false,
            files: None,
            priorities: Vec::new(),
            offline_done: false,
            paused_by_choice: false,
            kept_done: 0,
            kept_total: 0,
        };
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(id, job);
        }
        let Some(session) = self.ensure_session() else {
            return id;
        };
        let jobs = self.jobs.clone();
        let handle = self.runtime.handle().clone();
        self.runtime.handle().spawn(async move {
            // Metadata from the swarm can take a while; .torrent files answer
            // at once. The same wait is used for both, like upstream's dialog.
            let meta = match session.metadata(&source, Duration::from_secs(120), None).await {
                Ok(meta) => meta,
                Err(why) => {
                    if let Ok(mut jobs) = jobs.lock()
                        && let Some(job) = jobs.get_mut(&id)
                    {
                        job.failed = Some(why.to_string());
                    }
                    return;
                }
            };
            {
                let mut jobs = jobs.lock().unwrap();
                let Some(job) = jobs.get_mut(&id) else {
                    return;
                };
                if job.dropped {
                    return;
                }
                job.name = meta.name.clone();
                job.hash = Some(meta.info_hash.clone());
                job.folder = meta.folder_in_with_subfolder(&dir, true);
            }
            add_meta(
                handle, session, jobs, id, meta, dir, true, None, false,
            );
        });
        id
    }

    /// What the list should show now. Never waits on librqbit's state lock:
    /// `seen` is the snapshot its watch thread keeps for interfaces.
    pub fn progress(&self, id: u64) -> Option<Progress> {
        let mut jobs = self.jobs.lock().ok()?;
        let job = jobs.get_mut(&id)?;
        let session = self.session();
        let name = job.name.clone();
        let known = job.hash.clone();
        let in_session = session
            .as_ref()
            .zip(known.as_deref())
            .is_some_and(|(session, hash)| session.has(hash));
        // Stopped or finished and not in the session (#2800): its row keeps
        // what the kept files say, not a zeroed session reading.
        if !in_session && (job.kept_total > 0 || job.offline_done) && job.failed.is_none() {
            return Some(Progress {
                state: if job.offline_done {
                    State::Done
                } else if job.paused || job.paused_by_choice {
                    State::Paused
                } else {
                    State::Running
                },
                name,
                hash: job.hash.clone(),
                done: job.kept_done,
                total: job.kept_total,
                uploaded: job.uploaded_total,
                ratio: job.ratio(),
                down_speed: 0.0,
                up_speed: 0.0,
                peers: 0,
                other_seeds: job.other_seeds,
                share_end: job.share_end,
                sharing: ShareNow::Off,
            });
        }
        let seen = match (&session, known.as_deref()) {
            (Some(session), Some(hash)) => session.seen(hash),
            _ => None,
        };
        if let Some(stats) = seen {
            let now = Instant::now();
            // Uploads restart at zero on resume; count every new byte.
            let new_bytes = stats.uploaded.saturating_sub(job.last_uploaded);
            job.uploaded_total = job.uploaded_total.saturating_add(new_bytes);
            job.last_uploaded = stats.uploaded;
            if stats.phase == Phase::Finished && job.finished.is_none() {
                job.finished = Some(now);
                job.idle_secs = 0;
                job.last_tick = Some(now);
                // Never asked yet (#2577): it waits, paused and not shared,
                // for the answer to "Keep sharing?".
                let need_ask = self.keep_sharing.load(Ordering::Relaxed)
                    && !self.shares_finished.load(Ordering::Relaxed)
                    && !job.manual
                    && !job.ended;
                if need_ask && !job.asking {
                    job.asking = true;
                    if let (Some(session), Some(hash)) =
                        (session.as_ref().cloned(), known.as_ref().cloned())
                    {
                        self.runtime.handle().spawn(async move {
                            let _ = session.pause(&hash).await;
                        });
                    }
                }
            } else if stats.phase == Phase::Paused
                && !job.paused
                && job.finished.is_none()
                && stats.total > 0
                && stats.done >= stats.total
            {
                // A finished torrent restored from the last run (paused in
                // the session): what its sharing does is decided now.
                job.finished = Some(now);
                job.idle_secs = 0;
                job.last_tick = Some(now);
                if job.manual || self.shares_finished.load(Ordering::Relaxed) {
                    let held = known.as_deref().is_some_and(|hash| {
                        self.metered_gate
                            .lock()
                            .map(|gate| gate.holds(hash))
                            .unwrap_or(false)
                    });
                    if held {
                        job.metered = true;
                    } else if let (Some(session), Some(hash)) =
                        (session.as_ref().cloned(), known.as_ref().cloned())
                    {
                        self.runtime.handle().spawn(async move {
                            let _ = session.resume(&hash).await;
                        });
                    }
                } else if self.keep_sharing.load(Ordering::Relaxed) {
                    job.asking = true;
                } else {
                    job.ended = true;
                }
            }
            if let Some(previous) = job.last_tick {
                let elapsed = now.duration_since(previous).as_secs();
                if new_bytes == 0 {
                    job.idle_secs = job.idle_secs.saturating_add(elapsed);
                } else {
                    job.idle_secs = 0;
                }
                job.last_tick = Some(now);
            }
            job.other_seeds = stats.other_seeds;
            job.last = Some(stats);
        }
        let stats = job.last.clone();
        let name = job.name.clone();
        let failed = job.failed.clone();
        let paused = job.paused;
        let ended = job.ended;
        let limits = *self.limits.lock().ok()?;
        if let Some(why) = failed {
            return Some(Progress {
                state: State::Failed(why),
                name,
                hash: job.hash.clone(),
                done: job.done(),
                total: job.total(),
                uploaded: job.uploaded_total,
                ratio: job.ratio(),
                down_speed: 0.0,
                up_speed: 0.0,
                peers: 0,
                other_seeds: job.other_seeds,
                share_end: job.share_end,
                sharing: ShareNow::Off,
            });
        }
        if job.hash.is_none() {
            return Some(Progress {
                state: State::Metadata,
                name,
                hash: None,
                done: 0,
                total: 0,
                uploaded: 0,
                ratio: 0.0,
                down_speed: 0.0,
                up_speed: 0.0,
                peers: 0,
                other_seeds: job.other_seeds,
                share_end: job.share_end,
                sharing: ShareNow::Off,
            });
        }
        let Some(stats) = stats else {
            let state = if job.offline_done || (job.ended && job.finished.is_some()) {
                State::Done
            } else if paused || job.paused_by_choice {
                State::Paused
            } else {
                State::Running
            };
            let done = if job.last.is_some() {
                job.done()
            } else {
                job.kept_done
            };
            let total = if job.last.is_some() {
                job.total()
            } else {
                job.kept_total
            };
            return Some(Progress {
                state,
                name,
                hash: job.hash.clone(),
                done,
                total,
                uploaded: job.uploaded_total,
                ratio: job.ratio(),
                down_speed: 0.0,
                up_speed: 0.0,
                peers: 0,
                other_seeds: job.other_seeds,
                share_end: job.share_end,
                sharing: ShareNow::Off,
            });
        };
        if ended {
            return Some(snapshot(job, name, State::Done, ShareNow::Off));
        }
        let state = if job.paused_by_choice {
            // A finished torrent given more files waits paused for Resume
            // (#2800), even while the session still reports its old state.
            State::Paused
        } else if (job.asking || job.metered)
            && matches!(stats.phase, Phase::Finished | Phase::Paused)
        {
            // Waiting for "Keep sharing?", or paused while the connection is
            // metered: finished, not moving, shown as complete (#2577).
            State::Done
        } else {
            match stats.phase {
            Phase::Error => State::Failed(
                stats
                    .error
                    .clone()
                    .unwrap_or_else(|| "The torrent stopped with an error".into()),
            ),
            Phase::Paused => {
                if paused {
                    State::Paused
                } else if job.finished.is_some() {
                    // Finished, and between a pause and a resume (metered
                    // connection, restored row): not an error.
                    State::Done
                } else {
                    State::Failed(
                        stats
                            .error
                            .clone()
                            .unwrap_or_else(|| "The torrent is stopped".into()),
                    )
                }
            }
            Phase::Finished => {
                let secs = job
                    .finished
                    .map(|at| at.elapsed().as_secs())
                    .unwrap_or(0);
                let reached = sharing_limit_reached(
                    job.share,
                    job.uploaded_total,
                    stats.done.max(1),
                    secs,
                    job.idle_secs,
                    stats.other_seeds,
                    limits,
                );
                if reached.is_some() {
                    job.ended = true;
                    if let Some(hash) = job.hash.as_deref() {
                        if let Ok(mut gate) = self.metered_gate.lock() {
                            gate.forget(hash);
                        }
                    }
                    let then = share_end(job.share);
                    if then != ShareEnd::Stop {
                        job.share_end = Some(then);
                    }
                    if let Some(session) = session {
                        let hash = job.hash.clone().unwrap();
                        let session = session.clone();
                        let delete_files = then == ShareEnd::RemoveWithFiles;
                        let remove = then != ShareEnd::Stop;
                        self.runtime.handle().spawn(async move {
                            if remove {
                                let _ = session.remove(&hash, delete_files).await;
                            } else {
                                let _ = session.pause(&hash).await;
                            }
                        });
                    }
                    State::Done
                } else {
                    State::Seeding
                }
            }
            _ if paused => State::Paused,
            _ => State::Running,
            }
        };
        let sharing = if job.paused_by_choice || job.ended || job.share_end.is_some() {
            ShareNow::Off
        } else if job.asking {
            ShareNow::Asking
        } else if job.metered {
            ShareNow::Metered
        } else if stats.phase == Phase::Finished {
            ShareNow::On {
                stops_at: job.share.map_or(limits.ratio, |s| s.limits().ratio),
            }
        } else {
            ShareNow::Off
        };
        Some(snapshot(job, name, state, sharing))
    }

    /// The selected torrent's peers, trackers, piece map and files, as last
    /// read. Upstream's watch thread only gathers these while somebody wants
    /// them; asking keeps them fresh without waiting on librqbit's state lock.
    pub fn swarm(&self, id: u64) -> Option<Swarm> {
        let (hash, uploaded, shared_secs, files, complete) = {
            let jobs = self.jobs.lock().ok()?;
            let job = jobs.get(&id)?;
            (
                job.hash.clone()?,
                job.uploaded_total,
                job.finished.map(|at| at.elapsed().as_secs()).unwrap_or(0),
                job.files.clone(),
                job.offline_done || job.finished.is_some(),
            )
        };
        let live = self
            .session()
            .filter(|session| session.has(&hash))
            .map(|session| session.seen_swarm(&hash));
        let mut swarm = match live {
            Some(swarm) if !swarm.files.is_empty() => swarm,
            // Finished and not in the session, or stopped (#2800): what the
            // kept .torrent and piece map say, as the session would. Also
            // while the watch thread hasn't filled the live snapshot yet.
            other => kept_details(&hash, complete, files.as_deref())
                .map(|(swarm, _)| swarm)
                .or(other)?,
        };
        // `job.files` is written synchronously by `choose_files`; the live
        // watch snapshot (200 ms thread) can still carry the previous choice
        // for a few ticks. Overlay the job's choice so the Files tab never
        // flips back to a stale selection after a click.
        with_job_choice(&mut swarm.files, files.as_deref());
        // Seen's stats restart at zero on resume; General shows what it sent in
        // every run, and how long it has shared, as the original window does.
        swarm.uploaded = uploaded;
        swarm.shared_secs = shared_secs;
        Some(swarm)
    }

    /// The piece size the session read from the torrent, for the Pieces tab's
    /// summary. Zero until librqbit has opened the torrent.
    pub fn piece_length(&self, id: u64) -> u32 {
        let (hash, files, complete) = {
            let jobs = self.jobs.lock().ok();
            let Some(job) = jobs.as_ref().and_then(|jobs| jobs.get(&id)) else {
                return 0;
            };
            let Some(hash) = job.hash.clone() else {
                return 0;
            };
            (
                hash,
                job.files.clone(),
                job.offline_done || job.finished.is_some(),
            )
        };
        self.session()
            .filter(|session| session.has(&hash))
            .and_then(|session| session.seen_files(&hash))
            .map(|(_, _, piece)| piece)
            .or_else(|| kept_details(&hash, complete, files.as_deref()).map(|(_, piece)| piece))
            .unwrap_or(0)
    }

    /// Stop sharing. The partial files stay on disk and the torrent resumes
    /// from librqbit's saved state.
    pub fn stop(&self, id: u64) {
        let hash = {
            let Ok(mut jobs) = self.jobs.lock() else {
                return;
            };
            let Some(job) = jobs.get_mut(&id) else {
                return;
            };
            job.paused = true;
            job.asking = false;
            job.metered = false;
            job.hash.clone()
        };
        if let (Some(session), Some(hash)) = (self.session(), hash) {
            self.runtime.handle().spawn(async move {
                let _ = session.pause(&hash).await;
            });
        }
    }

    /// Resume a torrent the user paused. A magnet still fetching metadata
    /// keeps going on its own; there is nothing to resume yet.
    pub fn resume(&self, id: u64) {
        let Some((hash, folder, files, priorities)) = self.jobs.lock().ok().and_then(|mut jobs| {
            let job = jobs.get_mut(&id)?;
            job.paused = false;
            job.ended = false;
            job.offline_done = false;
            job.paused_by_choice = false;
            job.asking = false;
            job.metered = false;
            // A finished torrent started by hand goes on sharing without
            // asking (#2577).
            if job.finished.is_some() {
                job.manual = true;
            }
            if job.failed.is_some() && job.hash.is_some() {
                job.failed = None;
            }
            Some((
                job.hash.clone()?,
                job.folder.clone(),
                job.files.clone(),
                job.priorities.clone(),
            ))
        }) else {
            return;
        };
        let Some(session) = self.ensure_session() else {
            let why = self
                .start_error()
                .unwrap_or_else(|| crate::i18n::t("the torrent isn't running").to_owned());
            if let Ok(mut jobs) = self.jobs.lock()
                && let Some(job) = jobs.get_mut(&id)
            {
                job.failed = Some(why);
            }
            return;
        };
        session.set_priorities(&hash, priorities);
        if session.has(&hash) {
            self.runtime.handle().spawn(async move {
                let _ = session.resume(&hash).await;
            });
            return;
        }
        // The session let it go (finished and not shared, stopped, or the
        // engine stopped while idle): add it again from its kept .torrent,
        // with the chosen files and its pieces kept (#2800).
        let Some(bytes) = kept_torrent(&hash) else {
            if let Ok(mut jobs) = self.jobs.lock()
                && let Some(job) = jobs.get_mut(&id)
            {
                job.failed = Some(crate::i18n::t("no data folder").to_owned());
            }
            return;
        };
        let jobs = self.jobs.clone();
        self.runtime.handle().spawn(async move {
            if let Err(why) = session
                .add(&bytes, &folder, files, Vec::new(), false)
                .await
            {
                if let Ok(mut jobs) = jobs.lock()
                    && let Some(job) = jobs.get_mut(&id)
                {
                    job.failed = Some(why.to_string());
                }
            }
        });
    }

    /// The hash of a job, when one is known.
    fn hash_of(&self, id: u64) -> Option<String> {
        self.jobs
            .lock()
            .ok()
            .and_then(|jobs| jobs.get(&id).and_then(|job| job.hash.clone()))
    }

    /// Replace a torrent's tracker `from` with `to` (#3073), or take it away
    /// when `to` is empty: kept in its `.torrent`, and a running session's copy
    /// is added again so the change holds at once. `Ok` is false when removed.
    pub fn edit_trackers(&self, id: u64, from: &str, to: &[String]) -> Result<bool, String> {
        let hash = self
            .hash_of(id)
            .ok_or_else(|| crate::i18n::t("the torrent isn't running").to_owned())?;
        let bytes =
            kept_torrent(&hash).ok_or_else(|| crate::i18n::t("no data folder").to_owned())?;
        let with = mdm_torrent::trackers::edit(&bytes, from, to)
            .ok_or_else(|| crate::i18n::t("the torrent doesn't have this tracker").to_owned())?;
        if with != bytes {
            let path = kept_torrent_path(&hash);
            let tmp = path.with_extension("torrent.tmp");
            std::fs::write(&tmp, &with).map_err(|why| why.to_string())?;
            std::fs::rename(&tmp, &path).map_err(|why| why.to_string())?;
            if let Some(session) = self.session().filter(|session| session.has(&hash)) {
                let target = hash.clone();
                self.runtime.handle().spawn(async move {
                    let _ = session.readd(&target, &with, false).await;
                });
            }
        }
        Ok(!to.is_empty())
    }

    /// Give a torrent in the list the trackers `list` brings (#2816, #3073).
    pub fn add_trackers_to(&self, id: u64, list: &[String]) -> Result<usize, String> {
        let hash = self
            .hash_of(id)
            .ok_or_else(|| crate::i18n::t("the torrent isn't running").to_owned())?;
        self.add_trackers(&hash, list)
    }

    /// Ask the torrent to talk to `peers` at once (#3071): they are remembered
    /// for the session and the torrent is added again with its pieces kept.
    pub fn add_peers(&self, id: u64, peers: Vec<SocketAddr>) -> Result<(), String> {
        let not_running = || crate::i18n::t("the torrent isn't running").to_owned();
        let hash = self.hash_of(id).ok_or_else(not_running)?;
        let bytes = kept_torrent(&hash).ok_or_else(|| crate::i18n::t("no data folder").to_owned())?;
        let session = self
            .session()
            .filter(|session| session.has(&hash))
            .ok_or_else(not_running)?;
        self.runtime.handle().spawn(async move {
            let _ = session.add_peers(&hash, &bytes, &peers).await;
        });
        Ok(())
    }

    /// Ban `ip` from now on (#3071): `all` is every banned address held in the
    /// running session at once, and every torrent talking to `ip` lets it go.
    pub fn ban_peer(&self, ip: IpAddr, all: Vec<IpAddr>) {
        if let Ok(mut list) = self.banned.lock() {
            *list = all.clone();
        }
        let Some(session) = self.session() else {
            return;
        };
        session.set_banned(&all);
        for hash in session.hashes() {
            let talking = session.peers(&hash).iter().any(|peer| {
                peer.addr
                    .parse::<SocketAddr>()
                    .is_ok_and(|address| address.ip() == ip)
            });
            if talking && let Some(bytes) = kept_torrent(&hash) {
                let session = session.clone();
                self.runtime.handle().spawn(async move {
                    let _ = session.readd(&hash, &bytes, false).await;
                });
            }
        }
    }

    /// A torrent's own share limits (#2738): None puts it back on Torrent
    /// settings' for all torrents.
    pub fn set_share_limits(&self, id: u64, share: Option<OwnShare>) {
        if let Ok(mut jobs) = self.jobs.lock()
            && let Some(job) = jobs.get_mut(&id)
        {
            job.share = share;
        }
    }

    /// Forget the job without touching the session: a torrent a share limit
    /// already took out of it (#2738).
    pub fn forget(&self, id: u64) {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(&id);
        }
    }

    /// Why work started out of sight failed (a rename inside a torrent),
    /// taken once for a notification (#3069).
    pub fn take_notices(&self) -> Vec<String> {
        self.notices
            .lock()
            .map(|mut list| std::mem::take(&mut *list))
            .unwrap_or_default()
    }

    /// Whether `name` can rename part `depth` of file `index`'s path, and
    /// whether it moves anything (`false`: the same name; #3069). The dialog
    /// asks as the name is typed, so a refused name greys OK.
    pub fn check_rename(&self, id: u64, index: usize, depth: usize, name: &str) -> Result<bool, String> {
        let (hash, _) = self.job_hash_folder(id)?;
        let bytes = kept_torrent(&hash).ok_or_else(|| crate::i18n::t("no data folder").to_owned())?;
        let session_dir = crate::store::data_dir().join("torrent").join("session");
        mdm_torrent::rename_plugin::load_into_memory(&session_dir);
        let files = mdm_torrent::files_from_bytes(&bytes)
            .map_err(|why| why.to_string())?;
        let plan = mdm_torrent::rename_plugin::plan(&files, index, depth, name)
            .map_err(|why| plan_error(&why))?;
        Ok(!plan.moved.is_empty())
    }

    /// Rename a file or folder inside a torrent (#3069): on the disk too, the
    /// torrent taken out of the session for a moment so its files are closed,
    /// then back at the new paths with every piece kept. `depth` 0 is the top
    /// part of the file's path; `Ok(false)` is the same name, nothing done.
    pub fn rename_inside(
        &self,
        id: u64,
        index: usize,
        depth: usize,
        name: &str,
    ) -> Result<bool, String> {
        let (hash, folder) = self.job_hash_folder(id)?;
        let bytes = kept_torrent(&hash).ok_or_else(|| crate::i18n::t("no data folder").to_owned())?;
        let session_dir = crate::store::data_dir().join("torrent").join("session");
        mdm_torrent::rename_plugin::load_into_memory(&session_dir);
        let files = mdm_torrent::files_from_bytes(&bytes).map_err(|why| why.to_string())?;
        let plan = mdm_torrent::rename_plugin::plan(&files, index, depth, name)
            .map_err(|why| plan_error(&why))?;
        if plan.moved.is_empty() {
            return Ok(false);
        }
        let original = mdm_torrent::rename_plugin::original_files(&bytes);
        let session = self.session().filter(|session| session.has(&hash));
        let notices = self.notices.clone();
        self.runtime.handle().spawn(async move {
            let fail = |why: String| {
                if let Ok(mut list) = notices.lock() {
                    list.push(why);
                }
            };
            let detached = match &session {
                Some(session) => match session.detach_for_a_moment(&hash).await {
                    Ok(detached) => detached,
                    Err(why) => {
                        fail(why.to_string());
                        return;
                    }
                },
                None => None,
            };
            let from = folder.join(&plan.from);
            let to = folder.join(&plan.to);
            if let Err(why) = rename_on_disk(&from, &to) {
                if let (Some(session), Some(detached)) = (&session, detached) {
                    let _ = session.attach(&hash, &bytes, &folder, None, Some(detached)).await;
                }
                fail(why);
                return;
            }
            if let Err(why) = mdm_torrent::rename_plugin::set_renamed_files(
                &session_dir,
                &hash,
                &plan.moved,
                &original,
            ) {
                undo_disk(&from, &to);
                if let (Some(session), Some(detached)) = (&session, detached) {
                    let _ = session.attach(&hash, &bytes, &folder, None, Some(detached)).await;
                }
                fail(why.to_string());
                return;
            }
            if let Some(session) = &session
                && let Err(why) = session
                    .attach(&hash, &bytes, &folder, None, detached)
                    .await
            {
                session.forget_moment(&hash);
                fail(why.to_string());
            }
        });
        Ok(true)
    }

    /// A job's hash and folder, or why it can't be renamed.
    fn job_hash_folder(&self, id: u64) -> Result<(String, PathBuf), String> {
        let jobs = self.jobs.lock().map_err(|_| crate::i18n::t("the torrent isn't running").to_owned())?;
        let job = jobs.get(&id).ok_or_else(|| crate::i18n::t("the torrent isn't running").to_owned())?;
        match &job.hash {
            Some(hash) => Ok((hash.clone(), job.folder.clone())),
            None => Err(crate::i18n::t("the torrent isn't running").to_owned()),
        }
    }

    /// Forget the job. `delete_files` also removes what the torrent wrote.
    pub fn remove(&self, id: u64, delete_files: bool) {
        let job = {
            let Ok(mut jobs) = self.jobs.lock() else {
                return;
            };
            jobs.remove(&id)
        };
        let Some(job) = job else {
            return;
        };
        let Some(hash) = job.hash else {
            return;
        };
        if let Ok(mut gate) = self.metered_gate.lock() {
            gate.forget(&hash);
        }
        // Do it while the row is being removed, not on a background task
        // racing a quick re-add of the same torrent: otherwise the old
        // handle stays managed, add returns AlreadyManaged and keeps its old
        // ticked files. When the session was stopped while idle there is no
        // live handle, so clear librqbit's saved session files too.
        if let Some(session) = self.session() {
            let _ = self.runtime.block_on(session.remove(&hash, delete_files));
        }
        forget_saved_session(&hash);
    }

    /// Drop saved session torrents whose rows are no longer in the list
    /// (#2800 regression): an earlier removal while the engine was idle left
    /// them in `session.json`, ready to hijack the next Add of the same hash.
    pub fn retain_torrents(&self, keep: &HashSet<String>) {
        let session = self.session();
        for hash in saved_session_hashes_in(&session_dir()) {
            if keep.contains(&hash) {
                continue;
            }
            if let Some(session) = &session {
                let _ = self.runtime.block_on(session.remove(&hash, false));
            }
            forget_saved_session(&hash);
        }
    }

}

/// Add already-parsed metadata to the session. Shared by the Add sheet (which
/// keeps the answer from its lookup) and by the plain magnet path.
fn add_meta(
    handle: tokio::runtime::Handle,
    session: Arc<mdm_torrent::Torrents>,
    jobs: Arc<Mutex<HashMap<u64, Job>>>,
    id: u64,
    meta: Meta,
    dir: PathBuf,
    create_subfolder: bool,
    files: Option<Vec<usize>>,
    paused: bool,
) {
    handle.spawn(async move {
        // Upstream's own Meta chooses the folder: a multi-file torrent gets a
        // folder of its own (unless the sheet unticked that), a single file
        // lands directly in `dir`. Internal paths are always kept.
        let dest = meta.folder_in_with_subfolder(&dir, create_subfolder);
        let _ = std::fs::create_dir_all(&dest);
        if let Ok(mut jobs) = jobs.lock()
            && let Some(job) = jobs.get_mut(&id)
        {
            job.folder = dest.clone();
        }
        match session
            .add(&meta.torrent, &dest, files, meta.peers.clone(), paused)
            .await
        {
            Ok(got) => {
                let stopped = jobs
                    .lock()
                    .ok()
                    .is_some_and(|jobs| jobs.get(&id).is_some_and(|job| job.paused || job.dropped));
                if let Ok(mut jobs) = jobs.lock()
                    && let Some(job) = jobs.get_mut(&id)
                {
                    job.hash = Some(got.clone());
                }
                if stopped {
                    let _ = session.pause(&got).await;
                }
            }
            Err(why) => {
                if let Ok(mut jobs) = jobs.lock()
                    && let Some(job) = jobs.get_mut(&id)
                {
                    job.failed = Some(why.to_string());
                }
            }
        }
    });
}

impl Job {
    fn done(&self) -> u64 {
        self.last.as_ref().map_or(0, |s| s.done)
    }
    fn total(&self) -> u64 {
        self.last.as_ref().map_or(0, |s| s.total)
    }
    fn ratio(&self) -> f64 {
        let done = self.done();
        if done == 0 {
            0.0
        } else {
            self.uploaded_total as f64 / done as f64
        }
    }
}

fn snapshot(job: &Job, name: String, state: State, sharing: ShareNow) -> Progress {
    let stats = job.last.as_ref();
    Progress {
        state,
        name,
        hash: job.hash.clone(),
        done: job.done(),
        total: job.total(),
        uploaded: job.uploaded_total,
        ratio: job.ratio(),
        down_speed: stats.map_or(0.0, |s| s.down_speed),
        up_speed: stats.map_or(0.0, |s| s.up_speed),
        peers: stats.map_or(0, |s| s.peers_live),
        other_seeds: job.other_seeds,
        share_end: job.share_end,
        sharing,
    }
}

/// The blocklist, converted once a week from the address Options → Torrent
/// settings gives: the file handed to librqbit, or None when there is none.
fn blocklist_file(address: &str, runtime: &tokio::runtime::Runtime) -> Option<std::path::PathBuf> {
    let address = address.trim();
    if address.is_empty() {
        return None;
    }
    let dir = crate::store::data_dir().join("torrent");
    let path = dir.join("blocklist.p2p");
    let fresh = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age.as_secs() < 7 * 86_400);
    if fresh {
        return Some(path);
    }
    let bytes = runtime.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(90))
            .build()
            .ok()?;
        let answer = client.get(address).send().await.ok()?;
        Some(answer.bytes().await.ok()?.to_vec())
    })?;
    let converted = mdm_torrent::blocklist::convert(&bytes)?;
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, converted.text).ok()?;
    Some(path)
}

fn upload_limit(settings: &Settings) -> Option<u64> {
    settings
        .torrent_upload_on
        .then(|| u64::from(settings.torrent_upload_kb.max(1)) * 1024)
}

/// Overlay the job's synchronously stored file choice on a swarm snapshot.
/// `None` means every file is chosen; `Some(list)` lists chosen file indexes.
fn with_job_choice(files: &mut [SwarmFile], chosen: Option<&[usize]>) {
    match chosen {
        Some(list) => {
            for file in files {
                file.chosen = list.contains(&file.index);
            }
        }
        None => {
            for file in files {
                file.chosen = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder of this test run, removed by the test that made it.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-gpui-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// #2577: the General tab's Sharing row and the list's status say what a
    /// finished torrent's sharing is doing, or what it will do before the
    /// question is answered.
    #[test]
    fn sharing_text_and_row_say_what_sharing_does() {
        assert_eq!(ShareNow::Off.text(), None);
        assert_eq!(ShareNow::Asking.text(), None);
        assert_eq!(ShareNow::On { stops_at: None }.text().as_deref(), Some("Sharing"));
        assert!(ShareNow::On { stops_at: Some(1.0) }
            .text()
            .unwrap()
            .contains("1.00"));
        assert!(ShareNow::Metered
            .text()
            .unwrap()
            .contains("metered"));
        assert!(ShareNow::On { stops_at: None }.stoppable());
        assert!(ShareNow::Metered.stoppable());
        assert!(!ShareNow::Asking.stoppable());

        assert_eq!(
            sharing_row(ShareNow::Asking, true, false, false, Some(1.0)),
            crate::i18n::t("Waiting for your answer")
        );
        assert_eq!(
            sharing_row(ShareNow::Off, true, true, true, Some(1.0)),
            crate::i18n::t("Not sharing")
        );
        assert_eq!(
            sharing_row(ShareNow::Off, false, false, false, Some(1.0)),
            crate::i18n::t("You are asked when the download finishes")
        );
        assert_eq!(
            sharing_row(ShareNow::Off, false, false, true, None),
            crate::i18n::t("Stops when the download finishes")
        );
        assert_eq!(
            sharing_row(ShareNow::Off, false, true, true, None),
            crate::i18n::t("Goes on after the download finishes")
        );
        assert_eq!(
            sharing_row(ShareNow::On { stops_at: None }, true, true, true, None),
            crate::i18n::t("Sharing")
        );
    }

    /// #2813: the kept `.torrent` copied where the user chose, whole even when
    /// the kept file is the target itself.
    #[test]
    fn saving_a_torrent_file_copies_the_kept_one() {
        let dir = scratch("save-torrent");
        let kept = dir.join("kept.torrent");
        std::fs::write(&kept, b"d4:infod4:name1:aee").unwrap();
        let to = dir.join("chosen.torrent");
        copy_kept(&kept, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"d4:infod4:name1:aee");
        // The kept file chosen as the target stays whole.
        copy_kept(&kept, &kept).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"d4:infod4:name1:aee");
        // A folder that isn't there: an error to show, nothing made.
        let gone = dir.join("no-such-folder").join("x.torrent");
        assert!(copy_kept(&kept, &gone).is_err());
        assert!(!gone.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #2813: one plain file name ending in `.torrent`, named after the torrent.
    #[test]
    fn a_suggested_torrent_file_name_ends_in_torrent() {
        assert_eq!(torrent_file_name("Ubuntu 24.04"), "Ubuntu 24.04.torrent");
        assert_eq!(torrent_file_name("already.torrent"), "already.torrent");
        assert_eq!(torrent_file_name("a/b:c"), "a_b_c.torrent");
        assert_eq!(torrent_file_name("   "), "download.torrent");
    }

    /// #2828: a folder MDM may write to is made when missing, a probe file
    /// proves it and is taken away; one it may not says why.
    #[test]
    fn a_folder_is_probed_before_a_torrent_goes_there() {
        let dir = scratch("write-check");
        let missing = dir.join("made-now");
        assert!(can_write(&missing).is_ok());
        assert!(missing.is_dir(), "the folder is made");
        assert!(!missing.join(".mdm-write-test").exists(), "no probe left");
        // A path under a file can't be a folder: the system's reason comes back.
        let file = dir.join("file");
        std::fs::write(&file, b"x").unwrap();
        assert!(can_write(&file.join("sub")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #2816: a magnet's own trackers are what an added-again torrent offers.
    #[test]
    fn a_magnets_trackers_are_what_it_offers() {
        let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567\
                      &tr=udp%3A%2F%2Ftracker.example%3A80";
        assert_eq!(
            offered_trackers(magnet, None),
            vec!["udp://tracker.example:80".to_owned()]
        );
        assert!(offered_trackers("https://example.com/x.torrent", None).is_empty());
    }

    #[test]
    fn a_socks5_manual_proxy_is_used_for_torrents() {
        let mut proxy = ProxySettings::default();
        assert_eq!(torrent_proxy(&proxy), None);
        proxy.mode = ProxyMode::Manual;
        proxy.url = "http://127.0.0.1:6152".into();
        assert_eq!(torrent_proxy(&proxy), None, "HTTP peers would bypass UDP");
        proxy.url = "socks5://127.0.0.1:1080".into();
        assert!(torrent_proxy(&proxy)
            .unwrap_or_default()
            .starts_with("socks5://127.0.0.1:1080"));
    }

    /// #3071/#3073: trackers, peers and banned addresses as upstream reads them.
    #[test]
    fn tracker_peer_and_banned_lines_are_checked() {
        assert_eq!(
            parse_tracker_lines("udp://tracker.example.org:6969/announce\n\nhttps://t.test/a")
                .unwrap(),
            vec![
                "udp://tracker.example.org:6969/announce".to_owned(),
                "https://t.test/a".to_owned()
            ]
        );
        assert!(parse_tracker_lines("not a url").is_err());
        assert!(parse_tracker_lines("http://127.0.0.1:80/announce").is_err());
        assert!(parse_tracker_lines("http://192.168.1.5/announce").is_err());
        assert_eq!(
            parse_peer_lines("203.0.113.5:6881\n[2001:db8::5]:6881\n203.0.113.5:6881").unwrap(),
            vec![
                "203.0.113.5:6881".parse::<SocketAddr>().unwrap(),
                "[2001:db8::5]:6881".parse::<SocketAddr>().unwrap()
            ]
        );
        assert!(parse_peer_lines("203.0.113.5").is_err());
        assert!(parse_peer_lines("203.0.113.5:0").is_err());
        assert_eq!(
            parse_banned_lines("203.0.113.9\n203.0.113.10:6881\n\n203.0.113.9").unwrap(),
            vec!["203.0.113.9".to_owned(), "203.0.113.10".to_owned()]
        );
        assert!(parse_banned_lines("not-an-ip").is_err());
        assert_eq!(ratio_hundredths("1.50"), Some(150));
        assert_eq!(ratio_hundredths("0,75"), Some(75));
        assert_eq!(ratio_hundredths("0"), None);
        assert_eq!(ratio_hundredths("x"), None);
    }

    /// #2738/#2746: a torrent's own limits come first, and a finished
    /// torrent stops when other seeds share it.
    #[test]
    fn own_share_limits_come_first_and_other_seeds_stop_it() {
        let global = SharingLimits {
            ratio: Some(1.0),
            secs: None,
            idle_secs: None,
            seeds: Some(2),
            stop_when_done: false,
        };
        assert_eq!(
            sharing_limit_reached(None, 0, 100, 0, 0, 2, global),
            Some(Reached::Seeds(2))
        );
        assert_eq!(
            sharing_limit_reached(None, 0, 100, 0, 0, 1, global),
            None
        );
        assert_eq!(
            sharing_limit_reached(None, 100, 100, 0, 0, 0, global),
            Some(Reached::Ratio(1.0))
        );
        // Its own limits replace the global ones, seeds included.
        let own = OwnShare {
            ratio: None,
            minutes: Some(30),
            idle_minutes: Some(10),
            then: ShareEnd::Remove,
        };
        assert_eq!(
            sharing_limit_reached(Some(own), 500, 100, 0, 0, 9, global),
            None
        );
        assert_eq!(
            sharing_limit_reached(Some(own), 0, 100, 1800, 0, 0, global),
            Some(Reached::Time(1800))
        );
        assert_eq!(
            sharing_limit_reached(Some(own), 0, 100, 10, 600, 0, global),
            Some(Reached::Idle(600))
        );
        assert_eq!(share_end(Some(own)), ShareEnd::Remove);
        assert_eq!(share_end(None), ShareEnd::Stop);
        // Saved and read back as the original writes it.
        let text = serde_json::to_string(&own).unwrap();
        assert!(text.contains("\"Remove\""), "{text}");
        assert_eq!(serde_json::from_str::<OwnShare>(&text).unwrap(), own);
    }

    #[test]
    fn sharing_limits_stop_at_ratio_or_time() {
        let limits = SharingLimits {
            ratio: Some(2.0),
            secs: Some(60),
            ..Default::default()
        };
        assert!(!limits.reached(100, 100, 10));
        assert!(limits.reached(200, 100, 10), "ratio reached");
        assert!(!limits.reached(10, 0, 10), "nothing done yet");
        assert!(limits.reached(10, 100, 60), "time reached");
        assert!(!SharingLimits::default().reached(u64::MAX, 100, u64::MAX));
        let off = SharingLimits {
            stop_when_done: true,
            ..Default::default()
        };
        assert!(off.reached(0, 100, 0), "sharing off: stops once finished");
    }

    #[test]
    fn magnet_links_are_recognised_by_the_engine() {
        assert!(Source::magnet("magnet:?xt=urn:btih:abc").is_some());
        assert!(Source::magnet("  MAGNET:?xt=urn:btih:abc ").is_some());
        assert!(Source::magnet("https://example.com/file.torrent").is_none());
    }

    #[test]
    fn ticked_files_become_the_engines_only_files() {
        let files = vec![
            FileEntry {
                path: "a.bin".into(),
                size: 1,
                padding: false,
            },
            FileEntry {
                path: "pad".into(),
                size: 1,
                padding: true,
            },
            FileEntry {
                path: "b.bin".into(),
                size: 2,
                padding: false,
            },
        ];
        assert_eq!(
            chosen_files(&files, &[true, false, true]),
            None,
            "everything ticked means all files, like upstream"
        );
        assert_eq!(chosen_files(&files, &[true, false, false]), Some(vec![0]));
        assert_eq!(chosen_files(&files, &[false, true, true]), Some(vec![2]));
        assert_eq!(chosen_files(&files, &[false, false, false]), Some(vec![]));
    }

    /// #2908/#3069: several files at one priority (picked rows or a folder's
    /// files), and the files a folder holds.
    #[test]
    fn several_files_take_one_priority_and_a_folder_lists_its_files() {
        use FilePriority::{High, Maximum, Normal};
        assert_eq!(
            levels_with_many(&[0, 1, 2, 0, 1], &[0, 3], Maximum),
            vec![2, 1, 2, 2, 1]
        );
        assert_eq!(levels_with_many(&[2, 2, 1], &[0, 1, 2], Normal), Vec::<u8>::new());
        assert_eq!(levels_with_many(&[], &[2, 4], High), vec![0, 0, 1, 0, 1]);
        let files: Vec<(usize, String)> = vec![
            (0, "Set/a.mkv".into()),
            (1, "Set/Sub/b.mkv".into()),
            (2, "Set/Sub c.mkv".into()),
            (3, "Other.mkv".into()),
        ];
        assert_eq!(files_in_folder(&files, "Set"), vec![0, 1, 2]);
        assert_eq!(files_in_folder(&files, "Set/Sub"), vec![1]);
        assert_eq!(files_in_folder(&files, "Set/Su"), Vec::<usize>::new());
        assert_eq!(files_in_folder(&files, ""), vec![0, 1, 2, 3]);
    }

    /// #2738: each file's level by its index, unchanged files read as Normal,
    /// and the trailing Normal levels never saved.
    #[test]
    fn a_files_priority_is_its_level() {
        assert_eq!(level_at(&[], 0), FilePriority::Normal);
        assert_eq!(level_at(&[2], 0), FilePriority::Maximum);
        assert_eq!(level_at(&[2], 3), FilePriority::Normal, "past the end");
        assert_eq!(level_at(&[1, 0, 2], 2), FilePriority::Maximum);
        // Set one file; the rest stay as they were.
        assert_eq!(
            levels_with(&[], 2, FilePriority::High),
            vec![0, 0, 1],
            "the gap in between is Normal"
        );
        assert_eq!(
            levels_with(&[2, 0, 1], 1, FilePriority::Maximum),
            vec![2, 2, 1]
        );
        // Back to Normal: the level goes, and so do the Normal ones after it.
        assert_eq!(levels_with(&[2, 2, 1], 1, FilePriority::Normal), vec![2, 0, 1]);
        assert_eq!(levels_with(&[2, 2, 1], 2, FilePriority::Normal), vec![2, 2]);
        assert_eq!(levels_with(&[], 5, FilePriority::Normal), Vec::<u8>::new());
        // Skip has no level: a skipped file stays Normal here, `chosen` says so.
        assert_eq!(
            levels_with(&[2], 0, FilePriority::Skip),
            Vec::<u8>::new(),
            "Skip is the unticked box, not a level"
        );
        // A whole torrent at one priority: every file, then only the ticked.
        assert_eq!(
            levels_from(3, &[true, true, true], FilePriority::Maximum),
            vec![2, 2, 2]
        );
        assert_eq!(
            levels_from(3, &[true, false, false], FilePriority::High),
            vec![1],
            "the unticked ones and the trailing Normals are left out"
        );
    }

    /// #2800 regression: the kept .torrent lives inside librqbit's session
    /// folder, and a deleted row's saved session entry and files go too.
    #[test]
    fn kept_torrent_is_in_the_session_folder_and_forget_removes_only_that_hash() {
        let path = kept_torrent_path("ABC123");
        assert!(
            path.ends_with("torrent/session/abc123.torrent"),
            "got {}",
            path.display()
        );

        let dir = std::env::temp_dir().join(format!(
            "mdm-kept-torrent-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let keep = "1111111111111111111111111111111111111111";
        let gone = "2222222222222222222222222222222222222222";
        let db = serde_json::json!({
            "torrents": {
                "0": { "info_hash": keep, "only_files": [0, 1] },
                "1": { "info_hash": gone.to_ascii_uppercase(), "only_files": [0, 2] }
            },
            "listen_port": 1234
        });
        std::fs::write(dir.join("session.json"), serde_json::to_vec(&db).unwrap()).unwrap();
        std::fs::write(dir.join(format!("{gone}.torrent")), b"t").unwrap();
        std::fs::write(dir.join(format!("{gone}.bitv")), b"b").unwrap();
        std::fs::write(dir.join(format!("{keep}.torrent")), b"t").unwrap();

        assert_eq!(
            saved_session_hashes_in(&dir),
            vec![keep.to_owned(), gone.to_owned()]
        );
        forget_saved_at(&dir, gone);

        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("session.json")).unwrap()).unwrap();
        let torrents = saved["torrents"].as_object().unwrap();
        assert_eq!(torrents.len(), 1);
        assert_eq!(torrents["0"]["info_hash"], keep);
        assert_eq!(saved["listen_port"], 1234);
        assert!(!dir.join(format!("{gone}.torrent")).exists());
        assert!(!dir.join(format!("{gone}.bitv")).exists());
        assert!(dir.join(format!("{keep}.torrent")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// A stale watch snapshot must not overwrite the job's latest choice on
    /// the Files tab: `choose_files` writes `job.files` at once while the
    /// watch thread can still return the previous `chosen` flags.
    #[test]
    fn job_choice_overrides_stale_swarm_snapshot_flags() {
        let file = |index: usize, chosen: bool| SwarmFile {
            index,
            path: format!("f{index}"),
            size: 1,
            done: 0,
            chosen,
        };
        let mut files = vec![file(0, true), file(1, true), file(2, true)];
        with_job_choice(&mut files, Some(&[0, 2]));
        assert_eq!(
            files.iter().map(|f| f.chosen).collect::<Vec<_>>(),
            vec![true, false, true]
        );
        // Unticking everything is a real state too.
        with_job_choice(&mut files, Some(&[]));
        assert!(files.iter().all(|f| !f.chosen));
        // None means all chosen.
        with_job_choice(&mut files, None);
        assert!(files.iter().all(|f| f.chosen));
    }

}
