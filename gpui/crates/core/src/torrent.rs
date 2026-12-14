//! BitTorrent and magnet downloads, driven by upstream `mdm-torrent`.
//!
//! The session (librqbit, trackers, DHT, peer filtering, resume data) is the
//! original module: this file only gives the interface a small, pollable job
//! handle, the way [`crate::video::VideoHub`] and [`crate::gallery::GalleryHub`]
//! do for their engines. A magnet first asks the swarm for its file list, then
//! the same session starts it; both steps run off the window's thread.

use std::collections::{HashMap, HashSet};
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
}

/// When a finished torrent stops being shared. Both limits off: share forever.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SharingLimits {
    pub ratio: Option<f64>,
    pub secs: Option<u64>,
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
            stop_when_done: !settings.torrent_keep_sharing,
        }
    }

    /// Whether a finished torrent has reached either limit.
    pub fn reached(self, uploaded: u64, done: u64, secs: u64) -> bool {
        if self.stop_when_done {
            return true;
        }
        if let Some(r) = self.ratio
            && done > 0
            && uploaded as f64 / done as f64 >= r
        {
            return true;
        }
        self.secs.is_some_and(|limit| secs >= limit)
    }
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

/// The `.torrent` the session keeps for `hash`: librqbit's own state file,
/// `<data dir>/torrent/<hash>.torrent`. That is the copy upstream's Torrent →
/// Save .torrent file as... writes out (#2813).
pub fn kept_torrent_path(hash: &str) -> PathBuf {
    crate::store::data_dir()
        .join("torrent")
        .join(format!("{hash}.torrent"))
}

/// The kept `.torrent`'s bytes, when the session has one: a magnet's arrives
/// with its file list, a `.torrent`'s at once.
pub fn kept_torrent(hash: &str) -> Option<Vec<u8>> {
    mdm_torrent::read_file(&kept_torrent_path(hash)).ok()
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
        let blocklist = blocklist_file(&settings.torrent_blocklist, &runtime);
        cfg.blocklist = blocklist.clone();
        let (session, startup_error) = match runtime.block_on(mdm_torrent::Torrents::start(cfg)) {
            Ok(session) => (Some(Arc::new(session)), None),
            Err(why) => (None, Some(why.to_string())),
        };
        let limits = SharingLimits::of(settings);
        if let Some(session) = &session {
            session.set_upload_limit(upload_limit(settings));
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
            session: Mutex::new(session),
            startup_error: startup_error.clone(),
            last_error: Mutex::new(startup_error),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            probes: Arc::new(AtomicUsize::new(0)),
            next_id: AtomicU64::new(1),
            limits: Arc::new(Mutex::new(limits)),
        })
    }

    /// Settings changed: sharing limits and the global upload cap take effect
    /// at once. The SOCKS5 choice needs a new session and is read at startup.
    pub fn update_settings(&self, settings: &Settings) {
        *self.extra_trackers.lock().unwrap() = settings.torrent_extra_trackers.clone();
        self.stop_idle
            .store(settings.torrent_stop_idle, Ordering::Relaxed);
        *self.limits.lock().unwrap() = SharingLimits::of(settings);
        *self.upload_cap.lock().unwrap() = upload_limit(settings);
        if let Some(session) = self.session() {
            session.set_upload_limit(upload_limit(settings));
            // Encryption takes effect on the connections made from now on, so
            // the running session gets it too, not only the next one.
            session.set_encryption(settings.torrent_encryption);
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
        let (started, error) = match self.runtime.block_on(mdm_torrent::Torrents::start(cfg)) {
            Ok(session) => (Some(Arc::new(session)), None),
            Err(why) => (None, Some(why.to_string())),
        };
        if let Some(session) = &started {
            session.set_upload_limit(self.upload_limit_now());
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

    /// A torrent the saved session already knows (resume data from last run).
    pub fn has(&self, hash: &str) -> bool {
        self.session().is_some_and(|session| session.has(hash))
    }

    /// Bridge a row restored from the list back to a torrent in the saved
    /// session. `paused` is the row's state before the restart: a torrent the
    /// person had paused stays paused, not an engine error. Its progress is read
    /// again on the next tick.
    pub fn restore(&self, hash: String, name: String, paused: bool) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let job = Job {
            name,
            hash: Some(hash),
            dropped: false,
            paused,
            ended: false,
            failed: None,
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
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
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let name = meta.name.clone();
        let job = Job {
            name: name.clone(),
            hash: Some(meta.info_hash.clone()),
            dropped: false,
            paused,
            ended: false,
            failed: self.startup_error.clone(),
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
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

    /// Change which of the torrent's files are downloaded. `files` indexes
    /// into the torrent's file list, padding files included, as the Add sheet's
    /// ticks and the Files tab do.
    pub fn choose_files(&self, id: u64, files: Vec<usize>) {
        let Some(session) = self.ensure_session() else {
            return;
        };
        let hash = self
            .jobs
            .lock()
            .ok()
            .and_then(|jobs| jobs.get(&id).and_then(|job| job.hash.clone()));
        let Some(hash) = hash else {
            return;
        };
        let chosen: HashSet<usize> = files.into_iter().collect();
        self.runtime.handle().spawn(async move {
            let _ = session.choose(&hash, &chosen).await;
        });
    }

    /// Each file's priority (#2738): a higher level's pieces are asked for
    /// first, `Skip` being the unticked box ([`Self::choose_files`]). The
    /// session follows at once, and keeps them for every later add of the
    /// same torrent; `levels` are [`levels_with`]/[`levels_from`]'s.
    pub fn set_priorities(&self, id: u64, levels: Vec<u8>) {
        let Some(session) = self.session() else {
            return;
        };
        let hash = self
            .jobs
            .lock()
            .ok()
            .and_then(|jobs| jobs.get(&id).and_then(|job| job.hash.clone()));
        let Some(hash) = hash else {
            return;
        };
        session.set_priorities(&hash, levels);
    }

    /// Start a magnet, or a `.torrent` whose bytes are already read, without
    /// asking the user to choose files. Kept for links that arrive without the
    /// Add sheet: metadata lookup continues in the background and shows as
    /// [`State::Metadata`] until it finishes.
    pub fn start(&self, source: Source, dir: PathBuf, name: String) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let job = Job {
            name: name.clone(),
            hash: None,
            dropped: false,
            paused: false,
            ended: false,
            failed: self.startup_error.clone(),
            finished: None,
            uploaded_total: 0,
            last_uploaded: 0,
            last: None,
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
        if let (Some(session), Some(hash)) = (session.as_ref(), job.hash.as_deref()) {
            if let Some(stats) = session.seen(hash) {
                // Uploads restart at zero on resume; count every new byte.
                job.uploaded_total = job
                    .uploaded_total
                    .saturating_add(stats.uploaded.saturating_sub(job.last_uploaded));
                job.last_uploaded = stats.uploaded;
                if stats.phase == Phase::Finished && job.finished.is_none() {
                    job.finished = Some(Instant::now());
                }
                job.last = Some(stats);
            }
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
            });
        }
        let Some(stats) = stats else {
            return Some(Progress {
                state: if paused { State::Paused } else { State::Running },
                name,
                hash: job.hash.clone(),
                done: job.done(),
                total: job.total(),
                uploaded: job.uploaded_total,
                ratio: job.ratio(),
                down_speed: 0.0,
                up_speed: 0.0,
                peers: 0,
            });
        };
        if ended {
            return Some(snapshot(job, name, State::Done));
        }
        let state = match stats.phase {
            Phase::Error => State::Failed(
                stats
                    .error
                    .clone()
                    .unwrap_or_else(|| "The torrent stopped with an error".into()),
            ),
            Phase::Paused => {
                if paused {
                    State::Paused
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
                if limits.reached(job.uploaded_total, stats.done.max(1), secs) {
                    job.ended = true;
                    if let Some(session) = session {
                        let hash = job.hash.clone().unwrap();
                        let session = session.clone();
                        self.runtime.handle().spawn(async move {
                            let _ = session.pause(&hash).await;
                        });
                    }
                    State::Done
                } else {
                    State::Seeding
                }
            }
            _ if paused => State::Paused,
            _ => State::Running,
        };
        Some(snapshot(job, name, state))
    }

    /// The selected torrent's peers, trackers, piece map and files, as last
    /// read. Upstream's watch thread only gathers these while somebody wants
    /// them; asking keeps them fresh without waiting on librqbit's state lock.
    pub fn swarm(&self, id: u64) -> Option<Swarm> {
        let (hash, uploaded, shared_secs) = {
            let jobs = self.jobs.lock().ok()?;
            let job = jobs.get(&id)?;
            (
                job.hash.clone()?,
                job.uploaded_total,
                job.finished.map(|at| at.elapsed().as_secs()).unwrap_or(0),
            )
        };
        let mut swarm = self.session().map(|session| session.seen_swarm(&hash))?;
        // Seen's stats restart at zero on resume; General shows what it sent in
        // every run, and how long it has shared, as the original window does.
        swarm.uploaded = uploaded;
        swarm.shared_secs = shared_secs;
        Some(swarm)
    }

    /// The piece size the session read from the torrent, for the Pieces tab's
    /// summary. Zero until librqbit has opened the torrent.
    pub fn piece_length(&self, id: u64) -> u32 {
        let hash = {
            let jobs = self.jobs.lock().ok();
            jobs.and_then(|jobs| jobs.get(&id)?.hash.clone())
        };
        let Some(hash) = hash else {
            return 0;
        };
        self.session()
            .and_then(|session| session.seen_files(&hash))
            .map_or(0, |(_, _, piece)| piece)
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
        let hash = {
            let Ok(mut jobs) = self.jobs.lock() else {
                return;
            };
            let Some(job) = jobs.get_mut(&id) else {
                return;
            };
            job.paused = false;
            job.ended = false;
            if job.failed.is_some() && job.hash.is_some() {
                job.failed = None;
            }
            job.hash.clone()
        };
        if let (Some(session), Some(hash)) = (self.session(), hash) {
            self.runtime.handle().spawn(async move {
                let _ = session.resume(&hash).await;
            });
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
        if let (Some(session), Some(hash)) = (self.session(), job.hash) {
            self.runtime.handle().spawn(async move {
                let _ = session.remove(&hash, delete_files).await;
            });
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

fn snapshot(job: &Job, name: String, state: State) -> Progress {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder of this test run, removed by the test that made it.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-gpui-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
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

    #[test]
    fn sharing_limits_stop_at_ratio_or_time() {
        let limits = SharingLimits {
            ratio: Some(2.0),
            secs: Some(60),
            stop_when_done: false,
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
}
