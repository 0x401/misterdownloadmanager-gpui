//! MDM's own statistics record (#2434, #3055): one line for each download
//! that finished, failed or was removed before it finished, in
//! `statistics.jsonl` in MDM's data folder. The Statistics page reads it, so
//! its history stays after downloads leave the list. It never leaves the
//! computer: nothing here sends anything anywhere.
//!
//! A line is one JSON object (`{"at":…,"outcome":"finished",…}`), written
//! whole at the end of the file. A line that can't be read (cut short by a
//! crash, edited by hand) is skipped and counted; the lines around it still
//! count.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::i18n::{fmt, t};
use crate::task::{Category, Status, Task};

/// The record's file name, in MDM's data folder.
pub const FILE: &str = "statistics.jsonl";

/// How a download's run ended, as the record keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Finished,
    Failed,
    /// Removed from the list before it finished, with something downloaded.
    Cancelled,
}

/// What kind of download it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    File,
    Video,
    Torrent,
    Ftp,
    Gallery,
}

impl Kind {
    /// Every kind, in the page's order.
    pub const ALL: [Kind; 5] = [
        Kind::File,
        Kind::Video,
        Kind::Torrent,
        Kind::Ftp,
        Kind::Gallery,
    ];

    /// Its name in the page.
    pub fn label(self) -> &'static str {
        match self {
            Kind::File => t("Files"),
            Kind::Video => t("Videos"),
            Kind::Torrent => t("Torrents"),
            Kind::Ftp => t("FTP"),
            Kind::Gallery => t("Galleries"),
        }
    }
}

/// One line of the record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// When it ended, Unix seconds.
    pub at: i64,
    pub outcome: Outcome,
    /// Bytes downloaded: a finished download's size, else what it had.
    #[serde(default)]
    pub bytes: u64,
    /// Its active downloading time, milliseconds: only while it received
    /// data. None when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_ms: Option<u64>,
    /// Its server's host name only, never its address; empty for a torrent
    /// and for a download from a private browser window.
    #[serde(default)]
    pub host: String,
    /// Its category's key.
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub kind: Kind,
    /// Why it failed, as a short key ([`reason_of`]): `http-404`, `network`,
    /// `disk` …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Entry {
    /// The line for `task`, which just ended as `outcome` at `at` (Unix
    /// seconds). Its failure's key comes from the row's error message when it
    /// failed.
    pub fn of(task: &Task, outcome: Outcome, at: i64) -> Entry {
        let kind = if task.torrent_hash.is_some() || task.torrent_id.is_some() {
            Kind::Torrent
        } else if task.video_id.is_some() || task.is_video_group() {
            Kind::Video
        } else if task.gallery_id.is_some() {
            Kind::Gallery
        } else if url::Url::parse(&task.source).is_ok_and(|url| mdm_engine::ftp::is_ftp(&url)) {
            Kind::Ftp
        } else {
            Kind::File
        };
        let host = if kind == Kind::Torrent || task.private {
            String::new()
        } else {
            url::Url::parse(&task.source)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .map(|h| {
                    let h = h.strip_prefix("www.").unwrap_or(&h).to_owned();
                    h.to_ascii_lowercase()
                })
                .unwrap_or_default()
        };
        let bytes = match outcome {
            Outcome::Finished => task.size.unwrap_or(task.done).max(task.done),
            _ => task.done,
        };
        Entry {
            at,
            outcome,
            bytes,
            active_ms: (task.active_ms > 0).then_some(task.active_ms),
            host,
            category: task.category.key().to_owned(),
            kind,
            reason: (outcome == Outcome::Failed)
                .then(|| reason_of(task.error.as_deref()).to_owned()),
        }
    }
}

/// A failure's short key, kept in the record (stable, never translated, never
/// an address), from the error message the row shows.
pub fn reason_of(error: Option<&str>) -> String {
    let Some(text) = error else {
        return "other".into();
    };
    let lower = text.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("http ") {
        let code: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !code.is_empty() {
            return format!("http-{code}");
        }
    }
    if lower.contains("certificate")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("resolve")
        || lower.contains("dns")
        || lower.contains("refused")
    {
        return "network".into();
    }
    if lower.contains("web page")
        || lower.contains("bot")
        || lower.contains("throttl")
        || lower.contains("busy")
        || lower.contains("429")
        || lower.contains("403")
    {
        return "site".into();
    }
    if lower.contains("changed") || lower.contains("range") || lower.contains("resume") {
        return "changed".into();
    }
    if lower.contains("disk")
        || lower.contains("space")
        || lower.contains("full")
        || lower.contains("folder")
        || lower.contains("write")
        || lower.contains("denied")
        || lower.contains("in use")
        || lower.contains("read")
    {
        return "disk".into();
    }
    "other".into()
}

/// A reason key in words, for the page.
pub fn reason_text(key: &str) -> String {
    if let Some(code) = key.strip_prefix("http-") {
        return fmt(
            t("The server refused (HTTP {code})"),
            &[("code", code)],
        );
    }
    match key {
        "network" => t("The connection failed"),
        "site" => t("The site held it back"),
        "changed" => t("The file changed on the server"),
        "disk" => t("A problem with the disk"),
        _ => t("Something else"),
    }
    .to_owned()
}

/// The record's path in MDM's data folder.
pub fn path() -> Option<PathBuf> {
    mdm_ipc::data_dir().map(|d| d.join(FILE))
}

/// Adds `entries` to the record at `path`, each a line, in one write.
pub fn append(path: &Path, entries: &[Entry]) -> std::io::Result<()> {
    let mut text = String::new();
    for e in entries {
        text.push_str(&serde_json::to_string(e).map_err(std::io::Error::other)?);
        text.push('\n');
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(text.as_bytes())
}

/// The record's writes and resets, one at a time, and how many resets there
/// have been: a line for a download that ended before a reset, written after
/// it, would bring the emptied record back, so it is dropped instead.
static RESETS: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

/// Adds `entries` to the record off the window's thread, when the record is
/// `on` (Options → General → Keep download statistics): off, nothing is
/// written.
pub fn record(on: bool, entries: Vec<Entry>) {
    let Some(path) = path() else {
        return;
    };
    record_at(on, path, entries);
}

fn record_at(on: bool, path: PathBuf, entries: Vec<Entry>) {
    if !on || entries.is_empty() {
        return;
    }
    let resets = *RESETS.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::thread::Builder::new()
        .name("statistics".into())
        .spawn(move || {
            let _ = append_unless_reset(&path, resets, &entries);
        });
}

/// [`append`], unless the record was reset since `resets` was read.
fn append_unless_reset(path: &Path, resets: u64, entries: &[Entry]) -> std::io::Result<()> {
    let now = RESETS.lock().unwrap_or_else(|e| e.into_inner());
    if *now != resets {
        return Ok(());
    }
    append(path, entries)
}

/// Empties the record at `path`: its file is deleted. Lines on their way to
/// it when it is reset aren't written.
pub fn clear(path: &Path) -> std::io::Result<()> {
    let mut resets = RESETS.lock().unwrap_or_else(|e| e.into_inner());
    *resets += 1;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Whether the statistics are deleted after Options was closed with the
/// record turned off and the question answered `delete`.
pub fn delete_after_options(was_on: bool, on: bool, delete: bool) -> bool {
    was_on && !on && delete
}

/// Empties MDM's record ([`clear`] at [`path`]).
pub fn reset() -> std::io::Result<()> {
    match path() {
        Some(p) => clear(&p),
        None => Ok(()),
    }
}

/// The record as read: its lines, and how many couldn't be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub entries: Vec<Entry>,
    pub skipped: usize,
}

/// Reads the record at `path`; none yet is an empty one.
pub fn read(path: &Path) -> std::io::Result<Record> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(parse(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Record::default()),
        Err(e) => Err(e),
    }
}

/// The record's lines: each one read on its own, an unreadable one skipped
/// and counted.
pub fn parse(bytes: &[u8]) -> Record {
    let mut r = Record::default();
    for line in bytes.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice::<Entry>(line) {
            Ok(e) => r.entries.push(e),
            Err(_) => r.skipped += 1,
        }
    }
    r
}

/// The page's period picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Today,
    Week,
    Month,
    Year,
    All,
}

impl Period {
    pub const ALL: [Period; 5] = [
        Period::Today,
        Period::Week,
        Period::Month,
        Period::Year,
        Period::All,
    ];

    /// Its name in the picker.
    pub fn label(self) -> &'static str {
        match self {
            Period::Today => t("Today"),
            Period::Week => t("Last 7 days"),
            Period::Month => t("Last 30 days"),
            Period::Year => t("This year"),
            Period::All => t("All time"),
        }
    }

    /// The first day it counts, `today` being today (None: from the start).
    fn first_day(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            Period::Today => Some(today),
            Period::Week => today.checked_sub_days(chrono::Days::new(6)),
            Period::Month => today.checked_sub_days(chrono::Days::new(29)),
            Period::Year => NaiveDate::from_ymd_opt(today.year(), 1, 1),
            Period::All => None,
        }
    }

    /// Whether its chart has a bar a month (a year, all time) rather than a
    /// day.
    pub fn by_month(self) -> bool {
        matches!(self, Period::Year | Period::All)
    }
}

/// A site's line in Top sites.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub host: String,
    pub bytes: u64,
    pub files: u64,
    /// Bytes a second over the active time of its downloads that have one.
    pub speed: Option<f64>,
}

/// What the page shows for a period.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// Data in finished downloads.
    pub bytes: u64,
    /// Downloads finished.
    pub files: u64,
    /// Time spent downloading (active time only), milliseconds.
    pub active_ms: u64,
    /// Bytes a second over the finished downloads whose active time is known.
    pub speed: Option<f64>,
    pub failed: u64,
    pub cancelled: u64,
    /// Data per day (or per month: its first day), oldest first, every day of
    /// the period.
    pub over_time: Vec<(NaiveDate, u64)>,
    /// By category key: data, files; most data first.
    pub categories: Vec<(String, u64, u64)>,
    /// By kind: data, files; in [`Kind::ALL`]'s order, the kinds with none
    /// left out.
    pub kinds: Vec<(Kind, u64, u64)>,
    /// The five sites with the most data.
    pub sites: Vec<Site>,
    /// The most common failure reasons (key, count), at most three.
    pub reasons: Vec<(String, u64)>,
    /// The largest file finished.
    pub largest: Option<u64>,
    /// The fastest finished download (bytes a second, over at least a second
    /// of active time).
    pub fastest: Option<f64>,
    /// The day with the most data.
    pub busiest: Option<(NaiveDate, u64)>,
}

impl Summary {
    /// The `period` of `entries` as of `now` (days begin at midnight in
    /// `now`'s time zone).
    pub fn of<Tz: TimeZone>(entries: &[Entry], period: Period, now: &chrono::DateTime<Tz>) -> Self {
        let tz = now.timezone();
        let today = now.date_naive();
        let day_of = |at: i64| {
            tz.timestamp_opt(at, 0)
                .earliest()
                .map(|t| t.date_naive())
                .unwrap_or(today)
        };
        let first = period.first_day(today);
        let mut s = Summary::default();
        let mut timed = (0u64, 0u64);
        let mut days: HashMap<NaiveDate, u64> = HashMap::new();
        let mut cats: HashMap<&str, (u64, u64)> = HashMap::new();
        let mut kinds: HashMap<Kind, (u64, u64)> = HashMap::new();
        let mut sites: HashMap<&str, (u64, u64, u64, u64)> = HashMap::new();
        let mut reasons: HashMap<&str, u64> = HashMap::new();
        let mut oldest = today;
        for e in entries {
            let day = day_of(e.at);
            if first.is_some_and(|f| day < f) || day > today {
                continue;
            }
            match e.outcome {
                Outcome::Failed => {
                    s.failed += 1;
                    *reasons
                        .entry(e.reason.as_deref().unwrap_or("other"))
                        .or_default() += 1;
                    continue;
                }
                Outcome::Cancelled => {
                    s.cancelled += 1;
                    continue;
                }
                Outcome::Finished => {}
            }
            oldest = oldest.min(day);
            s.bytes += e.bytes;
            s.files += 1;
            let ms = e.active_ms.unwrap_or(0);
            s.active_ms += ms;
            if ms > 0 {
                timed.0 += e.bytes;
                timed.1 += ms;
            }
            if ms >= 1000 {
                let bps = e.bytes as f64 * 1000.0 / ms as f64;
                s.fastest = Some(s.fastest.map_or(bps, |f: f64| f.max(bps)));
            }
            s.largest = Some(s.largest.map_or(e.bytes, |l| l.max(e.bytes)));
            *days.entry(day).or_default() += e.bytes;
            let c = cats.entry(e.category.as_str()).or_default();
            c.0 += e.bytes;
            c.1 += 1;
            let k = kinds.entry(e.kind).or_default();
            k.0 += e.bytes;
            k.1 += 1;
            if !e.host.is_empty() {
                let h = sites.entry(e.host.as_str()).or_default();
                h.0 += e.bytes;
                h.1 += 1;
                if ms > 0 {
                    h.2 += e.bytes;
                    h.3 += ms;
                }
            }
        }
        s.speed = (timed.1 > 0).then(|| timed.0 as f64 * 1000.0 / timed.1 as f64);
        s.busiest = days
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(d, b)| (*d, *b));
        // Every day (or month) of the period, the empty ones too.
        let start = first.unwrap_or(oldest).min(today);
        let mut over: Vec<(NaiveDate, u64)> = Vec::new();
        let mut d = start;
        while d <= today {
            let key = if period.by_month() {
                d.with_day(1).unwrap_or(d)
            } else {
                d
            };
            let b = days.get(&d).copied().unwrap_or(0);
            match over.last_mut() {
                Some((k, sum)) if *k == key => *sum += b,
                _ => over.push((key, b)),
            }
            let Some(next) = d.succ_opt() else { break };
            d = next;
        }
        s.over_time = over;
        let mut cats: Vec<(String, u64, u64)> = cats
            .into_iter()
            .map(|(k, (b, n))| (k.to_owned(), b, n))
            .collect();
        cats.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
        s.categories = cats;
        s.kinds = Kind::ALL
            .iter()
            .filter_map(|k| kinds.get(k).map(|(b, n)| (*k, *b, *n)))
            .collect();
        let mut sites: Vec<Site> = sites
            .into_iter()
            .map(|(host, (bytes, files, tb, tms))| Site {
                host: host.to_owned(),
                bytes,
                files,
                speed: (tms > 0).then(|| tb as f64 * 1000.0 / tms as f64),
            })
            .collect();
        sites.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.host.cmp(&b.host)));
        sites.truncate(5);
        s.sites = sites;
        let mut reasons: Vec<(String, u64)> = reasons
            .into_iter()
            .map(|(k, n)| (k.to_owned(), n))
            .collect();
        reasons.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        reasons.truncate(3);
        s.reasons = reasons;
        s
    }

    /// A category's name from its key: a built-in's label, or the key (a
    /// custom category's own name).
    pub fn category_label(key: &str) -> String {
        Category::ALL
            .iter()
            .find(|c| c.key() == key)
            .map_or_else(|| key.to_owned(), |c| c.label().to_owned())
    }
}

/// A summary's count in words: `{n} files`.
pub fn files_text(n: u64) -> String {
    crate::i18n::tn(n, "{n} file", "{n} files").replace("{n}", &crate::i18n::integer(n))
}

/// A speed from the summary in words, or "None yet".
pub fn speed_text(bps: Option<f64>) -> String {
    bps.map_or_else(|| t("None yet").to_owned(), |b| crate::rate(b.round() as u64))
}

/// Whether a task removed from the list counts as cancelled: it wasn't
/// finished and had downloaded something.
pub fn counts_cancelled(task: &Task) -> bool {
    task.status != Status::Done && task.done > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(at: i64, outcome: Outcome, bytes: u64, ms: Option<u64>, host: &str) -> Entry {
        Entry {
            at,
            outcome,
            bytes,
            active_ms: ms,
            host: host.into(),
            category: "Other".into(),
            kind: Kind::File,
            reason: (outcome == Outcome::Failed).then(|| "network".into()),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-stats-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(dir.join(FILE));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(FILE)
    }

    #[test]
    fn appended_lines_read_back_and_bad_ones_are_counted() {
        let p = scratch("roundtrip");
        assert_eq!(read(&p).unwrap(), Record::default());
        let a = entry(1_700_000_000, Outcome::Finished, 1000, Some(2000), "example.org");
        let b = entry(1_700_000_100, Outcome::Failed, 10, None, "example.net");
        append(&p, std::slice::from_ref(&a)).unwrap();
        append(&p, std::slice::from_ref(&b)).unwrap();
        assert_eq!(read(&p).unwrap().entries, vec![a, b]);
        let mut raw = std::fs::read(&p).unwrap();
        raw.extend_from_slice(b"{broken\n");
        let r = parse(&raw);
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.skipped, 1);
    }

    #[test]
    fn reset_empties_the_record_and_drops_lines_from_before() {
        let p = scratch("reset");
        let a = entry(1_700_000_000, Outcome::Finished, 1000, None, "");
        append(&p, &[a.clone()]).unwrap();
        clear(&p).unwrap();
        assert_eq!(read(&p).unwrap().entries.len(), 0);
        let resets = *RESETS.lock().unwrap();
        append_unless_reset(&p, resets, &[a]).unwrap();
        assert_eq!(read(&p).unwrap().entries.len(), 1);
        assert!(delete_after_options(true, false, true));
        assert!(!delete_after_options(true, false, false));
        assert!(!delete_after_options(false, false, true));
    }

    #[test]
    fn sums_for_a_period() {
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 15, 12, 0, 0).unwrap();
        let day = 86_400;
        let today = now.timestamp();
        let entries = vec![
            entry(today - 3600, Outcome::Finished, 6_000, Some(3000), "a.test"),
            entry(today - day, Outcome::Finished, 2_000, Some(1000), "b.test"),
            entry(today - 3 * day, Outcome::Failed, 40, None, "a.test"),
            entry(today - 40 * day, Outcome::Finished, 9_000, Some(1000), "old.test"),
            entry(today - 100, Outcome::Cancelled, 50, None, ""),
        ];
        let s = Summary::of(&entries, Period::Week, &now);
        assert_eq!(s.files, 2);
        assert_eq!(s.bytes, 8_000);
        assert_eq!(s.failed, 1);
        assert_eq!(s.cancelled, 1);
        assert_eq!(s.largest, Some(6_000));
        assert_eq!(s.over_time.len(), 7);
        assert_eq!(s.sites[0].host, "a.test");
        assert_eq!(s.sites[0].bytes, 6_000);
        assert_eq!(s.reasons[0], ("network".to_owned(), 1));
        // All time counts the older one too, a month's chart has one bar a
        // month.
        let all = Summary::of(&entries, Period::All, &now);
        assert_eq!(all.files, 3);
        assert_eq!(all.bytes, 17_000);
        assert_eq!(all.over_time.len(), 2);
    }

    #[test]
    fn failure_reasons_come_from_the_rows_words() {
        assert_eq!(reason_of(Some("HTTP 404")), "http-404");
        assert_eq!(reason_of(Some("The connection timed out")), "network");
        assert_eq!(reason_of(Some("The server sent a web page")), "site");
        assert_eq!(reason_of(Some("No space left on the disk")), "disk");
        assert_eq!(reason_of(None), "other");
        assert!(reason_text("http-503").contains("503"));
    }

    /// #3923: a download over FTP counts as FTP however its connection is secured.
    #[test]
    fn every_ftp_address_counts_as_ftp() {
        let kind = |url: &str| {
            let mut task = Task::new(1, "a.iso", "/tmp");
            task.source = url.to_owned();
            Entry::of(&task, Outcome::Finished, 0).kind
        };
        for scheme in ["ftp", "ftps", "ftpes"] {
            assert_eq!(kind(&format!("{scheme}://example.org/a.iso")), Kind::Ftp);
        }
        assert_eq!(kind("https://example.org/a.iso"), Kind::File);
    }
}
