//! One download, as the interface shows it.
//!
//! This replaces the egui program's `model::Item` — same row on screen, a
//! smaller struct to begin with. It grows in M2 (`mdm-engine`'s segment table,
//! checksums, queue membership, torrent peers) as the panels that show those
//! fields arrive; nothing here may know about gpui.

use std::path::PathBuf;

/// Where a download is in its life. The list's chip and the row's actions both
/// read this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Status {
    /// Waiting for a connection slot, or for its queue.
    Queued,
    /// Its first request is out; no bytes have arrived yet.
    Connecting,
    Running,
    /// Stopped by the user, resumable.
    Paused,
    /// Every byte arrived and the file is in place.
    Done,
    /// The server refused, the connection kept failing, or the file changed.
    Failed,
}

impl Status {
    /// Is the row moving bytes right now?
    pub fn is_active(self) -> bool {
        matches!(self, Status::Running | Status::Connecting)
    }

    /// Has it stopped for good (until the user acts)?
    pub fn is_settled(self) -> bool {
        matches!(self, Status::Done | Status::Failed | Status::Paused)
    }
}

/// The folder a download files itself under, by its type. The sidebar's tree
/// and the row's icon both read this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Category {
    Video,
    Music,
    Documents,
    Programs,
    Compressed,
    Other,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Video,
        Category::Music,
        Category::Documents,
        Category::Programs,
        Category::Compressed,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        use crate::i18n::t;
        match self {
            Category::Video => t("Video"),
            Category::Music => t("Music"),
            Category::Documents => t("Documents"),
            Category::Programs => t("Programs"),
            Category::Compressed => t("Compressed"),
            Category::Other => crate::i18n::tc("extension", "Other"),
        }
    }

    /// Only the five by-file-type categories can be renamed, re-typed and
    /// deleted; "Other" catches everything a named category did not, as the
    /// original's General does.
    pub fn editable(self) -> bool {
        self != Category::Other
    }

    /// The file types this category takes as shipped, as Options shows them
    /// (upstream's `Category::shipped_extensions`, #1725's additions included).
    pub fn shipped_types(self) -> &'static [&'static str] {
        match self {
            Category::Compressed => &[
                "zip", "rar", "r0*", "r1*", "arj", "gz", "sit", "sitx", "sea", "ace", "bz2", "7z",
                "tar", "xz", "zst", "lz", "lzma", "lz4", "tgz", "tbz2", "txz", "cab", "iso", "img",
                "vhd", "vhdx", "vmdk", "qcow2", "wim", "esd",
            ],
            Category::Documents => &[
                "doc", "pdf", "ppt", "pps", "docx", "pptx", "xls", "xlsx", "odt", "ods", "odp",
                "csv", "md", "epub", "mobi", "azw3", "djvu",
            ],
            Category::Music => &[
                "mp3", "wav", "wma", "mpa", "ram", "ra", "aac", "aif", "m4a", "tsa", "flac",
                "opus", "aiff", "m4b",
            ],
            Category::Programs => &[
                "exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "apk", "apks", "xapk",
                "aab", "ipa", "appimage", "deb", "rpm", "flatpak", "snap", "dmg", "pkg", "run",
                "jar",
            ],
            Category::Video => &[
                "avi", "mpg", "mpe", "mpeg", "asf", "wmv", "mov", "qt", "rm", "mp4", "flv", "m4v",
                "webm", "ogv", "ogg", "mkv", "ts", "tsv", "m2ts", "mts",
            ],
            Category::Other => &[],
        }
    }

    /// The category's stable name: what an `ElementId` or a saved value uses,
    /// never the label the window shows (that one changes with the language).
    pub fn key(self) -> &'static str {
        match self {
            Category::Video => "video",
            Category::Music => "music",
            Category::Documents => "documents",
            Category::Programs => "programs",
            Category::Compressed => "compressed",
            Category::Other => "other",
        }
    }

    /// Whether `file_name` is a video or a sound file (#1682, #3124):
    /// Preview opens only what a player can show before it is complete, a
    /// fixed list never widened by the user's category patterns.
    pub fn playable(file_name: &str) -> bool {
        const MEDIA: &[&str] = &[
            "avi", "mpg", "mpe", "mpeg", "asf", "wmv", "mov", "qt", "rm", "mp4", "flv", "m4v",
            "webm", "ogv", "ogg", "mkv", "ts", "m2ts", "mts", "mp3", "wav", "wma", "mpa", "ra",
            "aac", "aif", "aiff", "m4a", "flac", "opus", "m4b",
        ];
        let Some((_, ext)) = file_name.rsplit_once('.') else {
            return false;
        };
        MEDIA.iter().any(|m| ext.eq_ignore_ascii_case(m))
    }

    /// The category a file name belongs to, by its extension, from the same
    /// `shipped_types` list (a pattern like `r0*` included), one source for
    /// Options and the sidebar's filing.
    pub fn of(name: &str) -> Category {
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext.is_empty() {
            return Category::Other;
        }
        for category in [
            Category::Compressed,
            Category::Documents,
            Category::Music,
            Category::Programs,
            Category::Video,
        ] {
            if category
                .shipped_types()
                .iter()
                .any(|pattern| extension_matches(pattern, &ext))
            {
                return category;
            }
        }
        Category::Other
    }
}

/// Whether `ext` (lower case, without its dot) is `pattern` (`mp4`, `r0*`).
fn extension_matches(pattern: &str, ext: &str) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    match pattern.split_once('*') {
        Some((before, after)) => {
            ext.len() >= before.len() + after.len()
                && ext.starts_with(before)
                && ext.ends_with(after)
        }
        None => ext == pattern,
    }
}

/// A failed download's next try by itself (#2694): when it starts again, and
/// which try this is. Not saved: a restart asks the engine again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetrySoon {
    /// When it starts again.
    pub at: std::time::Instant,
    /// This try's number, from 1, and how many Options allows.
    pub try_no: u32,
    pub of: u32,
}

/// How long a download that failed with a passing reason waits before it
/// starts again, for the `try_no`th time (from 1, #2694): the same policy the
/// engine's own tries end with (`mdm_engine::download::download_retry_wait`:
/// 16 s, then 30 s), a busy server's Retry-After winning, up to a minute.
pub fn retry_delay(try_no: u32, retry_after: Option<u64>) -> std::time::Duration {
    if let Some(after) = retry_after {
        let busy = mdm_engine::Error::Throttled(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            Some(std::time::Duration::from_secs(after)),
        );
        return mdm_engine::download::download_retry_wait(&busy, try_no);
    }
    let lost = mdm_engine::Error::Net {
        kind: mdm_engine::download::NetKind::Lost,
        cause: String::new(),
    };
    mdm_engine::download::download_retry_wait(&lost, try_no)
}

/// [`RetrySoon`] for a download that just failed (#2694): only for a reason
/// that may pass (the network, a busy or unreachable server, a timeout; never
/// a missing file, a refused sign-in or a full disk), only while Options →
/// Connection's "Retries when a download fails" allows another try.
pub fn plan_retry(
    limit: u32,
    retried: u32,
    transient: bool,
    retry_after: Option<u64>,
    now: std::time::Instant,
) -> Option<RetrySoon> {
    if !transient || retried >= limit {
        return None;
    }
    let try_no = retried + 1;
    Some(RetrySoon {
        at: now + retry_delay(try_no, retry_after),
        try_no,
        of: limit,
    })
}

/// One piece of a segmented download, as the engine reports it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Segment {
    pub start: u64,
    pub cursor: u64,
    pub end: u64,
}

/// One file of a grouped video task: a quality/track picked together with
/// others in the Add sheet, downloaded by its own video hub job into the
/// group's folder.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct VideoFile {
    /// The video hub's job id while the job runs in this session. Never
    /// persisted: a restored task starts without a live hub job.
    #[serde(skip)]
    pub hub_id: Option<u64>,
    /// Its file name inside the group's folder.
    pub name: String,
    pub status: Status,
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub rate: u64,
    #[serde(default)]
    pub error: Option<String>,
    /// What the video job does now, for the status line (#2731). Not saved.
    #[serde(skip)]
    pub stage: Option<crate::video::Stage>,
}

/// A row of the download list.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Task {
    /// Stable across sorting and new rows: the selection is kept by this.
    pub id: u64,
    /// The file's name, without its folder.
    pub name: String,
    /// The folder it is saved in.
    pub dir: PathBuf,
    /// The address it came from, kept so it can be copied or fetched again.
    #[serde(default)]
    pub source: String,
    /// When it joined the list, in seconds since the epoch: the list's default
    /// order, and what "今天下载的" will group by.
    #[serde(default)]
    pub added: u64,
    /// Why it failed, in the engine's words, when it did.
    #[serde(default)]
    pub error: Option<String>,
    /// The server's host, for the detail panel's "服务器" line.
    pub host: String,
    /// The whole file's size, when the server said.
    pub size: Option<u64>,
    /// The bytes in place.
    pub done: u64,
    pub status: Status,
    /// Bytes per second, as last measured (0 when it is not moving).
    pub rate: u64,
    /// This row's own cap in bytes/s; 0 means follow the global speed limit.
    #[serde(default)]
    pub speed_limit: u64,
    /// The hash the user expects, as typed; the engine checks it at the end.
    #[serde(default)]
    pub checksum: String,
    /// The browser's `Cookie` header, for downloads that need a login.
    #[serde(default)]
    pub cookies: Option<String>,
    /// The page the browser captured this link from, sent as `Referer` when
    /// fetching: file hosts that check it answer 403 without it.
    #[serde(default)]
    pub referer: Option<String>,
    /// The address after redirects: what the engine actually fetches.
    #[serde(default)]
    pub final_url: Option<String>,
    /// A form POST body, when the browser captured one.
    #[serde(default)]
    pub post: Option<String>,
    /// From a browser's private window.
    #[serde(default)]
    pub private: bool,
    /// The proxy the browser used for this address.
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub proxy_pac: Option<String>,
    /// Where an archive was unpacked, or why it could not be.
    #[serde(default)]
    pub extract: Option<String>,
    /// Queue priority: higher goes first, within the same priority FIFO.
    #[serde(default)]
    pub priority: u8,
    /// How many connections it has open.
    pub connections: u16,
    /// How many it may open.
    pub connections_max: u16,
    /// Where each piece of the file is, and how far it has got.
    #[serde(default)]
    pub segments: Vec<Segment>,
    pub category: Category,
    /// Set when this row is a video download owned by the video engine, not
    /// the ordinary download runner. The id is the hub's job id.
    #[serde(default)]
    pub video_id: Option<u64>,
    /// What the video job does now, for the status line (#2731). Not saved.
    #[serde(skip)]
    pub video_stage: Option<crate::video::Stage>,
    /// Several video qualities ticked together form one folder task, with one
    /// video hub job per file. Empty for every other row.
    #[serde(default)]
    pub video_files: Vec<VideoFile>,
    /// Set when this row is an image-gallery download owned by the gallery
    /// engine. The id is the hub's job id.
    #[serde(default)]
    pub gallery_id: Option<u64>,
    /// Set when this row is a magnet/`.torrent` download owned by the torrent
    /// session. The id is the hub's job id.
    #[serde(default)]
    pub torrent_id: Option<u64>,
    /// The info hash, saved so a restored session can be bridged to its row.
    #[serde(default)]
    pub torrent_hash: Option<String>,
    /// Each of the torrent's files' priority level (#2738), by its index:
    /// 0 Normal, 1 High, 2 Maximum, a file past the end Normal. A file that
    /// isn't chosen is Skip whatever this says. Saved in the item's torrent
    /// object, as the original keeps them.
    #[serde(default)]
    pub torrent_priorities: Vec<u8>,
    /// The files chosen to download, by their index in the torrent's list:
    /// None means all of them. Saved as the item's `torrent.files`, as the
    /// original keeps it, so a stopped or finished torrent knows its choice
    /// after a restart and Resume downloads files ticked later (#2800).
    #[serde(default)]
    pub torrent_files: Option<Vec<usize>>,
    /// Its own share limits (#2738), None: Torrent settings' limits for all
    /// torrents. Saved in the item's torrent object, as the original keeps it.
    #[serde(default)]
    pub torrent_share: Option<crate::torrent::OwnShare>,
    /// Other peers with the whole torrent as last counted while it ran
    /// (#2746): saved so a stopped torrent stays stopped.
    #[serde(default)]
    pub torrent_other_seeds: u32,
    /// A torrent that has every byte and is only sharing, which the session
    /// keeps running (and shows as `Running`). Not saved: the session says so
    /// again within a tick of a restart (#2487).
    #[serde(skip)]
    pub seeding: bool,
    /// What a finished torrent's sharing is doing now (#2577), for the
    /// status column ("Sharing", "Paused (metered)"). Not saved: the hub
    /// says it again within a tick.
    #[serde(skip)]
    pub sharing: crate::torrent::ShareNow,
    /// The GID an aria2 program gave this download, kept so its programs can
    /// find it again after a restart. Downloads of our own use `gid_of(id)`.
    #[serde(default)]
    pub aria2_gid: Option<String>,
    /// A User-Agent sent by an aria2 program (or a site rule) for this row.
    #[serde(default)]
    pub user_agent: Option<String>,
    /// Extra headers an aria2 program sent with the link.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// A connection cap this download was given instead of Options' value.
    #[serde(default)]
    pub own_connections: Option<u32>,
    /// Its own request settings (#1778, #2429): User-Agent, headers, proxy,
    /// connections and mirrors, saved with the list as the item's `own` object.
    #[serde(default)]
    pub own: crate::ownrequest::OwnRequest,
    /// It failed for a reason that may pass and starts again by itself soon
    /// (#2694): when, and which try. Its status still says `Failed`. Not
    /// saved: retries don't survive a restart.
    #[serde(skip)]
    pub retry: Option<RetrySoon>,
    /// How many times it started again by itself since it last failed for
    /// good, finished, or was stopped (#2694). Not saved.
    #[serde(skip)]
    pub retried: u32,
    /// Its failure is one that may pass (the engine's `Error::transient`),
    /// as the runner saw it. Only meaningful on a `Failed` row.
    #[serde(skip)]
    pub transient: bool,
    /// A busy server's Retry-After, in seconds, when it gave one.
    #[serde(skip)]
    pub retry_after: Option<u64>,
    /// It waits for a new address (#1744): its signed link expired, or the
    /// user chose Refresh download address. The browser's next download of
    /// the same file gives it the address and it goes on from what it has.
    /// Saved with the list, and cleared as it starts again.
    #[serde(default)]
    pub waits_for_address: bool,
    /// Added with Options → Downloads → "Do not start downloading, only add
    /// files to the queue": it waits in the queue until the user starts it
    /// (or presses Start all). Saved with the list.
    #[serde(default)]
    pub manual_queue: bool,
    /// Bytes per second this row is sending to peers (torrents only; the
    /// list's "Upload speed" column). Not saved: the session reports it again.
    #[serde(skip)]
    pub upload_rate: u64,
    /// Time actually spent downloading, in milliseconds: the "Download
    /// duration" column. Paused and queued time is not counted.
    #[serde(default)]
    pub active_ms: u64,
    /// The file a Redownload is to replace as it completes (#1698): while its
    /// place is this file, the engine writes the new copy to the part file
    /// and renames it over this one only when complete; a failed or stopped
    /// Redownload leaves the old file as it was. Cleared once done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace_file: Option<PathBuf>,
    /// In Mister Download Manager's own recycle bin: hidden from the normal
    /// lists, stopped, and with its local files left untouched.
    #[serde(default)]
    pub trashed: bool,
    /// When the row was put in that recycle bin, in Unix seconds (0 = unset).
    #[serde(default)]
    pub trashed_at: u64,
    /// The current list saved this download running (#3979): the Shell starts
    /// it again once at startup. Never saved.
    #[serde(skip)]
    pub resume_at_start: bool,
}

impl Task {
    /// A new, untouched row.
    pub fn new(id: u64, name: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        let name = name.into();
        Self {
            category: Category::of(&name),
            id,
            name,
            dir: dir.into(),
            source: String::new(),
            added: now_seconds(),
            error: None,
            host: String::new(),
            size: None,
            done: 0,
            status: Status::Queued,
            rate: 0,
            speed_limit: 0,
            checksum: String::new(),
            cookies: None,
            referer: None,
            final_url: None,
            post: None,
            private: false,
            proxy: None,
            proxy_pac: None,
            extract: None,
            priority: 0,
            connections: 0,
            connections_max: 32,
            segments: Vec::new(),
            video_id: None,
            video_stage: None,
            video_files: Vec::new(),
            gallery_id: None,
            torrent_id: None,
            torrent_hash: None,
            torrent_priorities: Vec::new(),
            torrent_files: None,
            torrent_share: None,
            torrent_other_seeds: 0,
            seeding: false,
            sharing: crate::torrent::ShareNow::Off,
            aria2_gid: None,
            user_agent: None,
            headers: Vec::new(),
            own_connections: None,
            own: crate::ownrequest::OwnRequest::default(),
            retry: None,
            retried: 0,
            transient: false,
            retry_after: None,
            waits_for_address: false,
            manual_queue: false,
            upload_rate: 0,
            active_ms: 0,
            replace_file: None,
            trashed: false,
            trashed_at: 0,
            resume_at_start: false,
        }
    }

    /// A file download's number of connections and the most it may have
    /// (#2687), as its properties show it and its connection box starts from:
    /// what the row was given (`own_connections`), else Options' number. `None`
    /// for a download without such a number to change: a torrent, a video's or
    /// a gallery's helper, an aria2 program's transfer, or a finished one.
    pub fn connections_now(&self, limit: u32) -> Option<(u32, u32)> {
        if self.status == Status::Done
            || self.video_id.is_some()
            || self.is_video_group()
            || self.gallery_id.is_some()
            || self.torrent_id.is_some()
            || self.aria2_gid.is_some()
        {
            return None;
        }
        let limit = limit.max(crate::settings::MIN_CONNECTIONS);
        let now = self
            .own
            .connections
            .or(self.own_connections)
            .unwrap_or(limit)
            .clamp(1, limit);
        Some((now, limit))
    }

    /// Whether Refresh download address (#1744) can be chosen: a file
    /// download that isn't running or finished, not a torrent, a video's or a
    /// gallery's helper, or an aria2 transfer.
    pub fn refreshable(&self) -> bool {
        self.status != Status::Done
            && !self.status.is_active()
            && self.video_id.is_none()
            && !self.is_video_group()
            && self.gallery_id.is_none()
            && self.torrent_id.is_none()
            && self.aria2_gid.is_none()
            && !self.source.is_empty()
    }

    /// Can it be downloaded again from the start (Redownload)? Upstream's
    /// [`Item::can_redownload`]: a file download that isn't running. Not a
    /// torrent (its pieces are checked against their hashes and its data keeps
    /// seeding), a video or gallery (their helpers own the files), nor an aria2
    /// program's transfer.
    pub fn can_redownload(&self) -> bool {
        !self.status.is_active()
            && !self.source.is_empty()
            && self.video_id.is_none()
            && !self.is_video_group()
            && self.gallery_id.is_none()
            && self.torrent_id.is_none()
            && self.torrent_hash.is_none()
            && self.aria2_gid.is_none()
    }

    /// Whether its own request settings can be edited (Properties →
    /// Connection..., #1778): a file MDM's engine downloads, not finished; a
    /// video's or gallery's helper, a torrent or an aria2 transfer has none.
    pub fn request_editable(&self) -> bool {
        self.status != Status::Done
            && self.video_id.is_none()
            && !self.is_video_group()
            && self.gallery_id.is_none()
            && self.torrent_id.is_none()
            && self.aria2_gid.is_none()
    }

    /// 0…1, or `None` when the size is not known yet (a live stream, a page
    /// that sent no length).
    pub fn progress(&self) -> Option<f32> {
        let size = self.size?;
        if size == 0 {
            return Some(0.0);
        }
        Some((self.done as f64 / size as f64).clamp(0.0, 1.0) as f32)
    }

    /// What came in over the time it was active, bytes/s — the "Average speed"
    /// column (#2782). `None` until both sides are measured: nothing in yet, or
    /// no active time (a row from before the duration column existed).
    pub fn average_rate(&self) -> Option<f64> {
        average_rate(self.done, self.active_ms)
    }

    /// How long it took (#2433), as the completion notice and the properties
    /// strip write times: its active time, `None` when unmeasured (a download
    /// from before the time was kept, or one with no active time yet).
    pub fn time_taken(&self) -> Option<String> {
        (self.active_ms > 0).then(|| time_taken(self.active_ms))
    }

    /// The path the file will have when it is done.
    pub fn path(&self) -> PathBuf {
        self.dir.join(&self.name)
    }

    /// Whether this row stands for a folder (a torrent or a gallery) rather
    /// than one file. "Open folder" reveals that folder for these rows and
    /// the single file itself for everything else.
    pub fn is_folder_download(&self) -> bool {
        self.torrent_id.is_some()
            || self.torrent_hash.is_some()
            || self.gallery_id.is_some()
            || self.is_video_group()
    }

    /// Whether this row groups several video files downloaded together as
    /// one folder task (several qualities ticked in the Add sheet).
    pub fn is_video_group(&self) -> bool {
        !self.video_files.is_empty()
    }

    /// What "Open folder" reveals in the file manager: the row's own folder
    /// for a folder download, else the single file's path.
    pub fn reveal_target(&self) -> PathBuf {
        if self.is_folder_download() {
            self.dir.clone()
        } else {
            self.path()
        }
    }

    /// Is this row still bringing bytes in? A finished torrent that is only
    /// sharing counts as done, not as downloading: the session keeps it running
    /// and the row shows `Running` while it seeds (#2487).
    pub fn is_downloading(&self) -> bool {
        self.status.is_active() && !(self.seeding && self.status == Status::Running)
    }

    /// "Retrying in 16 s (1 of 3)": a failed download about to start again by
    /// itself (#2694), as its row says it. `None` for every other row.
    pub fn retry_text(&self, now: std::time::Instant) -> Option<String> {
        use crate::i18n::{fmt, integer, t};
        let retry = self
            .retry
            .filter(|_| self.status == Status::Failed)?;
        let left = retry.at.saturating_duration_since(now);
        let secs = left.as_secs() + u64::from(left.subsec_millis() > 0);
        Some(fmt(
            t("Retrying in {n} s ({try} of {of})"),
            &[
                ("n", &integer(secs)),
                ("try", &integer(u64::from(retry.try_no))),
                ("of", &integer(u64::from(retry.of))),
            ],
        ))
    }

    /// Is it still going to do something? A row waiting to start again by
    /// itself is, so "Exit when all downloads finish" waits for it (#2694).
    pub fn is_pending(&self) -> bool {
        self.is_downloading() || self.retry.is_some()
    }

    /// How full each cell of a segment bar is, 0…1. Real segment ranges come
    /// first; a row with none (paused after a restart, or a size the server
    /// never told us) falls back to the whole-file progress.
    pub fn segment_fills(&self, cells: usize) -> Vec<f32> {
        let fallback = || {
            let p = self.progress().unwrap_or(0.0);
            (0..cells)
                .map(|i| (p * cells as f32 - i as f32).clamp(0.0, 1.0))
                .collect::<Vec<_>>()
        };
        let Some(size) = self.size.filter(|n| *n > 0 && !self.segments.is_empty()) else {
            return fallback();
        };

        (0..cells)
            .map(|i| {
                let lo = (i as u64 * size) / cells as u64;
                let hi = ((i + 1) as u64 * size) / cells as u64;
                let span = hi.saturating_sub(lo);
                if span == 0 {
                    return 0.0;
                }
                // A segment covers [start, end); cursor is how far it has got.
                // Sum the downloaded overlap of every segment in this cell.
                let got: u64 = self
                    .segments
                    .iter()
                    .map(|s| {
                        let a = s.start.max(lo);
                        let b = s.end.min(hi);
                        if b <= a {
                            return 0;
                        }
                        s.cursor.clamp(a, b) - a
                    })
                    .sum();
                (got as f64 / span as f64).clamp(0.0, 1.0) as f32
            })
            .collect()
    }
}

/// The files a drag out of the download list carries (#3062): the dragged row
/// and, when it is part of the selection, the rest of the selection too. Only
/// finished downloads have a file to give; each path is carried once, in the
/// order `tasks` is given.
pub fn drag_files(tasks: &[Task], dragged: u64, selected: &[u64]) -> Vec<PathBuf> {
    let with_selection = selected.contains(&dragged);
    let mut paths: Vec<PathBuf> = Vec::new();
    for task in tasks {
        let picked = task.id == dragged || (with_selection && selected.contains(&task.id));
        if !picked || task.status != Status::Done {
            continue;
        }
        let path = task.path();
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// The carried paths that are still on disk, each with whether it is a folder:
/// what a native file drag hands the drop target. Files that were moved away
/// are left out, as upstream's drag does.
pub fn drag_entries(paths: &[PathBuf]) -> Vec<(PathBuf, bool)> {
    paths
        .iter()
        .filter_map(|path| {
            std::fs::metadata(path)
                .ok()
                .map(|meta| (path.clone(), meta.is_dir()))
        })
        .collect()
}

/// Seconds since the epoch, for the rows' order.
pub fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Take `size` bytes as people read them: 1.8 GB, 640 KB. Powers of 1000, as
/// the servers and the operating systems report file sizes.
pub fn bytes(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// The "Download duration" column's text: `MM:SS` under an hour, `HH:MM:SS`
/// after that, as upstream writes it.
pub fn duration(ms: u64) -> String {
    let s = ms / 1000;
    if s < 3600 {
        format!("{:02}:{:02}", s / 60, s % 60)
    } else {
        format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    }
}

/// `14 sec`, `6 min 12 sec`, `1 hour(s) 2 min`: how long a download took
/// (#2433), written as the original writes times in its dialogs.
pub fn time_taken(ms: u64) -> String {
    use crate::i18n::{fmt, integer, t};
    let s = (ms as f64 / 1000.0).round() as u64;
    let (h, m, sec) = (integer(s / 3600), integer((s % 3600) / 60), integer(s % 60));
    match s {
        0..60 => fmt(t("{s} sec"), &[("s", &sec)]),
        60..3600 => fmt(t("{m} min {s} sec"), &[("m", &m), ("s", &sec)]),
        _ => fmt(t("{h} hour(s) {m} min"), &[("h", &h), ("m", &m)]),
    }
}

/// Download complete's and Properties' line of how long a download took and
/// how fast it went on average (#2433): `None` when its time isn't known.
/// Written as it's shown, so the speed follows the bits-or-bytes setting.
pub fn taken_line(active_ms: u64, average: Option<f64>) -> Option<String> {
    if active_ms == 0 {
        return None;
    }
    let time = time_taken(active_ms);
    Some(match average {
        Some(bps) => crate::i18n::fmt(
            crate::i18n::t("Time taken: {duration}, average speed: {rate}"),
            &[
                ("duration", &time),
                ("rate", &rate(bps.round() as u64)),
            ],
        ),
        None => crate::i18n::fmt(
            crate::i18n::t("Time taken: {duration}"),
            &[("duration", &time)],
        ),
    })
}

/// A rate as people read it: 3.2 MB/s, or 25.6 Mbit/s when Options asks for
/// speeds in bits (#2674).
pub fn rate(bytes_per_second: u64) -> String {
    rate_in(bytes_per_second, speed_bits())
}

/// [`rate`] with the unit chosen: bits (decimal, as lines are sold) or the
/// bytes per second a file's size is written in.
pub fn rate_in(bytes_per_second: u64, bits: bool) -> String {
    if bits {
        return bits_rate(bytes_per_second);
    }
    format!("{}/s", bytes(bytes_per_second))
}

/// A rate in bits: whole Kbit/s under a megabit, then one decimal, as the
/// original writes them. Speed limits stay in KBytes/s.
fn bits_rate(bytes_per_second: u64) -> String {
    let bits = bytes_per_second as f64 * 8.0;
    if bits < 1_000_000.0 {
        format!("{:.0} Kbit/s", bits / 1_000.0)
    } else if bits < 1_000_000_000.0 {
        format!("{:.1} Mbit/s", bits / 1_000_000.0)
    } else {
        format!("{:.1} Gbit/s", bits / 1_000_000_000.0)
    }
}

/// Whether speeds are shown in bits per second. Kept here, as the original
/// keeps it in its model, because every rate is written through [`rate`] and
/// the choice is one switch for the whole program.
static SPEED_BITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_speed_bits(on: bool) {
    SPEED_BITS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn speed_bits() -> bool {
    SPEED_BITS.load(std::sync::atomic::Ordering::Relaxed)
}

/// `bytes` over `ms` milliseconds, bytes/s (#2782): what came in over the time
/// the download was active, so time spent paused or queued doesn't count
/// against it. `None` when either side is unmeasured.
pub fn average_rate(bytes: u64, ms: u64) -> Option<f64> {
    (bytes > 0 && ms > 0).then(|| bytes as f64 * 1000.0 / ms as f64)
}

/// How long ago something joined the list, in the words a list uses.
pub fn ago(added: u64) -> String {
    use crate::i18n::tn;
    let now = now_seconds();
    let seconds = now.saturating_sub(added);
    match seconds {
        0..=59 => crate::i18n::tc("extension", "just now").to_owned(),
        60..=3599 => tn(seconds / 60, "{n} minute ago", "{n} minutes ago"),
        3600..=86_399 => tn(seconds / 3600, "{n} hour ago", "{n} hours ago"),
        86_400..=2_591_999 => tn(seconds / 86_400, "{n} day ago", "{n} days ago"),
        _ => tn(seconds / 2_592_000, "{n} month ago", "{n} months ago"),
    }
}

/// How long is left at `rate`, or `None` when it cannot be told.
pub fn eta(remaining: u64, rate: u64) -> Option<String> {
    use crate::i18n::{fmt, integer, t, tn};
    if rate == 0 {
        return None;
    }
    let seconds = remaining / rate;
    Some(match seconds {
        0..=59 => tn(seconds, "{n} second", "{n} seconds"),
        60..=3599 => tn(seconds / 60, "{n} minute", "{n} minutes"),
        3600..=86_399 => fmt(
            t("{h} h {m} min"),
            &[
                ("h", &integer(seconds / 3600)),
                ("m", &integer((seconds % 3600) / 60)),
            ],
        ),
        _ => tn(seconds / 86_400, "{n} day", "{n} days"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(bytes(999), "999 B");
        assert_eq!(bytes(1_000), "1.0 KB");
        assert_eq!(bytes(1_500_000), "1.5 MB");
        assert_eq!(bytes(1_800_000_000), "1.8 GB");
    }

    #[test]
    fn a_progress_bar_needs_a_size() {
        let mut task = Task::new(1, "a.iso", "/tmp");
        assert_eq!(task.progress(), None);
        task.size = Some(200);
        task.done = 50;
        assert_eq!(task.progress(), Some(0.25));
        task.done = 500;
        assert_eq!(task.progress(), Some(1.0));
    }

    #[test]
    fn a_new_row_is_stamped_and_lands_first() {
        let task = Task::new(1, "a.iso", "/tmp");
        assert!(task.added > 1_700_000_000);
    }

    #[test]
    fn the_average_speed_is_what_came_in_over_the_active_time() {
        // #2782: 10 MiB in 4 s of active time, whatever the pauses were.
        assert_eq!(
            average_rate(10 * 1024 * 1024, 4_000),
            Some(2.5 * 1024.0 * 1024.0)
        );
        // Unmeasured either way: nothing in, or no active time yet.
        assert_eq!(average_rate(0, 4_000), None);
        assert_eq!(average_rate(1024, 0), None);

        let mut task = Task::new(1, "a.iso", "/tmp");
        assert_eq!(task.average_rate(), None);
        task.done = 2_000;
        task.active_ms = 2_000;
        assert_eq!(task.average_rate(), Some(1000.0));
        assert_eq!(rate(1000), "1.0 KB/s");
    }

    /// #2674: bits are decimal, as lines are sold; whole Kbit/s under a
    /// megabit, one decimal after. A file's size keeps its bytes.
    #[test]
    fn speeds_read_in_bits_when_asked() {
        assert_eq!(rate_in(1000, false), "1.0 KB/s");
        assert_eq!(rate_in(0, true), "0 Kbit/s");
        assert_eq!(rate_in(25_000, true), "200 Kbit/s");
        assert_eq!(rate_in(1_250_000, true), "10.0 Mbit/s");
        assert_eq!(rate_in(125_000_000, true), "1.0 Gbit/s");
        assert_eq!(rate_in(1_250_000, false), "1.2 MB/s");
    }

    #[test]
    fn age_reads_in_the_largest_unit() {
        let now = now_seconds();
        assert_eq!(ago(now), "just now");
        assert_eq!(ago(now - 120), "2 minutes ago");
        assert_eq!(ago(now - 3 * 3600), "3 hours ago");
        assert_eq!(ago(now - 2 * 86_400), "2 days ago");
    }

    #[test]
    fn categories_follow_the_extension() {
        assert_eq!(Category::of("x.MKV"), Category::Video);
        assert_eq!(Category::of("x.tar.gz"), Category::Compressed);
        assert_eq!(Category::of("no-extension"), Category::Other);
    }

    /// #2433: the time taken line shows only what is known, in the dialogs'
    /// own formats ("6 min 12 sec", the speed following the bits-or-bytes
    /// setting).
    #[test]
    fn the_time_taken_line_shows_only_what_is_known() {
        assert_eq!(taken_line(0, Some(2_097_152.0)), None);
        assert_eq!(time_taken(372_000), "6 min 12 sec");
        assert_eq!(time_taken(14_000), "14 sec");
        assert_eq!(time_taken(3_720_000), "1 hour(s) 2 min");
        let alone = taken_line(372_000, None).unwrap();
        assert_eq!(alone, "Time taken: 6 min 12 sec");
        let both = taken_line(372_000, Some(2_097_152.0)).unwrap();
        assert!(both.contains("6 min 12 sec"), "{both}");
        assert!(both.contains("2.1 MB/s"), "{both}");

        let mut task = Task::new(1, "a.iso", "/tmp");
        assert_eq!(task.time_taken(), None);
        task.active_ms = 372_000;
        assert_eq!(task.time_taken().as_deref(), Some("6 min 12 sec"));
    }

    #[test]
    fn time_left_reads_in_the_largest_unit() {
        assert_eq!(eta(100, 10), Some("10 seconds".into()));
        assert_eq!(eta(600, 10), Some("1 minute".into()));
        assert_eq!(eta(0, 0), None);
    }

    #[test]
    fn segment_bar_maps_real_ranges_to_cells() {
        let mut task = Task::new(1, "a.bin", "/tmp");
        task.size = Some(120);
        task.done = 60;
        // Two cells' worth done in the first half, nothing in the second.
        task.segments = vec![
            Segment { start: 0, cursor: 60, end: 60 },
            Segment { start: 60, cursor: 60, end: 120 },
        ];
        assert_eq!(task.segment_fills(4), vec![1.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn segment_bar_falls_back_to_whole_file_progress() {
        let mut task = Task::new(1, "a.bin", "/tmp");
        task.size = Some(100);
        task.done = 50;
        // No segments (paused after a restart): the old even fill returns.
        assert_eq!(task.segment_fills(4), vec![1.0, 1.0, 0.0, 0.0]);

        task.segments = vec![Segment { start: 0, cursor: 100, end: 100 }];
        assert_eq!(task.segment_fills(4), vec![1.0; 4]);
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// #2694: a download that failed for a reason that may pass starts again by
    /// itself, as often as Options allows, and the row says so; never after a
    /// failure that won't pass, and 0 is off.
    #[test]
    fn only_a_passing_failure_starts_again_and_only_so_often() {
        let now = Instant::now();
        let plan = |limit, retried, transient| plan_retry(limit, retried, transient, None, now);

        let first = plan(3, 0, true).expect("a passing failure is tried again");
        assert_eq!((first.try_no, first.of), (1, 3));
        assert_eq!(first.at, now + Duration::from_secs(16));
        assert_eq!(plan(3, 2, true).unwrap().try_no, 3);
        assert_eq!(plan(3, 3, true), None, "its tries are used up");
        assert_eq!(plan(0, 0, true), None, "off");
        assert_eq!(plan(3, 0, false), None, "a missing file is not tried again");
    }

    /// #2694: the wait follows the engine's own policy — 16 s, then 30 s — and
    /// a busy server's Retry-After wins.
    #[test]
    fn the_wait_matches_the_engine() {
        use mdm_engine::download::{NetKind, download_retry_wait};
        let lost = mdm_engine::Error::Net {
            kind: NetKind::Lost,
            cause: "lab".into(),
        };
        for try_no in 1..=6 {
            assert_eq!(
                retry_delay(try_no, None),
                download_retry_wait(&lost, try_no),
                "try {try_no}"
            );
        }
        assert_eq!(retry_delay(1, Some(5)), Duration::from_secs(5));
        assert_eq!(retry_delay(1, Some(600)), Duration::from_secs(60), "a minute at most");
    }

    /// #2694: the row counts the seconds down in the words the original uses,
    /// and it keeps "Exit when all downloads finish" waiting.
    #[test]
    fn a_retrying_row_says_so_and_is_not_done() {
        let now = Instant::now();
        let mut task = Task::new(1, "a.iso", "/tmp");
        task.status = Status::Failed;
        assert_eq!(task.retry_text(now), None);
        assert!(!task.is_pending(), "a failed row alone is done");

        task.retry = Some(RetrySoon {
            at: now + Duration::from_millis(4_200),
            try_no: 2,
            of: 3,
        });
        assert_eq!(
            task.retry_text(now).as_deref(),
            Some("Retrying in 5 s (2 of 3)")
        );
        assert!(task.is_pending());
    }

    /// #2687: a running file download's connections can be changed; a
    /// finished one, a torrent, a video or gallery helper or an aria2 row's
    /// has none to change, and the box keeps the number between 1 and Options'
    /// limit.
    #[test]
    fn a_file_download_shows_and_clamps_its_connections() {
        let mut task = Task::new(1, "a.iso", "/tmp");
        assert_eq!(task.connections_now(8), Some((8, 8)));
        task.own_connections = Some(3);
        assert_eq!(task.connections_now(8), Some((3, 8)));
        task.own_connections = Some(99);
        assert_eq!(task.connections_now(8), Some((8, 8)), "never past the limit");
        task.own_connections = Some(0);
        assert_eq!(task.connections_now(8), Some((1, 8)), "nor below one");
        task.own_connections = Some(3);

        task.status = Status::Done;
        assert_eq!(task.connections_now(8), None, "a finished download");
        task.status = Status::Paused;
        task.torrent_id = Some(4);
        assert_eq!(task.connections_now(8), None, "a torrent");
        task.torrent_id = None;
        task.video_id = Some(5);
        assert_eq!(task.connections_now(8), None, "a video helper");
        task.video_id = None;
        task.gallery_id = Some(6);
        assert_eq!(task.connections_now(8), None, "a gallery helper");
        task.gallery_id = None;
        task.aria2_gid = Some("gid".into());
        assert_eq!(task.connections_now(8), None, "an aria2 transfer");
    }

    #[test]
    fn own_request_connections_win_and_only_file_downloads_are_editable() {
        let mut task = Task::new(1, "a.iso", "/tmp");
        assert!(task.request_editable());
        task.own_connections = Some(4);
        task.own.connections = Some(2);
        assert_eq!(task.connections_now(8), Some((2, 8)));
        task.status = Status::Done;
        assert!(!task.request_editable(), "finished");
        task.status = Status::Paused;
        for what in 0..4 {
            let mut other = task.clone();
            match what {
                0 => other.video_id = Some(1),
                1 => other.gallery_id = Some(1),
                2 => other.torrent_id = Some(1),
                _ => other.aria2_gid = Some("gid".into()),
            }
            assert!(!other.request_editable(), "{what}");
        }
    }
}

#[cfg(test)]
mod priority_tests {
    use super::*;

    #[test]
    fn priority_sorts_before_age() {
        let mut normal = Task::new(1, "a.bin", "/tmp");
        normal.added = 100;
        normal.priority = 0;
        let mut high = Task::new(2, "b.bin", "/tmp");
        high.added = 200; // newer, but high priority
        high.priority = 1;

        let mut rows = vec![&normal, &high];
        rows.sort_by_key(|t| (std::cmp::Reverse(t.priority), t.added, t.id));
        assert_eq!(rows[0].id, 2, "high priority goes first regardless of age");
        assert_eq!(rows[1].id, 1);
    }

    /// Redownload is for a file download that isn't running: never a torrent,
    /// a video or gallery helper, an aria2 transfer, or one still moving bytes.
    #[test]
    fn redownload_is_only_for_settled_file_downloads() {
        for status in [Status::Paused, Status::Done, Status::Failed] {
            let mut task = Task::new(1, "a.bin", "/downloads");
            task.source = "https://site.test/a.bin".into();
            task.status = status;
            assert!(task.can_redownload(), "{status:?}");
        }
        let mut running = Task::new(1, "a.bin", "/downloads");
        running.source = "https://site.test/a.bin".into();
        running.status = Status::Running;
        assert!(!running.can_redownload(), "active");

        let mut torrent = Task::new(1, "a.torrent", "/downloads");
        torrent.source = "magnet:?xt=urn:btih:abc".into();
        torrent.status = Status::Done;
        torrent.torrent_hash = Some("abc".into());
        assert!(!torrent.can_redownload(), "torrent");

        for clear in 0..3 {
            let mut other = Task::new(1, "a.bin", "/downloads");
            other.source = "https://site.test/a.bin".into();
            other.status = Status::Done;
            match clear {
                0 => other.video_id = Some(1),
                1 => other.gallery_id = Some(1),
                _ => other.aria2_gid = Some("gid".into()),
            }
            assert!(!other.can_redownload(), "helper/remote");
        }
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    #[test]
    fn drag_carries_only_finished_rows_and_follows_the_selection() {
        let dir = std::path::Path::new("/downloads");
        let done = |id: u64, name: &str| {
            let mut task = Task::new(id, name, dir);
            task.status = Status::Done;
            task
        };
        let mut running = Task::new(3, "half.iso", dir);
        running.status = Status::Running;
        let tasks = vec![
            done(1, "report 2026.pdf"),
            done(2, "song #1.mp3"),
            running,
            done(4, "report 2026.pdf"),
        ];
        // Dragging a row that is in the selection carries the whole selection's
        // finished files, in list order and once each.
        assert_eq!(
            drag_files(&tasks, 2, &[1, 2, 3, 4]),
            vec![dir.join("report 2026.pdf"), dir.join("song #1.mp3")]
        );
        // Dragging a row outside the selection carries only that row.
        assert_eq!(
            drag_files(&tasks, 1, &[2]),
            vec![dir.join("report 2026.pdf")]
        );
        // An unfinished row carries nothing.
        assert!(drag_files(&tasks, 3, &[3]).is_empty());
    }

    #[test]
    fn drag_entries_keep_only_files_still_on_disk() {
        let root = std::env::temp_dir().join(format!("mdm-drag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("folder")).unwrap();
        std::fs::write(root.join("file.bin"), b"x").unwrap();
        let entries = drag_entries(&[
            root.join("file.bin"),
            root.join("folder"),
            root.join("gone.bin"),
        ]);
        assert_eq!(
            entries,
            vec![(root.join("file.bin"), false), (root.join("folder"), true)]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::*;

    #[test]
    fn single_file_reveals_the_file_and_torrents_reveal_the_folder() {
        let file = Task::new(1, "clip.mp4", "/Users/x/Downloads");
        assert!(!file.is_folder_download());
        assert_eq!(file.reveal_target(), PathBuf::from("/Users/x/Downloads/clip.mp4"));

        let mut torrent = Task::new(2, "Show", "/Users/x/Downloads/Show");
        torrent.torrent_id = Some(7);
        assert!(torrent.is_folder_download());
        assert_eq!(torrent.reveal_target(), PathBuf::from("/Users/x/Downloads/Show"));

        let mut by_hash = Task::new(3, "Release", "/Users/x/Downloads/Release");
        by_hash.torrent_hash = Some("abc".into());
        assert_eq!(by_hash.reveal_target(), PathBuf::from("/Users/x/Downloads/Release"));
    }
}
