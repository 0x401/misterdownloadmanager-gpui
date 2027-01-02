//! What the program remembers about how to download.
//!
//! Small on purpose: only the settings that change what a download does are
//! here so far — where it saves, and how many connections it may open. The
//! other pages of the settings window keep their own values as they are built.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::queue::Schedule;
use serde_json::{Map, Value};

use crate::task::Category;
use crate::torrent::Encryption;

/// This program's own settings, beside the original's `downloads.json`.
/// Only what the original has no field for lives here: everything both
/// programs keep is read from and written to the shared list's `settings`.
const FILE: &str = "gpui.json";

/// Connections a download may open, and what the two ends of the range mean.
pub const MIN_CONNECTIONS: u32 = 1;
pub const MAX_CONNECTIONS: u32 = 32;
pub const DEFAULT_CONNECTIONS: u32 = 8;

/// How many downloads run at once, and the ends of that range.
pub const MIN_ACTIVE: u32 = 1;
pub const MAX_ACTIVE: u32 = 8;
pub const DEFAULT_ACTIVE: u32 = 3;

/// The speed limits the settings offer, in bytes per second; 0 is no limit.
pub const SPEED_CHOICES: [u64; 5] = [0, 1_000_000, 5_000_000, 10_000_000, 50_000_000];

/// A category that saves somewhere of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryRule {
    pub category: Category,
    pub dir: PathBuf,
}

/// How downloads reach the network (Options → Proxy / Socks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    None,
    #[default]
    System,
    Manual,
    Pac,
}

/// The proxy choices the engine already understands, kept as plain text so
/// they survive a restart. `mdm-jobs` turns these into `Options::proxy`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxySettings {
    pub mode: ProxyMode,
    /// `http://host:port`, `socks5h://host:port`, `socks4://host:port`, …
    pub url: String,
    pub user: String,
    pub password: String,
    /// Which schemes go through the manual proxy.
    pub http: bool,
    pub https: bool,
    /// The PAC script's source, used when `mode` is `Pac`.
    pub script: String,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            // Upstream #2730: "Use system settings" is the default; "No
            // proxy/socks" is a direct connection chosen on purpose.
            mode: ProxyMode::System,
            url: String::new(),
            user: String::new(),
            password: String::new(),
            http: true,
            https: true,
            script: String::new(),
        }
    }
}

impl ProxySettings {
    /// Whether the chosen mode has enough to work with.
    pub fn ready(&self) -> bool {
        match self.mode {
            ProxyMode::None | ProxyMode::System => true,
            ProxyMode::Manual => {
                let Some((scheme, rest)) = self.url.split_once("://") else {
                    return false;
                };
                let Some((host, port)) = rest.split_once(':') else {
                    return false;
                };
                !scheme.is_empty()
                    && !host.is_empty()
                    && port.parse::<u16>().is_ok()
                    && (self.http || self.https)
            }
            ProxyMode::Pac => self.script.contains("FindProxyForURL"),
        }
    }
}

/// A shipped category the user changed in Options → Save to (#93): a name,
/// other file types, or deleted. What it leaves as `None` still follows the
/// shipped value; the folder lives in `rules`, under the category's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltinCategoryEdit {
    /// Stable key of the shipped category, e.g. `video`.
    pub category: String,
    /// The name as typed, when it differs from the shipped one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// File types as the Options field shows them, when edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<String>,
    /// The sites it takes files from, as typed (#385; None: every site).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sites: Option<String>,
    /// Hidden from the sidebar and Options, and takes no new files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where a new download saves.
    pub save_to: PathBuf,
    /// How many connections one download may open.
    pub max_connections: u32,
    /// How many downloads run at the same time; the rest wait in the list.
    pub max_active: u32,
    /// Bytes per second for the whole program; 0 is no limit.
    pub speed_limit: u64,
    /// Options → General → "Keep download statistics" (#2434): each download
    /// that finishes, fails or is removed before finishing adds a line to the
    /// statistics record ([`crate::stats`]), which the Statistics page reads.
    /// On by default.
    #[serde(default = "on_by_default")]
    pub stats_record: bool,
    /// Show speeds in bits per second (Kbit/s, Mbit/s, Gbit/s) instead of
    /// KB/s and MB/s (#2674). Speed limits stay in KBytes/s.
    #[serde(default)]
    pub speed_bits: bool,
    /// The original's Options → Downloads, in its own order: whether a
    /// download's progress window opens, and starts minimized. This build has
    /// no separate progress window; both are kept so the original's saved
    /// choices travel through `downloads.json` unchanged.
    #[serde(default = "on_by_default")]
    pub show_progress: bool,
    #[serde(default)]
    pub show_progress_minimized: bool,
    /// Show the "Download complete" dialog when a download finishes.
    #[serde(default = "on_by_default")]
    pub show_complete: bool,
    /// The original's `#741`: windows MDM opens by itself wait while a
    /// full-screen app, a presentation or the locked screen is on.
    #[serde(default = "on_by_default")]
    pub hold_popups: bool,
    /// With "Show start download dialog" off: add without starting.
    #[serde(default)]
    pub only_add_to_queue: bool,
    /// Start a download behind the New Task dialog once its name and folder
    /// are known (MDM's own; off by default).
    #[serde(default)]
    pub start_immediately: bool,
    /// MDM's own: parse torrent and video links while they are typed or
    /// pasted into the new-task dialog. Off by default (Thunder parses after
    /// 立即下载 is pressed); on brings the old automatic parsing back.
    #[serde(default)]
    pub add_auto_parse: bool,
    /// The new-task dialog's save folder dropdown: recently used folders,
    /// newest first, listed after the folder set in `save_to` (MDM's own).
    #[serde(default)]
    pub recent_add_dirs: Vec<PathBuf>,
    /// Video category's smart subfolder: a single video file whose name names
    /// a series and an episode (`Show.S01E32.mp4`) saves into a subfolder
    /// named after the series, one level under the Video category's folder.
    /// Off by default.
    #[serde(default)]
    pub video_series_folders: bool,
    /// The original's queue-panel choices: this build has no separate panel,
    /// but the choices are kept for its own `downloads.json`.
    #[serde(default = "on_by_default")]
    pub queue_panel_later: bool,
    #[serde(default = "on_by_default")]
    pub queue_panel_batch: bool,
    /// Ignore a file's modification time when deciding whether a download
    /// can carry on from its part file.
    #[serde(default)]
    pub ignore_mtime: bool,
    /// Options → Connection: "Retries when a download fails" (#2694). How many
    /// times a download that failed for a reason that may pass (the network, a
    /// busy or unreachable server, a timeout; never a missing file, a refused
    /// sign-in or a full disk) starts again by itself, a short wait apart, and
    /// goes on from where it stopped. 0 is off, which is the original's default.
    #[serde(default)]
    pub retry_failed: u32,
    /// Options → Downloads: "Exit MDM when all downloads finish" (#2487). Once
    /// a download finishes and nothing is left to download, MDM exits; a
    /// finished torrent that only shares doesn't keep it open. Off.
    #[serde(default)]
    pub exit_when_all_done: bool,
    /// Options → Downloads: continue downloads and torrents that were running
    /// when MDM last closed (#3979). Off by default: rows saved running come
    /// back paused until this is turned on.
    #[serde(default)]
    pub resume_running_on_start: bool,
    /// What to do when a download's address is already listed: 0 ask, 1 add
    /// with a numbered name, 2 overwrite, 3 use the one already there.
    #[serde(default)]
    pub duplicate_action: u8,
    /// User-Agent for downloads added by hand; empty follows the engine's
    /// automatic one (the default browser's).
    #[serde(default)]
    pub user_agent: String,
    /// The sound for each event, in the order the original's Options → Sounds
    /// lists them: a download completes, a download fails, the queue starts,
    /// the queue stops or finishes. On with an empty file plays nothing.
    #[serde(default = "default_sounds")]
    pub sounds: [(bool, String); 4],
    /// Unpack an archive when its download finishes.
    pub auto_extract: bool,
    /// Keep the archive file beside the folder it was unpacked into.
    pub keep_archive: bool,
    /// Where an archive's contents go (Options → Archives): 0 a folder named
    /// after it when it holds several things, 1 always one, 2 straight into
    /// the archive's folder.
    #[serde(default)]
    pub extract_subfolder: u8,
    /// Test an archive after its download completes (Options → Archives).
    #[serde(default = "default_test_archives")]
    pub test_archives: bool,
    /// Only test archives up to this many GB.
    #[serde(default = "default_test_gb")]
    pub test_archives_gb: u32,
    /// 7-Zip's program, when one was chosen; empty finds it.
    #[serde(default)]
    pub seven_zip_path: String,
    /// Archive passwords tried in order, one per line.
    #[serde(default)]
    pub archive_passwords: String,
    /// When the scheduled task starts all downloads, as Unix seconds.
    #[serde(default)]
    pub schedule_at: Option<u64>,
    /// The richer per-queue schedule kept for restoring the full Scheduler.
    #[serde(default)]
    pub schedule: Schedule,
    /// Folders for categories that do not go to `save_to`.
    pub rules: Vec<CategoryRule>,
    /// Categories created from `--categories` / `MDM_CATEGORIES`, which route
    /// their extensions to a folder of their own.
    #[serde(default)]
    pub custom_categories: Vec<crate::custom_categories::CustomCategory>,
    /// Edits to the shipped categories: renamed, re-typed or deleted.
    #[serde(default)]
    pub builtin_categories: Vec<BuiltinCategoryEdit>,
    /// Per-site overrides for User-Agent, headers, browser-like requests and
    /// the proxy (`mdm_ipc::siterules::SiteRule`, the shared shape).
    #[serde(default)]
    pub site_rules: Vec<mdm_ipc::siterules::SiteRule>,
    /// Per-server connection counts (Options → Connection → Exceptions),
    /// matched in order, as upstream keeps them beside the site rules.
    #[serde(default)]
    pub conn_exceptions: Vec<(String, u32)>,
    /// Sites Logins: (site/path, user, password/token), most specific wins.
    #[serde(default)]
    pub site_logins: Vec<crate::credentials::SiteLogin>,
    /// Route supported file-host links through the user's Debrid accounts.
    #[serde(default = "default_debrid_on")]
    pub debrid_on: bool,
    /// The Debrid accounts, in priority order.
    #[serde(default)]
    pub debrid_accounts: Vec<crate::credentials::DebridAccount>,
    /// Sites whose downloads the browser keeps (space-separated patterns).
    #[serde(default = "default_excluded_sites")]
    pub excluded_sites: String,
    /// The file types the browser may start by itself (Options → File types).
    #[serde(default = "default_auto_types")]
    pub auto_types: String,
    /// Whole addresses the browser keeps, one per line (Options → File types).
    #[serde(default)]
    pub excluded_addresses: Vec<String>,
    /// Every download goes to the general folder, whatever its category
    /// (Options → Save to).
    #[serde(default)]
    pub one_folder: bool,
    /// Files smaller than this many KB stay with the browser (File types).
    #[serde(default)]
    pub capture_min_kb: u64,
    /// How downloads reach the network.
    pub proxy: ProxySettings,
    /// The window's last place and size: `(x, y, width, height)` in logical
    /// pixels. None until the window has been moved or resized once.
    pub window: Option<(f32, f32, f32, f32)>,
    /// The appearance the person picked with the sidebar's theme button:
    /// `Some(true)` dark, `Some(false)` light, `None` follow the system.
    /// Saved in `gpui.json` so the choice survives a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_mode: Option<bool>,
    /// Start checks the user turned off with "Don't show this again" (#2544):
    /// a check's id (`helpers`).
    #[serde(default)]
    pub start_checks_off: Vec<String>,
    /// Let programs on this computer list and control downloads through the
    /// command channel (the automation API, the CLI and MCP).
    #[serde(default)]
    pub automation_api: bool,
    /// Serve the remote-control page on the local network.
    #[serde(default)]
    pub remote_on: bool,
    /// The port the remote-control page listens on.
    #[serde(default = "default_remote_port")]
    pub remote_port: u16,
    /// An address to listen on; empty means every local network address.
    #[serde(default)]
    pub remote_listen: String,
    /// Answer aria2's JSON-RPC, so programs made for aria2 hand downloads to us.
    #[serde(default)]
    pub aria2_on: bool,
    /// The port aria2's programs try first (6800).
    #[serde(default = "default_aria2_port")]
    pub aria2_port: u16,
    /// Also listen on the remote control's local network addresses.
    #[serde(default)]
    pub aria2_network: bool,
    /// Allow web pages of other sites to call the RPC (AriaNg in a browser tab).
    #[serde(default)]
    pub aria2_pages: bool,
    /// The `token:` secret every caller must send. Filled on first enable.
    #[serde(default)]
    pub aria2_token: String,
    /// Options → General (#2661): a finished file deleted with its download
    /// is deleted for good, never sent to the Recycle Bin (the Trash). Off:
    /// it goes to the bin where its drive has one. The delete question says
    /// which, either way.
    #[serde(default)]
    pub delete_for_good: bool,
    /// Start with the computer. On macOS this is a LaunchAgent; portable
    /// installs can't register one, so the setting is ignored there.
    pub launch_on_startup: bool,
    /// Embed a video's chapters into the saved file (needs ffmpeg). The video
    /// picker mirrors this when it opens; changing it here applies to the next
    /// video started.
    #[serde(default)]
    pub video_chapters: bool,
    /// Split a video into one file per chapter instead of one file with them.
    #[serde(default)]
    pub video_split_chapters: bool,
    /// The file a video is saved in (#2667): the last one chosen in the
    /// picker, offered again for the next video and a playlist, and used by
    /// the browser's quality menu. MP4 when never chosen.
    #[serde(default)]
    pub video_container: mdm_tools::video::Container,
    /// Download video from a page → a playlist's File names (#2653): the
    /// template its videos were last named with. `{title}`, the title alone
    /// as before templates.
    #[serde(default = "default_playlist_name_template")]
    pub playlist_name_template: String,
    /// The last Subtitles choice (#68, #2670): offered again for the next
    /// video or playlist.
    #[serde(default)]
    pub video_subs: mdm_tools::video::Subs,
    /// Options → Sites Logins → Cookies for video sites (#229, #2691): the
    /// browser whose cookies yt-dlp reads on this computer (its own name:
    /// `firefox`, `chrome`...; empty: off), its profile (a name or a folder),
    /// or [`VIDEO_COOKIES_FILE`], the cookie file `video_cookies_file` names.
    #[serde(default)]
    pub video_cookies: String,
    #[serde(default)]
    pub video_cookies_profile: String,
    /// The person's own cookie file (Netscape `cookies.txt` or a JSON export),
    /// only ever read; empty: none.
    #[serde(default)]
    pub video_cookies_file: String,
    /// The user's own trackers, added to every new public torrent (#1959).
    #[serde(default)]
    pub torrent_extra_trackers: Vec<String>,
    /// Torrent settings → Banned peers (#2738): addresses torrents never
    /// connect to (a peer banned from a torrent's Peers tab lands here).
    #[serde(default)]
    pub torrent_banned: Vec<String>,
    /// Torrent settings → "Watch this folder for .torrent files" (#2738):
    /// empty (the default): none. Each .torrent new there is added.
    #[serde(default)]
    pub torrent_watch_dir: String,
    /// … "Add them without asking": straight to the save folder, started,
    /// instead of Add torrent for each (off by default).
    #[serde(default)]
    pub torrent_watch_quiet: bool,
    /// Keep sharing a finished torrent (Options → Torrent settings). Since
    /// #2577 it applies once the person was asked ([`Self::shares_finished`]).
    #[serde(default = "on_by_default")]
    pub torrent_keep_sharing: bool,
    /// The question "Keep sharing?" was answered, or sharing was switched in
    /// Torrent settings (#2577): until then a finished torrent waits, not
    /// shared, and the question comes up. False in lists saved before it too,
    /// so everyone is asked once.
    #[serde(default)]
    pub torrent_share_asked: bool,
    /// Torrent settings → "Use at most half of my upload speed" (#2577): the
    /// upload of all torrents together stays under half the connection's
    /// measured upload speed ([`crate::sharecap`]). On by default; the
    /// person's own upload limit, when lower, wins.
    #[serde(default = "on_by_default")]
    pub torrent_upload_auto: bool,
    /// The upload speeds measured, one per network
    /// ([`crate::sharecap::Measured`]), so a known network isn't measured
    /// again for a day.
    #[serde(default)]
    pub torrent_upload_measured: Vec<crate::sharecap::Measured>,
    /// Torrent settings → "Pause sharing on metered connections" (#2577):
    /// mobile data, a phone's hotspot, a Wi-Fi marked as metered. On by
    /// default; macOS isn't told, so nothing counts as metered there.
    #[serde(default = "on_by_default")]
    pub torrent_metered_pause: bool,
    /// Accept connections from other peers.
    #[serde(default = "on_by_default")]
    pub torrent_incoming: bool,
    /// Add torrent's "Create a folder for this torrent", as it was last left
    /// for a torrent of several files (#3083): on by default, as the original
    /// ships it; off, the next ones go straight into Save to.
    #[serde(default = "on_by_default")]
    pub torrent_create_folder: bool,
    /// Torrent settings → "Leave magnet links to another program" (#2669):
    /// off by default. On, the browser add-on leaves magnet links to the
    /// browser (the shared capture rules read this key) and MDM stops making
    /// itself the system's magnet handler; .torrent files stay as the switch
    /// above has them.
    #[serde(default)]
    pub torrent_no_magnets: bool,
    /// Add torrent → Excluded names (#2696): file names a torrent's files are
    /// matched against (`*.lnk`, `*.exe`), one a line; those start unticked.
    #[serde(default)]
    pub torrent_excluded: Vec<String>,
    /// Ask the router to forward the listening port (UPnP).
    #[serde(default = "on_by_default")]
    pub torrent_upnp: bool,
    /// The port to listen on; 0 picks one at each start.
    #[serde(default)]
    pub torrent_port: u16,
    /// BitTorrent over UDP beside TCP, as many peers use.
    #[serde(default = "on_by_default")]
    pub torrent_utp: bool,
    /// Find peers without trackers.
    #[serde(default = "on_by_default")]
    pub torrent_dht: bool,
    /// Tell the local network which torrents we have.
    #[serde(default = "on_by_default")]
    pub torrent_lsd: bool,
    /// Stop the torrent engine when no torrent is running.
    #[serde(default = "on_by_default")]
    pub torrent_stop_idle: bool,
    /// A blocklist's address (empty: none).
    #[serde(default)]
    pub torrent_blocklist: String,
    /// Open magnet links and .torrent files with MDM, where the system lets a
    /// program say so.
    #[serde(default)]
    pub torrent_associations: bool,
    /// Send peer-to-peer traffic through the manual SOCKS5 proxy, as upstream
    /// does. HTTP proxies are ignored: UDP trackers and DHT would bypass them.
    #[serde(default)]
    pub torrent_proxy: bool,
    /// Torrent settings → Encryption (#2654, #3131): connections to peers
    /// encrypted when the peer can (Prefer, the original's default), always
    /// (Require: plain peers refused) or never. Changed here, it takes effect
    /// on the connections made from then on.
    #[serde(default = "default_torrent_encryption")]
    pub torrent_encryption: Encryption,
    /// Stop sharing a finished torrent at this ratio (in percent) and/or after
    /// this many minutes. Since upstream #2577 the ratio limit is on by
    /// default at 1.00, as the guard rail that keeps a finished torrent from
    /// uploading forever; a list saved before keeps its own switches.
    #[serde(default = "on_by_default")]
    pub torrent_stop_ratio_on: bool,
    #[serde(default = "default_torrent_ratio")]
    pub torrent_stop_ratio: u32,
    #[serde(default)]
    pub torrent_stop_minutes_on: bool,
    #[serde(default = "default_torrent_minutes")]
    pub torrent_stop_minutes: u32,
    /// Stop sharing once this many other seeds have the whole torrent
    /// (#2746): off by default, 2 when turned on.
    #[serde(default)]
    pub torrent_stop_seeds_on: bool,
    #[serde(default = "default_torrent_seeds")]
    pub torrent_stop_seeds: u32,
    /// Combined upload cap for every torrent, in KB/s. 0/unset means off.
    #[serde(default)]
    pub torrent_upload_on: bool,
    #[serde(default = "default_torrent_upload")]
    pub torrent_upload_kb: u32,
    /// Keep downloads from a browser's private window in the saved list.
    /// Off: they live in memory only and go away when the app closes.
    pub keep_private_downloads: bool,
    /// Keep running after the window is closed. On macOS the window hides in
    /// the menu-bar icon's app; downloads keep going either way.
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// Minimize hides the window in the notification area instead of leaving
    /// it minimized in the Dock, as the original has it. On macOS the yellow
    /// button is detected through AppKit's `isMiniaturized` state and the
    /// main window is closed to the menu-bar icon; without this the window
    /// stays in the Dock.
    #[serde(default = "on_by_default")]
    pub minimize_to_tray: bool,
    /// Offer a link copied to the clipboard for download (the original's
    /// General page, on by default there).
    #[serde(default = "on_by_default")]
    pub clipboard_autostart: bool,
    /// Let the browser extension hand downloads over at all (the capture rules
    /// the native host reads). Off keeps every download in the browser.
    #[serde(default = "on_by_default")]
    pub advanced_integration: bool,
    /// The browsers to capture downloads from: each one's name on the General
    /// page, and whether it hands its downloads over (`BROWSERS` in order).
    #[serde(default = "default_browsers")]
    pub browsers: Vec<(String, bool)>,
    /// The original's Options → Downloads → "Show start download dialog": a
    /// download the browser hands over opens the Add sheet first — its file
    /// name and folder there to change — and starts only on Start download.
    /// Off, it joins the list and starts at once, as a script's add does.
    #[serde(default = "on_by_default")]
    pub show_start_dialog: bool,
    /// The download button the extension shows over videos.
    #[serde(default = "on_by_default")]
    pub video_panel: bool,
    /// The sites that button stays off (space-separated, `*.example.com`).
    #[serde(default)]
    pub video_panel_sites: String,
    /// Its size: Compact (the round form over every video), Full (its words
    /// wherever they fit); neither is Automatic.
    #[serde(default)]
    pub video_panel_compact: bool,
    #[serde(default)]
    pub video_panel_full: bool,
    /// Its scale in percent, one of `mdm_ipc::capture::VIDEO_PANEL_SCALES`.
    #[serde(default = "default_video_panel_scale")]
    pub video_panel_scale: u16,
    /// Also take the files the browser would open itself (a PDF in its viewer,
    /// an MP3 in its player), not only what it downloads.
    #[serde(default = "on_by_default")]
    pub capture_opened: bool,
    /// The global shortcut that shows or hides the window (`Cmd+U`,
    /// `Ctrl+Alt+D`…), empty when none is set.
    #[serde(default)]
    pub show_hide_hotkey: String,
    /// The interface's language, a catalog's code (`zh-hans`, `de`…). `None`
    /// follows the system's own display language; English when none matches.
    #[serde(default)]
    pub lang: Option<String>,
}

/// The download panels' button size, the original's three choices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoPanelSize {
    /// The round form in a feed and over a small player, its words over a big
    /// one: what neither of the other two is.
    Automatic,
    /// Its words wherever they fit.
    Full,
    /// Only the round form, over every video.
    Compact,
}

impl VideoPanelSize {
    /// Its name in the dialog, as the original's three choices read.
    pub fn caption(self) -> &'static str {
        match self {
            VideoPanelSize::Automatic => "Automatic",
            VideoPanelSize::Full => "Full",
            VideoPanelSize::Compact => "Compact",
        }
    }
}

/// The events Options → Sounds lists, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundEvent {
    /// A download completes.
    Done,
    /// A download fails.
    Failed,
    /// Work starts in the download queue.
    QueueStarted,
    /// The queue stops, or every download in it finishes.
    QueueStopped,
}

impl SoundEvent {
    /// Its row in [`Settings::sounds`].
    pub fn index(self) -> usize {
        match self {
            SoundEvent::Done => 0,
            SoundEvent::Failed => 1,
            SoundEvent::QueueStarted => 2,
            SoundEvent::QueueStopped => 3,
        }
    }
}

/// Settings that are on unless turned off, as the original has them.
fn on_by_default() -> bool {
    true
}

/// The browsers Options → General lists, in its order: the original's own
/// shipped list (`BROWSERS` in its settings), kept as it is so a list both
/// programs share never changes under either of them.
pub const BROWSERS: [&str; 12] = [
    "Apple Safari",
    "Brave Browser",
    "Floorp",
    "Google Chrome",
    "Internet Explorer",
    "LibreWolf",
    "Microsoft Edge",
    "Microsoft Edge Legacy",
    "Mozilla Firefox",
    "Opera",
    "Waterfox",
    "Zen Browser",
];

/// Every browser of the list, captured from, as a new list has it.
fn default_browsers() -> Vec<(String, bool)> {
    BROWSERS.iter().map(|name| ((*name).to_owned(), true)).collect()
}

/// The download panels' button at its own size, as the original's dialog has
/// it until another is chosen.
fn default_video_panel_scale() -> u16 {
    mdm_ipc::capture::clean_video_panel_scale(100)
}

/// The original tests an archive once its download completes.
fn default_test_archives() -> bool {
    true
}

/// ...up to this many gigabytes, as its Archives page has it.
fn default_test_gb() -> u32 {
    4
}

/// No sound until one is chosen for an event, as the original has it.
fn default_sounds() -> [(bool, String); 4] {
    Default::default()
}

pub fn default_remote_port() -> u16 {
    mdm_remote::PORT
}

pub fn default_aria2_port() -> u16 {
    mdm_aria2::PORT
}

/// The template a playlist's videos are named with at first (#2653).
pub fn default_playlist_name_template() -> String {
    mdm_tools::playlist::TEMPLATE.to_owned()
}

pub fn default_torrent_ratio() -> u32 {
    100
}

pub fn default_torrent_minutes() -> u32 {
    60
}

pub fn default_torrent_seeds() -> u32 {
    2
}

pub fn default_torrent_upload() -> u32 {
    100
}

/// Encrypted connections when the peer can, as the original ships it (#2654):
/// the engine's own default is plain only, which would drop the encryption
/// everybody else expects.
pub fn default_torrent_encryption() -> Encryption {
    Encryption::Prefer
}

/// Torrent settings → Encryption (#2654), in the original's list's order: the
/// value the settings keep in `gpui.json` (the engine's own spelling, which is
/// also the original's), and the words the page shows.
pub const ENCRYPTION_CHOICES: [(&str, Encryption); 3] = [
    ("prefer", Encryption::Prefer),
    ("require", Encryption::Require),
    ("disabled", Encryption::Disabled),
];

/// The [`ENCRYPTION_CHOICES`] value `e` is.
pub fn encryption_choice(e: Encryption) -> &'static str {
    ENCRYPTION_CHOICES
        .iter()
        .find(|(_, policy)| *policy == e)
        .map(|(value, _)| *value)
        .unwrap_or("prefer")
}

/// The policy [`ENCRYPTION_CHOICES`]'s `value` means (anything else: Prefer,
/// the original's own fallback).
pub fn encryption_of(value: &str) -> Encryption {
    ENCRYPTION_CHOICES
        .iter()
        .find(|(choice, _)| *choice == value)
        .map(|(_, policy)| *policy)
        .unwrap_or(Encryption::Prefer)
}

/// Debrid routing is on by default, as upstream has it: it only affects links
/// whose host a configured account actually takes.
pub fn default_debrid_on() -> bool {
    true
}

/// Closing the window hides it in the menu bar instead of quitting, as on the
/// original. Existing lists that had this off keep their choice (the field is
/// written once the settings are saved).
pub fn default_close_to_tray() -> bool {
    true
}

/// Sites the browser keeps by default (system updates and such), as the
/// shared capture protocol names them.
pub fn default_excluded_sites() -> String {
    mdm_ipc::capture::DEFAULT_EXCLUDED_SITES.to_owned()
}

/// The file types the browser may start by itself, before anyone edits the
/// list: the original's own list.
pub fn default_auto_types() -> String {
    mdm_ipc::capture::DEFAULT_AUTO_TYPES.to_owned()
}

impl Settings {
    /// Stop handing this host's downloads to us, as the extension's toolbar
    /// button asks. Returns true when the list changed.
    pub fn exclude_site(&mut self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'))
            || self
                .excluded_sites
                .split_whitespace()
                .any(|p| p.eq_ignore_ascii_case(&host))
        {
            return false;
        }
        if !self.excluded_sites.is_empty() {
            self.excluded_sites.push(' ');
        }
        self.excluded_sites.push_str(&host);
        true
    }

    /// Undo the toolbar button: take this host off the list. Patterns that
    /// cover more than one host are left alone.
    pub fn include_site(&mut self, host: &str) -> bool {
        let before = self.excluded_sites.clone();
        self.excluded_sites = before
            .split_whitespace()
            .filter(|p| !p.eq_ignore_ascii_case(host.trim()))
            .collect::<Vec<_>>()
            .join(" ");
        before != self.excluded_sites
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_to: downloads_dir(),
            max_connections: DEFAULT_CONNECTIONS,
            max_active: DEFAULT_ACTIVE,
            speed_limit: 0,
            show_progress: true,
            show_progress_minimized: false,
            show_complete: true,
            hold_popups: true,
            only_add_to_queue: false,
            start_immediately: false,
            add_auto_parse: false,
            recent_add_dirs: Vec::new(),
            video_series_folders: false,
            queue_panel_later: true,
            queue_panel_batch: true,
            ignore_mtime: false,
            retry_failed: 0,
            exit_when_all_done: false,
            resume_running_on_start: false,
            duplicate_action: 0,
            user_agent: String::new(),
            sounds: default_sounds(),
            auto_extract: false,
            keep_archive: true,
            extract_subfolder: 0,
            test_archives: default_test_archives(),
            test_archives_gb: default_test_gb(),
            seven_zip_path: String::new(),
            archive_passwords: String::new(),
            schedule_at: None,
            schedule: Schedule::default(),
            rules: Vec::new(),
            custom_categories: Vec::new(),
            builtin_categories: Vec::new(),
            site_rules: Vec::new(),
            conn_exceptions: Vec::new(),
            site_logins: Vec::new(),
            debrid_on: default_debrid_on(),
            debrid_accounts: Vec::new(),
            excluded_sites: default_excluded_sites(),
            auto_types: default_auto_types(),
            excluded_addresses: Vec::new(),
            one_folder: false,
            capture_min_kb: 0,
            proxy: ProxySettings::default(),
            window: None,
            dark_mode: None,
            start_checks_off: Vec::new(),
            delete_for_good: false,
            launch_on_startup: false,
            stats_record: true,
            speed_bits: false,
            video_chapters: false,
            video_split_chapters: false,
            video_container: mdm_tools::video::Container::Mp4,
            playlist_name_template: default_playlist_name_template(),
            video_subs: mdm_tools::video::Subs::default(),
            video_cookies: String::new(),
            video_cookies_profile: String::new(),
            video_cookies_file: String::new(),
            torrent_extra_trackers: Vec::new(),
            torrent_banned: Vec::new(),
            torrent_watch_dir: String::new(),
            torrent_watch_quiet: false,
            torrent_keep_sharing: true,
            torrent_share_asked: false,
            torrent_upload_auto: true,
            torrent_upload_measured: Vec::new(),
            torrent_metered_pause: true,
            torrent_incoming: true,
            torrent_create_folder: true,
            torrent_no_magnets: false,
            torrent_excluded: Vec::new(),
            torrent_upnp: true,
            torrent_port: 0,
            torrent_utp: true,
            torrent_dht: true,
            torrent_lsd: true,
            torrent_stop_idle: true,
            torrent_blocklist: String::new(),
            torrent_associations: false,
            torrent_proxy: false,
            torrent_stop_ratio_on: true,
            torrent_stop_ratio: default_torrent_ratio(),
            torrent_stop_minutes_on: false,
            torrent_stop_minutes: default_torrent_minutes(),
            torrent_stop_seeds_on: false,
            torrent_stop_seeds: default_torrent_seeds(),
            torrent_upload_on: false,
            torrent_upload_kb: default_torrent_upload(),
            torrent_encryption: default_torrent_encryption(),
            keep_private_downloads: false,
            close_to_tray: default_close_to_tray(),
            minimize_to_tray: true,
            clipboard_autostart: true,
            advanced_integration: true,
            browsers: default_browsers(),
            show_start_dialog: true,
            video_panel: true,
            video_panel_sites: String::new(),
            video_panel_compact: false,
            video_panel_full: false,
            video_panel_scale: default_video_panel_scale(),
            capture_opened: true,
            show_hide_hotkey: String::new(),
            automation_api: false,
            remote_on: false,
            remote_port: default_remote_port(),
            remote_listen: String::new(),
            aria2_on: false,
            aria2_port: default_aria2_port(),
            aria2_network: false,
            aria2_pages: false,
            aria2_token: String::new(),
            lang: None,
        }
    }
}

impl Settings {
    /// The user's edit for a shipped category, if there is one.
    pub fn builtin_edit(&self, key: &str) -> Option<&BuiltinCategoryEdit> {
        self.builtin_categories.iter().find(|e| e.category == key)
    }

    /// A shipped category the user marked deleted takes no new files.
    pub fn builtin_deleted(&self, key: &str) -> bool {
        self.builtin_edit(key).is_some_and(|e| e.deleted)
    }

    /// The name shown for a built-in category: the user's, or the shipped one.
    pub fn category_name(&self, category: Category) -> String {
        self.builtin_edit(category.key())
            .and_then(|e| e.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| category.label().to_owned())
    }

    /// The file types a built-in category takes, as edited in Options.
    pub fn category_types(&self, category: Category) -> Vec<String> {
        const PARSE: fn(&str) -> Vec<String> = |text| {
            text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                .filter_map(|part| {
                    let ext = part.trim().trim_start_matches('.').to_ascii_lowercase();
                    (!ext.is_empty()).then_some(ext)
                })
                .collect()
        };
        if let Some(types) = self.builtin_edit(category.key()).and_then(|e| e.types.as_ref()) {
            return PARSE(types);
        }
        category
            .shipped_types()
            .iter()
            .map(|ext| (*ext).to_owned())
            .collect()
    }

    /// The sites a built-in category is limited to, as Options writes them
    /// (#385); empty: every site.
    pub fn builtin_sites(&self, category: Category) -> Vec<String> {
        self.builtin_edit(category.key())
            .and_then(|e| e.sites.as_deref())
            .map(crate::custom_categories::split_sites)
            .unwrap_or_default()
    }

    /// Which built-in category a file belongs to after the user's edits, when
    /// no site is known: categories limited to sites take nothing (`#385`).
    pub fn category_of(&self, name: &str) -> Category {
        self.category_of_site(name, None)
    }

    /// Which built-in category a file from `host` belongs to after the user's
    /// edits: a category limited to sites takes its file types only from
    /// those hosts, so a category made for one site leaves the same file type
    /// from another to the category it would have gone to anyway (#385).
    pub fn category_of_site(&self, name: &str, host: Option<&str>) -> Category {
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        for category in Category::ALL {
            if self.builtin_deleted(category.key()) {
                continue;
            }
            let sites = self.builtin_sites(category);
            if !sites.is_empty()
                && !host.is_some_and(|h| {
                    sites
                        .iter()
                        .any(|pattern| crate::custom_categories::site_matches(pattern, h))
                })
            {
                continue;
            }
            let hit = self.category_types(category).into_iter().any(|pattern| {
                match pattern.strip_suffix('*') {
                    Some(prefix) => ext.starts_with(prefix),
                    None => ext == pattern,
                }
            });
            if hit {
                return category;
            }
        }
        Category::Other
    }

    /// `max_connections`, kept inside the range the engine accepts.
    pub fn connections(&self) -> u32 {
        self.max_connections.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS)
    }

    /// The file to play for `event`, when that event's sound is on and one
    /// was chosen. An empty file plays nothing.
    pub fn sound(&self, event: SoundEvent) -> Option<&str> {
        let (on, file) = &self.sounds[event.index()];
        (*on && !file.is_empty()).then_some(file.as_str())
    }

    /// `max_active`, kept inside the range the list can schedule.
    pub fn active(&self) -> usize {
        self.max_active.clamp(MIN_ACTIVE, MAX_ACTIVE) as usize
    }

    /// Where a file with this name should go when its site isn't known: its
    /// category's own folder when it has one, else the general one.
    pub fn destination_for(&self, name: &str) -> PathBuf {
        self.destination_for_site(name, None)
    }

    /// The folder a new download of `category` goes to here (#3051): the
    /// rule's own folder, or the general one.
    pub fn category_folder(&self, category: Category) -> PathBuf {
        if self.one_folder {
            return self.save_to.clone();
        }
        self.rules
            .iter()
            .find(|rule| rule.category == category)
            .map(|rule| rule.dir.clone())
            .unwrap_or_else(|| self.save_to.clone())
    }

    /// Video category's smart subfolder for a single file whose name carries
    /// a series/episode marker: `<Video category folder>/<series>`, one level
    /// down. `None` when the option is off, the file does not belong to Video
    /// (a custom category with its own folder takes it first unless
    /// `one_folder` is on) or the name names no series.
    pub fn smart_video_destination(&self, name: &str, host: Option<&str>) -> Option<PathBuf> {
        if !self.video_series_folders {
            return None;
        }
        if !self.one_folder
            && let Some(custom) =
                crate::custom_categories::for_name_at(&self.custom_categories, name, host)
            && custom.folder.is_some()
        {
            return None;
        }
        if self.category_of_site(name, host) != Category::Video {
            return None;
        }
        let folder = crate::smart_folder::series_folder_name(name)?;
        Some(self.category_folder(Category::Video).join(folder))
    }

    /// Where a file from `host` should go (#385): the user's categories first
    /// (a category limited to sites only matches those), then the Video
    /// category's series subfolder when that option is on, then the built-in
    /// category's folder, else the general one.
    pub fn destination_for_site(&self, name: &str, host: Option<&str>) -> PathBuf {
        // One folder for everything: every category's own folder is kept for
        // when the switch is turned off again. Video's series subfolder still
        // sits one level under that one folder.
        if self.one_folder {
            return self
                .smart_video_destination(name, host)
                .unwrap_or_else(|| self.save_to.clone());
        }
        if let Some(custom) =
            crate::custom_categories::for_name_at(&self.custom_categories, name, host)
            && let Some(folder) = &custom.folder
        {
            return folder.clone();
        }
        if let Some(folder) = self.smart_video_destination(name, host) {
            return folder;
        }
        let category = self.category_of_site(name, host);
        self.rules
            .iter()
            .find(|rule| rule.category == category)
            .map(|rule| rule.dir.clone())
            .unwrap_or_else(|| self.save_to.clone())
    }

    /// Sends a category to `dir`, or back to the general folder with `None`.
    pub fn set_rule(&mut self, category: Category, dir: Option<PathBuf>) {
        self.rules.retain(|rule| rule.category != category);
        if let Some(dir) = dir {
            self.rules.push(CategoryRule { category, dir });
        }
    }

    /// The speed limit as the engine wants it: `None` when there is none.
    pub fn speed_limit_bytes(&self) -> Option<u64> {
        (self.speed_limit > 0).then_some(self.speed_limit)
    }

    /// Does a link to `file_name` copied to the clipboard get offered for
    /// download? Read as the original reads it: the file types File types
    /// takes, but never the browser-only ones a bare `*` would drag in.
    pub fn clipboard_offers(&self, file_name: &str) -> bool {
        mdm_ipc::capture::clipboard_type(&self.auto_types, file_name)
    }

    /// Does the browser `name` hand its downloads over? A browser the list
    /// does not name is captured from, as the original's capture rules have it.
    pub fn browser_captured(&self, name: &str) -> bool {
        self.browsers
            .iter()
            .all(|(listed, on)| listed != name || *on)
    }

    /// The video panel's size as the dialog's three choices: Compact, Full, or
    /// Automatic when neither is on.
    pub fn video_panel_size(&self) -> VideoPanelSize {
        if self.video_panel_compact {
            VideoPanelSize::Compact
        } else if self.video_panel_full {
            VideoPanelSize::Full
        } else {
            VideoPanelSize::Automatic
        }
    }

    /// The size a choice sets, the two flags being one choice.
    pub fn set_video_panel_size(&mut self, size: VideoPanelSize) {
        self.video_panel_compact = size == VideoPanelSize::Compact;
        self.video_panel_full = size == VideoPanelSize::Full;
    }

    /// Options → Sites Logins → Cookies for video sites (#229): the browser
    /// whose cookies yt-dlp reads, with its profile; None for off or a file.
    pub fn video_cookies(&self) -> Option<mdm_tools::proc::BrowserCookies> {
        if self.video_cookies == VIDEO_COOKIES_FILE {
            return None;
        }
        mdm_tools::proc::BrowserCookies::new(&self.video_cookies, &self.video_cookies_profile)
    }

    /// Options → Sites Logins → Cookies for video sites → From a file (#2691):
    /// the file, when that is the choice and one is named.
    pub fn video_cookies_file(&self) -> Option<PathBuf> {
        let file = self.video_cookies_file.trim();
        (self.video_cookies == VIDEO_COOKIES_FILE && !file.is_empty())
            .then(|| PathBuf::from(file))
    }

    /// The Sites Logins entry that covers `url`, most specific first.
    pub fn site_login(&self, url: &url::Url) -> Option<&crate::credentials::SiteLogin> {
        crate::credentials::site_login(&self.site_logins, url)
    }

    /// The next free Debrid account id.
    pub fn next_debrid_id(&self) -> u64 {
        self.debrid_accounts
            .iter()
            .map(|a| a.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
}

/// [`Settings::video_cookies`]'s value for Cookies for video sites → From a
/// file (#2691).
pub const VIDEO_COOKIES_FILE: &str = "file";

/// The name a browser goes by in the interface, from yt-dlp's own spelling
/// (`firefox`, `chrome`...), as upstream's `browser_label` writes it.
pub fn cookie_browser_label(name: &str) -> &'static str {
    match name {
        "firefox" => "Firefox",
        "chrome" => "Chrome",
        "edge" => "Edge",
        "brave" => "Brave",
        "opera" => "Opera",
        "vivaldi" => "Vivaldi",
        "chromium" => "Chromium",
        "whale" => "Whale",
        "safari" => "Safari",
        _ => "?",
    }
}

/// `~/Downloads`, the folder a first run saves to.
pub fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Downloads")
}

/// The settings both programs keep live in the original's `downloads.json`
/// (`settings`); what only this program has — the window's place, the theme,
/// its own labels' language — lives here, beside it.
impl Settings {
    /// What the site rules and connection exceptions give a download from
    /// `url` (`mdm_ipc::siterules::for_url`, the rule the original and the
    /// command line use).
    pub fn site_settings(&self, url: &url::Url) -> mdm_ipc::siterules::Applied {
        mdm_ipc::siterules::for_url(&self.site_rules, &self.conn_exceptions, url)
    }

    /// The peers banned by hand (Torrent settings → Banned peers), as
    /// addresses; a line that isn't one is left out.
    pub fn banned_peers(&self) -> Vec<std::net::IpAddr> {
        self.torrent_banned
            .iter()
            .filter_map(|a| a.trim().parse().ok())
            .collect()
    }

    /// Finished torrents go on sharing by themselves: "Keep sharing" is on
    /// and the person was asked (#2577), or chose it in Torrent settings.
    /// Until then a finished torrent waits for the answer, not shared.
    pub fn shares_finished(&self) -> bool {
        self.torrent_keep_sharing && self.torrent_share_asked
    }

    /// Torrent settings' upload limit for all torrents together, bytes/s
    /// (None: off).
    pub fn torrent_upload_limit(&self) -> Option<u64> {
        self.torrent_upload_on
            .then_some(u64::from(self.torrent_upload_kb.max(1)) * 1024)
    }

    /// The shared values as the original spells them, but only where this
    /// program's value differs from the one already saved there: an untouched
    /// setting is never rewritten, so a value of the original's that this
    /// program has no field for can't be lost.
    pub fn shared_patch(&self, current: &Map<String, Value>) -> Map<String, Value> {
        let mut out = Map::new();
        macro_rules! put {
            ($($key:literal => $value:expr),* $(,)?) => {
                $(
                    let value = serde_json::json!($value);
                    if current.get($key) != Some(&value) {
                        out.insert($key.to_owned(), value);
                    }
                )*
            };
        }
        put!(
            "max_connections" => self.max_connections,
            "show_progress" => self.show_progress,
            "show_progress_minimized" => self.show_progress_minimized,
            "show_complete" => self.show_complete,
            "hold_popups" => self.hold_popups,
            "only_add_to_queue" => self.only_add_to_queue,
            "start_immediately" => self.start_immediately,
            "add_auto_parse" => self.add_auto_parse,
            "queue_panel_later" => self.queue_panel_later,
            "queue_panel_batch" => self.queue_panel_batch,
            "ignore_mtime" => self.ignore_mtime,
            "retry_failed" => self.retry_failed,
            "exit_when_all_done" => self.exit_when_all_done,
            "duplicate_action" => self.duplicate_action,
            "user_agent" => &self.user_agent,
            "delete_for_good" => self.delete_for_good,
            "launch_on_startup" => self.launch_on_startup,
            "automation_api" => self.automation_api,
            "remote_on" => self.remote_on,
            "remote_port" => self.remote_port,
            "remote_listen" => &self.remote_listen,
            "close_to_tray" => self.close_to_tray,
            "minimize_to_tray" => self.minimize_to_tray,
            "clipboard_autostart" => self.clipboard_autostart,
            // The capture rules the browser extension's native host reads from
            // this same file, a change applying to the next download.
            "advanced_integration" => self.advanced_integration,
            "browsers" => &self.browsers,
            "show_start_dialog" => self.show_start_dialog,
            "video_panel" => self.video_panel,
            "video_panel_sites" => &self.video_panel_sites,
            "video_panel_compact" => self.video_panel_compact,
            "video_panel_full" => self.video_panel_full,
            "video_panel_scale" => self.video_panel_scale,
            "capture_opened" => self.capture_opened,
            "show_hide_hotkey" => &self.show_hide_hotkey,
            // Upstream saves `keep_private_downloads` under its old key.
            "keep_private_list" => self.keep_private_downloads,
            "one_folder" => self.one_folder,
            "speed_bits" => self.speed_bits,
            "video_chapters" => self.video_chapters,
            "video_split_chapters" => self.video_split_chapters,
            "video_container" => self.video_container,
            "video_cookies" => &self.video_cookies,
            "video_cookies_profile" => &self.video_cookies_profile,
            "video_cookies_file" => &self.video_cookies_file,
            "debrid_on" => self.debrid_on,
            "auto_types" => &self.auto_types,
            "excluded_sites" => &self.excluded_sites,
            "excluded_addresses" => &self.excluded_addresses,
            "capture_min_kb" => self.capture_min_kb,
            "sounds" => &self.sounds,
            "test_archives" => self.test_archives,
            "test_archives_gb" => self.test_archives_gb,
            "extract_subfolder" => self.extract_subfolder,
            "seven_zip_path" => &self.seven_zip_path,
            // `archive_passwords` is a keychain reference in the original's
            // file, but plain text here: writing ours would break its lookup,
            // and reading its as ours would put a reference in the UI.
            "stats_record" => self.stats_record,
            "torrent_keep_sharing" => self.torrent_keep_sharing,
            "torrent_share_asked" => self.torrent_share_asked,
            "torrent_upload_auto" => self.torrent_upload_auto,
            "torrent_upload_measured" => &self.torrent_upload_measured,
            "torrent_metered_pause" => self.torrent_metered_pause,
            "torrent_incoming" => self.torrent_incoming,
            "torrent_create_folder" => self.torrent_create_folder,
            "torrent_no_magnets" => self.torrent_no_magnets,
            "torrent_upnp" => self.torrent_upnp,
            "torrent_port" => self.torrent_port,
            "torrent_utp" => self.torrent_utp,
            "torrent_dht" => self.torrent_dht,
            "torrent_lsd" => self.torrent_lsd,
            "torrent_stop_idle" => self.torrent_stop_idle,
            "torrent_blocklist" => &self.torrent_blocklist,
            // Its `Option<bool>` is saved as `torrent_handler`, which the
            // browser's capture rules read from this same file.
            "torrent_handler" => self.torrent_associations,
            "torrent_proxy" => self.torrent_proxy,
            "torrent_stop_ratio_on" => self.torrent_stop_ratio_on,
            "torrent_stop_ratio" => self.torrent_stop_ratio,
            "torrent_stop_minutes_on" => self.torrent_stop_minutes_on,
            "torrent_stop_minutes" => self.torrent_stop_minutes,
            "torrent_stop_seeds_on" => self.torrent_stop_seeds_on,
            "torrent_stop_seeds" => self.torrent_stop_seeds,
            "torrent_upload_on" => self.torrent_upload_on,
            "torrent_upload_kb" => self.torrent_upload_kb,
            "torrent_encryption" => self.torrent_encryption,
            "torrent_extra_trackers" => &self.torrent_extra_trackers,
            "language" => &self.lang,
            // Site rules and exceptions are kept in this program's own file:
            // the original stores a rule's proxy password in the keychain,
            // while this program keeps its rules as plain text, so neither
            // overwrites the other's.
        );
        // The speed limiter: two keys there, one here (bytes per second, 0 is
        // no limit). With it off, the original's number is kept for later.
        let on = self.speed_limit > 0;
        let kb = if on {
            self.speed_limit.div_ceil(1024)
        } else {
            current.get("speed_limit_kb").and_then(Value::as_u64).unwrap_or(10)
        };
        put!("speed_limit_on" => on, "speed_limit_kb" => kb);

        // The folders: the original keeps them as `category_dirs`, one
        // `[category, folder]` per category, General's being the main folder.
        // Only the categories this program manages are written; the original's
        // own (Torrents, the user's) are left where they are.
        let mut dirs: Vec<Value> = current
            .get("category_dirs")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|entry| {
                        entry
                            .get(0)
                            .and_then(Value::as_str)
                            .is_none_or(|key| upstream_category(key).is_none())
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let mut mine: Vec<(&str, &Path)> = vec![("General", self.save_to.as_path())];
        for rule in &self.rules {
            mine.push((upstream_key(rule.category), rule.dir.as_path()));
        }
        for (key, dir) in mine {
            dirs.push(serde_json::json!([key, dir.to_string_lossy()]));
        }
        let dirs = Value::Array(dirs);
        if current.get("category_dirs") != Some(&dirs) {
            out.insert("category_dirs".to_owned(), dirs);
        }
        out
    }

    /// Takes the original's values for the settings both programs keep.
    pub fn apply_shared(&mut self, shared: &Map<String, Value>) {
        macro_rules! same {
            ($($key:literal => $field:ident),* $(,)?) => {
                $(
                    if let Some(value) = shared.get($key) {
                        if let Ok(value) = serde_json::from_value(value.clone()) {
                            self.$field = value;
                        }
                    }
                )*
            };
        }
        same!(
            "max_connections" => max_connections,
            "show_progress" => show_progress,
            "show_progress_minimized" => show_progress_minimized,
            "show_complete" => show_complete,
            "hold_popups" => hold_popups,
            "only_add_to_queue" => only_add_to_queue,
            "start_immediately" => start_immediately,
            "add_auto_parse" => add_auto_parse,
            "queue_panel_later" => queue_panel_later,
            "queue_panel_batch" => queue_panel_batch,
            "ignore_mtime" => ignore_mtime,
            "retry_failed" => retry_failed,
            "exit_when_all_done" => exit_when_all_done,
            "duplicate_action" => duplicate_action,
            "user_agent" => user_agent,
            "delete_for_good" => delete_for_good,
            "launch_on_startup" => launch_on_startup,
            "automation_api" => automation_api,
            "remote_on" => remote_on,
            "remote_port" => remote_port,
            "remote_listen" => remote_listen,
            "close_to_tray" => close_to_tray,
            "minimize_to_tray" => minimize_to_tray,
            "clipboard_autostart" => clipboard_autostart,
            "advanced_integration" => advanced_integration,
            "browsers" => browsers,
            "show_start_dialog" => show_start_dialog,
            "video_panel" => video_panel,
            "video_panel_sites" => video_panel_sites,
            "video_panel_compact" => video_panel_compact,
            "video_panel_full" => video_panel_full,
            "video_panel_scale" => video_panel_scale,
            "capture_opened" => capture_opened,
            "show_hide_hotkey" => show_hide_hotkey,
            "one_folder" => one_folder,
            "speed_bits" => speed_bits,
            "video_chapters" => video_chapters,
            "video_split_chapters" => video_split_chapters,
            "video_container" => video_container,
            "video_cookies" => video_cookies,
            "video_cookies_profile" => video_cookies_profile,
            "video_cookies_file" => video_cookies_file,
            "debrid_on" => debrid_on,
            "auto_types" => auto_types,
            "excluded_sites" => excluded_sites,
            "excluded_addresses" => excluded_addresses,
            "capture_min_kb" => capture_min_kb,
            "sounds" => sounds,
            "test_archives" => test_archives,
            "test_archives_gb" => test_archives_gb,
            "extract_subfolder" => extract_subfolder,
            "seven_zip_path" => seven_zip_path,
            "stats_record" => stats_record,
            "torrent_keep_sharing" => torrent_keep_sharing,
            "torrent_share_asked" => torrent_share_asked,
            "torrent_upload_auto" => torrent_upload_auto,
            "torrent_upload_measured" => torrent_upload_measured,
            "torrent_metered_pause" => torrent_metered_pause,
            "torrent_incoming" => torrent_incoming,
            "torrent_create_folder" => torrent_create_folder,
            "torrent_no_magnets" => torrent_no_magnets,
            "torrent_upnp" => torrent_upnp,
            "torrent_port" => torrent_port,
            "torrent_utp" => torrent_utp,
            "torrent_dht" => torrent_dht,
            "torrent_lsd" => torrent_lsd,
            "torrent_stop_idle" => torrent_stop_idle,
            "torrent_blocklist" => torrent_blocklist,
            // `torrent_associations` is `Option<bool>` there: handled below.
            "torrent_proxy" => torrent_proxy,
            "torrent_stop_ratio_on" => torrent_stop_ratio_on,
            "torrent_stop_ratio" => torrent_stop_ratio,
            "torrent_stop_minutes_on" => torrent_stop_minutes_on,
            "torrent_stop_minutes" => torrent_stop_minutes,
            "torrent_stop_seeds_on" => torrent_stop_seeds_on,
            "torrent_stop_seeds" => torrent_stop_seeds,
            "torrent_upload_on" => torrent_upload_on,
            "torrent_upload_kb" => torrent_upload_kb,
            "torrent_encryption" => torrent_encryption,
            "torrent_extra_trackers" => torrent_extra_trackers,
        );
        if let Some(value) = shared.get("language") {
            if value.is_null() {
                self.lang = None;
            } else if let Some(code) = value.as_str() {
                self.lang = Some(code.to_owned());
            }
        }
        let torrent = shared
            .get("torrent_handler")
            .or_else(|| shared.get("torrent_associations"))
            .and_then(Value::as_bool);
        if let Some(value) = torrent {
            self.torrent_associations = value;
        }
        if let Some(value) = shared.get("keep_private_list").and_then(Value::as_bool) {
            self.keep_private_downloads = value;
        }
        // The speed limiter, back into one number.
        let on = shared
            .get("speed_limit_on")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.speed_limit = if on {
            shared
                .get("speed_limit_kb")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .saturating_mul(1024)
        } else {
            0
        };
        // The folders: General's is where a new download saves, the others are
        // the categories' own.
        if let Some(entries) = shared.get("category_dirs").and_then(Value::as_array) {
            for entry in entries {
                let (Some(key), Some(dir)) = (
                    entry.get(0).and_then(Value::as_str),
                    entry.get(1).and_then(Value::as_str),
                ) else {
                    continue;
                };
                let dir = PathBuf::from(dir);
                match upstream_category(key) {
                    Some(Category::Other) | None => self.save_to = dir,
                    Some(category) => {
                        let rule = CategoryRule { category, dir };
                        match self.rules.iter_mut().find(|r| r.category == category) {
                            Some(existing) => *existing = rule,
                            None => self.rules.push(rule),
                        }
                    }
                }
            }
        }
    }
}

/// The original's name for a category's folder in `category_dirs`.
fn upstream_key(category: Category) -> &'static str {
    match category {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Programs => "Programs",
        Category::Compressed => "Compressed",
        Category::Other => "General",
    }
}

/// That name back. None: a category this program has no row of its own for
/// (Torrents, one of the user's own).
fn upstream_category(key: &str) -> Option<Category> {
    match key {
        "General" => Some(Category::Other),
        "Video" => Some(Category::Video),
        "Music" => Some(Category::Music),
        "Documents" => Some(Category::Documents),
        "Programs" => Some(Category::Programs),
        "Compressed" => Some(Category::Compressed),
        _ => None,
    }
}

/// The file this program's own settings live in, beside the original's list.
pub fn path() -> PathBuf {
    crate::store::data_dir().join(FILE)
}

/// Reads the settings; a missing file is the defaults, and a broken one is
/// reported to the caller, which then keeps the defaults.
pub fn load_from(file: &Path) -> io::Result<Settings> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e),
    };
    let mut value: Value = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    // Older files kept a rule's number of connections in `site_rules` itself.
    // The shared shape keeps them in `conn_exceptions`; move them there once.
    if let Some(obj) = value.as_object_mut() {
        let mut moved: Vec<(String, u32)> = Vec::new();
        if let Some(rules) = obj.get_mut("site_rules").and_then(Value::as_array_mut) {
            for rule in rules.iter_mut() {
                let Some(map) = rule.as_object_mut() else { continue };
                let n = map
                    .remove("connections")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                if n > 0
                    && let Some(site) = map.get("site").and_then(Value::as_str)
                {
                    moved.push((site.to_owned(), n as u32));
                }
            }
        }
        if !moved.is_empty() {
            let list = obj
                .entry("conn_exceptions")
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Some(arr) = list.as_array_mut() {
                for (site, n) in moved {
                    if !arr.iter().any(|e| {
                        e.get(0).and_then(Value::as_str) == Some(site.as_str())
                    }) {
                        arr.push(serde_json::json!([site, n]));
                    }
                }
            }
        }
    }
    serde_json::from_value(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Writes the settings the same way the list is written: beside, then renamed.
pub fn save_to(file: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(settings)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let temp = file.with_extension("json.tmp");
    mdm_ipc::private_write(&temp, text.as_bytes())?;
    std::fs::rename(&temp, file)
}

/// The settings in the data folder.
pub fn load() -> io::Result<Settings> {
    let mut settings = load_from(&path())?;
    // The original's values are the ones both programs share, so they win over
    // this program's own copy of them.
    if let Some(shared) = crate::store::shared_settings() {
        settings.apply_shared(&shared);
    }
    Ok(settings)
}

/// Writes the settings to the data folder.
pub fn save(settings: &Settings) -> io::Result<()> {
    save_to(&path(), settings)?;
    // What both programs keep goes into the list's own `settings`, as a patch:
    // the original's other keys (and everything else in the file) stay as they
    // were.
    let current = crate::store::shared_settings().unwrap_or_default();
    crate::store::patch_shared_settings(&settings.shared_patch(&current))
}

/// The saved proxy choice, in the form the engine and yt-dlp expect. One
/// mapping for both, so a helper can't drift from an ordinary download.
pub fn engine_proxy(p: &ProxySettings) -> mdm_engine::Proxy {
    match p.mode {
        // Upstream #2730: "No proxy/socks" bypasses the system's and the
        // environment's proxy for downloads and helpers alike.
        ProxyMode::None => mdm_engine::Proxy::Direct,
        ProxyMode::System => mdm_engine::Proxy::System,
        ProxyMode::Manual => mdm_engine::Proxy::Manual {
            url: p.url.clone(),
            login: (!p.user.is_empty() || !p.password.is_empty())
                .then(|| (p.user.clone(), p.password.clone())),
            http: p.http,
            https: p.https,
        },
        ProxyMode::Pac => mdm_engine::Proxy::Pac {
            script: p.script.clone().into(),
        },
    }
}

/// The proxy for a download whose browser context carries `url` (#42): the
/// browser's own proxy. When it is the very same proxy as Options' manual one,
/// that choice's login is kept (#3996): browsers send a proxy's address
/// without its login.
pub fn browser_proxy(settings: &Settings, url: &str) -> ProxySettings {
    if let Some(same) = matching_manual_proxy(settings, url) {
        return same;
    }
    ProxySettings {
        mode: ProxyMode::Manual,
        url: url.to_owned(),
        http: true,
        https: true,
        ..Default::default()
    }
}

/// Options' manual proxy when it is the proxy `browser_url` names: same
/// scheme, host and port, no path or login in either. Compared as parsed
/// addresses; the address from Options is used throughout.
fn matching_manual_proxy(settings: &Settings, browser_url: &str) -> Option<ProxySettings> {
    let manual = &settings.proxy;
    if manual.mode != ProxyMode::Manual || manual.user.is_empty() {
        return None;
    }
    let browser = url::Url::parse(browser_url).ok()?;
    let ours = url::Url::parse(&manual.url).ok()?;
    // A SOCKS host is opaque to Url, so its DNS name may keep mixed case.
    let bare = |u: &url::Url| {
        u.username().is_empty()
            && u.password().is_none()
            && matches!(u.path(), "" | "/")
            && u.query().is_none()
            && u.fragment().is_none()
    };
    if !bare(&ours)
        || !bare(&browser)
        || ours.scheme() != browser.scheme()
        || ours.port_or_known_default() != browser.port_or_known_default()
        || !ours
            .host_str()?
            .eq_ignore_ascii_case(browser.host_str()?)
    {
        return None;
    }
    Some(ProxySettings {
        mode: ProxyMode::Manual,
        url: manual.url.clone(),
        user: manual.user.clone(),
        password: manual.password.clone(),
        http: true,
        https: true,
        script: String::new(),
    })
}

/// Keep yt-dlp on the same proxy as MDM's downloads. The stock app shares
/// this with its helpers on every settings tick; without it a video look-up,
/// a playlist listing or a fresh yt-dlp run goes straight to the network even
/// when Options says otherwise.
pub fn share_helpers(settings: &Settings) {
    mdm_tools::proc::set_proxy(engine_proxy(&settings.proxy));
    // Options → Sites Logins → Cookies for video sites (#229, #2691): the
    // browser's cookies, or the person's own cookie file, read only by the
    // helpers' runs (each gets a private site-filtered copy).
    mdm_tools::proc::set_browser_cookies(settings.video_cookies());
    mdm_tools::cookiefile::set_chosen(settings.video_cookies_file());
    // The current browsers' User-Agent list and the sites' own picks, kept in
    // the tools folder (#2559): without this, a look-up still tries the
    // built-in list but never remembers what worked, nor refreshes the list.
    mdm_tools::agents::use_tools_folder();
    crate::task::set_speed_bits(settings.speed_bits);
    mdm_tools::video::set_chapters(settings.video_chapters);
    mdm_tools::video::set_split_chapters(settings.video_split_chapters);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluding_and_including_a_site() {
        let mut settings = Settings::default();
        assert!(!settings.excluded_sites.contains("example.org"));
        assert!(settings.exclude_site("Example.Org"));
        assert!(
            settings
                .excluded_sites
                .split_whitespace()
                .any(|p| p == "example.org")
        );
        // Adding the same host twice is a no-op.
        assert!(!settings.exclude_site("example.org"));
        assert!(settings.include_site("example.org"));
        assert!(
            !settings
                .excluded_sites
                .split_whitespace()
                .any(|p| p == "example.org")
        );
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("mdm-settings-{}", std::process::id()));
        let file = dir.join("settings.json");
        let _ = std::fs::remove_dir_all(&dir);

        let settings = Settings {
            save_to: PathBuf::from("/tmp/somewhere"),
            max_connections: 12,
            max_active: 2,
            speed_limit: 5_000_000,
            show_progress: false,
            show_progress_minimized: true,
            show_complete: false,
            hold_popups: false,
            only_add_to_queue: true,
            start_immediately: true,
            add_auto_parse: false,
            recent_add_dirs: vec![PathBuf::from("/tmp/somewhere-else")],
            video_series_folders: true,
            queue_panel_later: false,
            queue_panel_batch: false,
            ignore_mtime: true,
            retry_failed: 3,
            exit_when_all_done: true,
            duplicate_action: 2,
            user_agent: "Mozilla/5.0 (test)".into(),
            sounds: default_sounds(),
            auto_extract: true,
            keep_archive: false,
            extract_subfolder: 2,
            test_archives: false,
            test_archives_gb: 8,
            seven_zip_path: "/usr/local/bin/7z".into(),
            archive_passwords: "one\ntwo".into(),
            schedule_at: Some(1_700_000_000),
            schedule: Schedule::default(),
            rules: Vec::new(),
            custom_categories: Vec::new(),
            builtin_categories: Vec::new(),
            site_rules: Vec::new(),
            conn_exceptions: Vec::new(),
            site_logins: Vec::new(),
            debrid_on: default_debrid_on(),
            debrid_accounts: Vec::new(),
            excluded_sites: default_excluded_sites(),
            auto_types: default_auto_types(),
            excluded_addresses: vec!["https://example.org/invoice".into()],
            one_folder: true,
            capture_min_kb: 50,
            proxy: ProxySettings::default(),
            window: Some((100.0, 80.0, 1180.0, 760.0)),
            dark_mode: Some(true),
            delete_for_good: true,
            launch_on_startup: true,
            stats_record: false,
            speed_bits: true,
            video_chapters: true,
            video_split_chapters: true,
            video_container: mdm_tools::video::Container::Mkv,
            playlist_name_template: "{number} - {title}".into(),
            video_subs: mdm_tools::video::Subs {
                langs: vec!["de".into()],
                automatic: false,
                embed: true,
            },
            video_cookies: "firefox".into(),
            video_cookies_profile: "default-release".into(),
            video_cookies_file: "/tmp/cookies.txt".into(),
            torrent_extra_trackers: vec!["udp://tracker.example.org:6969/announce".into()],
            torrent_banned: vec!["203.0.113.9".into()],
            torrent_watch_dir: "/tmp/watch".into(),
            torrent_watch_quiet: true,
            start_checks_off: vec!["helpers".into()],
            torrent_keep_sharing: false,
            torrent_share_asked: true,
            torrent_upload_auto: false,
            torrent_upload_measured: vec![crate::sharecap::Measured {
                network: "abc".into(),
                bps: 1_000_000,
                at: 10,
                bounded: false,
            }],
            torrent_metered_pause: false,
            torrent_incoming: false,
            torrent_create_folder: false,
            torrent_no_magnets: true,
            torrent_excluded: vec!["*.lnk".into()],
            torrent_upnp: false,
            torrent_port: 51413,
            torrent_utp: false,
            torrent_dht: false,
            torrent_lsd: false,
            torrent_stop_idle: true,
            torrent_blocklist: "https://example.org/blocklist.gz".into(),
            torrent_associations: true,
            torrent_proxy: true,
            torrent_stop_ratio_on: true,
            torrent_stop_ratio: 250,
            torrent_stop_minutes_on: true,
            torrent_stop_minutes: 90,
            torrent_stop_seeds_on: true,
            torrent_stop_seeds: 3,
            torrent_upload_on: true,
            torrent_upload_kb: 200,
            torrent_encryption: Encryption::Require,
            keep_private_downloads: true,
            close_to_tray: true,
            minimize_to_tray: false,
            clipboard_autostart: false,
            advanced_integration: false,
            browsers: vec![("Google Chrome".into(), false)],
            show_start_dialog: false,
            video_panel: false,
            video_panel_sites: "*.example.com".into(),
            video_panel_compact: true,
            video_panel_full: false,
            video_panel_scale: 120,
            capture_opened: false,
            show_hide_hotkey: "Cmd+Shift+M".into(),
            automation_api: true,
            remote_on: true,
            remote_port: 9123,
            remote_listen: "127.0.0.1".into(),
            aria2_on: true,
            aria2_port: 6801,
            aria2_network: true,
            aria2_pages: true,
            aria2_token: "0123456789abcdef".into(),
            resume_running_on_start: true,
            lang: Some("zh-hans".into()),
        };
        save_to(&file, &settings).expect("saved");
        assert_eq!(load_from(&file).expect("loaded"), settings);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_configs_with_the_simple_settings_switch_still_load() {
        let dir = std::env::temp_dir().join("mdm-settings-legacy-simple-flag");
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"{ "simple_settings": false, "max_connections": 7 }"#)
            .expect("write legacy settings");
        let loaded = load_from(&file).expect("legacy simple_settings key is ignored");
        assert_eq!(loaded.max_connections, 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let file = std::env::temp_dir().join("mdm-settings-none/settings.json");
        let settings = load_from(&file).expect("no error");
        assert_eq!(settings.max_connections, DEFAULT_CONNECTIONS);
        assert!(settings.save_to.ends_with("Downloads"));
    }

    #[test]
    fn connections_stay_inside_the_engines_range() {
        let mut settings = Settings::default();
        settings.max_connections = 0;
        assert_eq!(settings.connections(), MIN_CONNECTIONS);
        settings.max_connections = 999;
        assert_eq!(settings.connections(), MAX_CONNECTIONS);
    }

    #[test]
    fn at_least_one_download_runs() {
        let mut settings = Settings::default();
        settings.max_active = 0;
        assert_eq!(settings.active(), MIN_ACTIVE as usize);
        settings.max_active = 99;
        assert_eq!(settings.active(), MAX_ACTIVE as usize);
    }

    #[test]
    fn a_category_can_have_a_folder_of_its_own() {
        let mut settings = Settings::default();
        settings.save_to = PathBuf::from("/tmp/all");
        assert_eq!(settings.destination_for("a.mkv"), PathBuf::from("/tmp/all"));

        settings.set_rule(Category::Video, Some(PathBuf::from("/tmp/movies")));
        assert_eq!(
            settings.destination_for("a.mkv"),
            PathBuf::from("/tmp/movies")
        );
        // Another category still goes to the general folder.
        assert_eq!(settings.destination_for("b.pdf"), PathBuf::from("/tmp/all"));

        settings.set_rule(Category::Video, None);
        assert_eq!(settings.destination_for("a.mkv"), PathBuf::from("/tmp/all"));
    }

    #[test]
    fn zero_means_no_speed_limit() {
        let mut settings = Settings::default();
        assert_eq!(settings.speed_limit_bytes(), None);
        settings.speed_limit = 1_000_000;
        assert_eq!(settings.speed_limit_bytes(), Some(1_000_000));
    }

    #[test]
    fn proxy_settings_are_ready_only_when_usable() {
        let mut proxy = ProxySettings::default();
        assert!(proxy.ready()); // no proxy is a valid choice

        proxy.mode = ProxyMode::Manual;
        assert!(!proxy.ready());
        proxy.url = "localhost:8080".into();
        assert!(!proxy.ready()); // a scheme is needed
        proxy.url = "http://localhost:8080".into();
        assert!(proxy.ready());
        proxy.http = false;
        proxy.https = false;
        assert!(!proxy.ready()); // nowhere to send

        proxy.mode = ProxyMode::Pac;
        assert!(!proxy.ready());
        proxy.script = "function FindProxyForURL(u, h) { return 'DIRECT'; }".into();
        assert!(proxy.ready());
    }

    #[test]
    fn saved_proxy_becomes_the_engine_and_helper_choice() {
        let mut proxy = ProxySettings::default();
        assert_eq!(proxy.mode, ProxyMode::System, "the upstream default");
        assert_eq!(engine_proxy(&proxy), mdm_engine::Proxy::System);

        // #2730: No proxy/socks is a direct connection for downloads and helpers.
        proxy.mode = ProxyMode::None;
        assert_eq!(engine_proxy(&proxy), mdm_engine::Proxy::Direct);

        proxy.mode = ProxyMode::System;
        assert_eq!(engine_proxy(&proxy), mdm_engine::Proxy::System);

        proxy.mode = ProxyMode::Manual;
        proxy.url = "http://proxy.test:8080".into();
        proxy.user = "me".into();
        proxy.password = "secret".into();
        proxy.https = false;
        assert_eq!(
            engine_proxy(&proxy),
            mdm_engine::Proxy::Manual {
                url: "http://proxy.test:8080".into(),
                login: Some(("me".into(), "secret".into())),
                http: true,
                https: false,
            }
        );

        proxy.mode = ProxyMode::Pac;
        proxy.script = "function FindProxyForURL(u, h) { return 'DIRECT'; }".into();
        assert_eq!(
            engine_proxy(&proxy),
            mdm_engine::Proxy::Pac {
                script: "function FindProxyForURL(u, h) { return 'DIRECT'; }".into(),
            }
        );
    }

    #[test]
    fn proxy_settings_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("mdm-proxy-{}", std::process::id()));
        let file = dir.join("settings.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut settings = Settings::default();
        settings.proxy = ProxySettings {
            mode: ProxyMode::Manual,
            url: "socks5h://127.0.0.1:1080".into(),
            user: "me".into(),
            password: "secret".into(),
            http: false,
            https: true,
            script: String::new(),
        };
        save_to(&file, &settings).expect("saved");
        let loaded = load_from(&file).expect("loaded");
        assert_eq!(loaded.proxy, settings.proxy);
        assert_eq!(loaded.proxy.mode, ProxyMode::Manual);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edited_builtin_categories_route_files_and_survive_a_round_trip() {
        let mut settings = Settings::default();
        settings.builtin_categories.push(BuiltinCategoryEdit {
            category: "video".into(),
            name: Some("Films".into()),
            types: Some("MKV WEBM".into()),
            sites: None,
            deleted: false,
        });
        settings.builtin_categories.push(BuiltinCategoryEdit {
            category: "music".into(),
            name: None,
            types: None,
            sites: None,
            deleted: true,
        });
        assert_eq!(settings.category_name(Category::Video), "Films");
        assert_eq!(settings.category_of("clip.mkv"), Category::Video);
        assert_eq!(settings.category_of("track.mp3"), Category::Other);
        assert!(settings.builtin_deleted("music"));

        let dir = std::env::temp_dir().join(format!("mdm-categories-{}", std::process::id()));
        let file = dir.join("settings.json");
        let _ = std::fs::remove_dir_all(&dir);
        save_to(&file, &settings).expect("saved");
        let loaded = load_from(&file).expect("loaded");
        assert_eq!(loaded.builtin_categories, settings.builtin_categories);
        assert_eq!(loaded.category_of("clip.mkv"), Category::Video);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn video_series_subfolder_sits_under_the_video_category_folder() {
        let mut settings = Settings::default();
        settings.save_to = PathBuf::from("/tmp/all");
        settings.set_rule(Category::Video, Some(PathBuf::from("/tmp/video")));
        settings.video_series_folders = true;
        assert_eq!(
            settings.destination_for_site("庆余年.S01E32.1080p.mp4", None),
            PathBuf::from("/tmp/video/庆余年")
        );
        assert_eq!(
            settings.smart_video_destination("Show.Name.S01E05.mkv", None),
            Some(PathBuf::from("/tmp/video/Show Name"))
        );
        // Only Video files with a series marker take the extra folder.
        assert_eq!(
            settings.destination_for_site("report.pdf", None),
            PathBuf::from("/tmp/all")
        );
        assert_eq!(
            settings.destination_for_site("movie.2024.mp4", None),
            PathBuf::from("/tmp/video")
        );
        // Custom category folders take a file before Video does.
        settings.custom_categories.push(crate::custom_categories::CustomCategory {
            name: "Shows".into(),
            types: vec!["mp4".into()],
            sites: String::new(),
            folder: Some(PathBuf::from("/tmp/shows")),
        });
        assert_eq!(
            settings.destination_for_site("庆余年.S01E32.mp4", None),
            PathBuf::from("/tmp/shows")
        );
        settings.custom_categories.clear();
        // One folder for everything leaves Video's folder at the default, with
        // the series subfolder still one level under it.
        settings.one_folder = true;
        assert_eq!(
            settings.destination_for_site("庆余年.S01E32.mp4", None),
            PathBuf::from("/tmp/all/庆余年")
        );
        // Off keeps the Video category folder as before.
        settings.one_folder = false;
        settings.video_series_folders = false;
        assert_eq!(
            settings.destination_for_site("庆余年.S01E32.mp4", None),
            PathBuf::from("/tmp/video")
        );
    }

    /// #385: a built-in or custom category limited to sites takes its file
    /// types only from those hosts; another host falls back to the category
    /// it would have gone to anyway.
    #[test]
    fn a_category_can_be_limited_to_sites() {
        let mut settings = Settings::default();
        settings.save_to = PathBuf::from("/tmp/all");
        settings.builtin_categories.push(BuiltinCategoryEdit {
            category: "video".into(),
            name: None,
            types: None,
            sites: Some("clips.test *.media.test".into()),
            deleted: false,
        });
        assert_eq!(
            settings.destination_for_site("a.mkv", Some("clips.test")),
            PathBuf::from("/tmp/all")
        );
        assert_eq!(
            settings.category_of_site("a.mkv", Some("cdn.media.test")),
            Category::Video
        );
        assert_eq!(
            settings.category_of_site("a.mkv", Some("other.test")),
            Category::Other
        );
        settings.custom_categories.push(crate::custom_categories::CustomCategory {
            name: "Books".into(),
            types: vec!["pdf".into()],
            sites: "books.test".into(),
            folder: Some(PathBuf::from("/tmp/books")),
        });
        assert_eq!(
            settings.destination_for_site("a.pdf", Some("books.test")),
            PathBuf::from("/tmp/books")
        );
        assert_eq!(
            settings.destination_for_site("a.pdf", Some("other.test")),
            PathBuf::from("/tmp/all")
        );
    }

    /// The shared settings round-trip through the original's own spellings,
    /// and only what changed is written.
    #[test]
    fn shared_settings_round_trip() {
        let mut settings = Settings::default();
        settings.max_connections = 12;
        settings.close_to_tray = false;
        settings.keep_private_downloads = false;
        settings.speed_limit = 5 * 1024 * 1024;
        settings.lang = Some("de".into());
        settings.save_to = PathBuf::from("/tmp/Downloads");
        settings.rules.push(CategoryRule {
            category: Category::Music,
            dir: PathBuf::from("/tmp/Music"),
        });
        settings.torrent_port = 51413;
        settings.delete_for_good = true;
        // Values both programs already agree on: not written again.
        settings.torrent_extra_trackers = vec!["udp://x.test:80".into()];

        // What the original had: its own language key, a folder of its own for
        // Torrents (which this program has no row for), and its own values.
        let current: Map<String, Value> = serde_json::from_str(
            r#"{"max_connections": 8, "language": null, "keep_private_list": true,
                "speed_limit_on": false, "speed_limit_kb": 10,
                "category_dirs": [["Torrents", "/tmp/Torrents"]],
                "torrent_extra_trackers": ["udp://x.test:80"],
                "confirm_delete": true}"#,
        )
        .unwrap();
        let patch = settings.shared_patch(&current);
        assert_eq!(patch["max_connections"], 12);
        assert_eq!(patch["close_to_tray"], false);
        assert_eq!(patch["keep_private_list"], false);
        assert_eq!(patch["language"], "de");
        assert_eq!(patch["speed_limit_on"], true);
        assert_eq!(patch["speed_limit_kb"], 5120);
        assert_eq!(patch["torrent_port"], 51413);
        assert_eq!(patch["delete_for_good"], true);
        // Removed options and untouched values are not written again.
        assert!(!patch.contains_key("confirm_delete"));
        assert!(!patch.contains_key("torrent_extra_trackers"));
        let dirs = patch["category_dirs"].as_array().unwrap();
        assert!(dirs.iter().any(|d| d[0] == "Torrents" && d[1] == "/tmp/Torrents"));
        assert!(dirs.iter().any(|d| d[0] == "General" && d[1] == "/tmp/Downloads"));
        assert!(dirs.iter().any(|d| d[0] == "Music" && d[1] == "/tmp/Music"));

        // And back into a program that knows only its own field names.
        let mut back = Settings::default();
        back.apply_shared(&current);
        let mut merged = current.clone();
        for (key, value) in &patch {
            merged.insert(key.clone(), value.clone());
        }
        back.apply_shared(&merged);
        assert_eq!(back.max_connections, 12);
        assert_eq!(back.close_to_tray, false);
        assert_eq!(back.keep_private_downloads, false);
        assert_eq!(back.speed_limit, 5 * 1024 * 1024);
        assert_eq!(back.lang.as_deref(), Some("de"));
        assert_eq!(back.save_to, PathBuf::from("/tmp/Downloads"));
        assert!(back.rules.iter().any(|r| r.category == Category::Music
            && r.dir == PathBuf::from("/tmp/Music")));
        assert_eq!(back.torrent_port, 51413);
        assert!(back.delete_for_good);
    }

    /// The General page's capture settings are the ones the native host reads
    /// from the same file: each goes there under the original's own name, and
    /// comes back from it.
    #[test]
    fn the_general_pages_capture_settings_are_shared_with_the_host() {
        let mut settings = Settings::default();
        settings.advanced_integration = false;
        settings.browsers = vec![("Google Chrome".into(), false)];
        settings.show_start_dialog = false;
        settings.video_panel = false;
        settings.video_panel_sites = "*.example.com".into();
        settings.video_panel_compact = true;
        settings.video_panel_scale = 120;
        settings.capture_opened = false;
        settings.clipboard_autostart = false;
        settings.minimize_to_tray = false;

        let current: Map<String, Value> = Map::new();
        let patch = settings.shared_patch(&current);
        assert_eq!(patch["advanced_integration"], false);
        assert_eq!(
            patch["browsers"],
            serde_json::json!([["Google Chrome", false]])
        );
        assert_eq!(patch["show_start_dialog"], false);
        assert_eq!(patch["video_panel"], false);
        assert_eq!(patch["video_panel_sites"], "*.example.com");
        assert_eq!(patch["video_panel_compact"], true);
        assert_eq!(patch["video_panel_scale"], 120);
        assert_eq!(patch["capture_opened"], false);
        assert_eq!(patch["clipboard_autostart"], false);
        assert_eq!(patch["minimize_to_tray"], false);

        let mut back = Settings::default();
        back.apply_shared(&patch);
        assert!(!back.advanced_integration);
        assert!(!back.browser_captured("Google Chrome"));
        assert!(back.browser_captured("Mozilla Firefox"), "not listed: on");
        assert!(!back.show_start_dialog);
        assert!(!back.video_panel);
        assert_eq!(back.video_panel_scale, 120);
        assert!(!back.capture_opened);
        assert!(!back.clipboard_autostart);

        // The original's own saved list is read as it saves it.
        let saved: Map<String, Value> = serde_json::from_str(
            r#"{"browsers": [["Apple Safari", true], ["Opera", false]],
                "video_panel_scale": 80, "show_hide_hotkey": "Cmd+U"}"#,
        )
        .unwrap();
        let mut read = Settings::default();
        read.apply_shared(&saved);
        assert!(read.browser_captured("Apple Safari"));
        assert!(!read.browser_captured("Opera"));
        assert_eq!(read.video_panel_scale, 80);
        assert_eq!(read.show_hide_hotkey, "Cmd+U");
    }

    /// Options → Downloads is another page the original writes into the same
    /// file: every choice there keeps its own name when this program saves.
    #[test]
    fn downloads_page_settings_are_shared_with_the_original() {
        let mut settings = Settings::default();
        settings.show_complete = false;
        settings.hold_popups = false;
        settings.only_add_to_queue = true;
        settings.start_immediately = false;
        settings.queue_panel_later = false;
        settings.queue_panel_batch = false;
        settings.ignore_mtime = true;
        settings.retry_failed = 5;
        settings.exit_when_all_done = true;
        settings.duplicate_action = 2;
        settings.user_agent = "Mozilla/5.0 (MDM test)".into();
        settings.video_cookies = "firefox".into();
        settings.video_cookies_profile = "default-release".into();
        settings.video_cookies_file = "/tmp/cookies.txt".into();

        let patch = settings.shared_patch(&Map::new());
        for key in [
            "show_progress",
            "show_progress_minimized",
            "show_complete",
            "hold_popups",
            "show_start_dialog",
            "only_add_to_queue",
            "start_immediately",
            "queue_panel_later",
            "queue_panel_batch",
            "ignore_mtime",
            "retry_failed",
            "exit_when_all_done",
            "duplicate_action",
            "user_agent",
            "video_cookies",
            "video_cookies_profile",
            "video_cookies_file",
        ] {
            assert!(patch.contains_key(key), "not saved: {key}");
        }
        assert_eq!(patch["duplicate_action"], 2);
        assert_eq!(patch["user_agent"], "Mozilla/5.0 (MDM test)");

        let mut back = Settings::default();
        back.apply_shared(&patch);
        assert!(!back.show_complete);
        assert!(!back.hold_popups);
        assert!(back.only_add_to_queue);
        assert!(!back.start_immediately);
        assert!(!back.queue_panel_later && !back.queue_panel_batch);
        assert!(back.ignore_mtime);
        assert_eq!(back.retry_failed, 5);
        assert!(back.exit_when_all_done);
        assert_eq!(back.duplicate_action, 2);
        assert_eq!(back.user_agent, "Mozilla/5.0 (MDM test)");
        assert_eq!(back.video_cookies, "firefox");
        assert_eq!(back.video_cookies_profile, "default-release");
        assert_eq!(back.video_cookies_file, "/tmp/cookies.txt");
    }

    /// #2691: Cookies for video sites reads a browser's cookies or the
    /// person's own cookie file, never both; "file" with no file named uses
    /// no cookies at all.
    #[test]
    fn video_cookies_choose_a_browser_or_a_file() {
        let mut settings = Settings::default();
        assert_eq!(settings.video_cookies(), None);
        assert_eq!(settings.video_cookies_file(), None);

        settings.video_cookies = "firefox".into();
        settings.video_cookies_profile = "default-release".into();
        let browser = settings.video_cookies().expect("a browser");
        assert_eq!(browser.spec(), "firefox:default-release");
        assert_eq!(settings.video_cookies_file(), None);

        settings.video_cookies = VIDEO_COOKIES_FILE.into();
        settings.video_cookies_file = " /tmp/cookies.txt ".into();
        assert_eq!(settings.video_cookies(), None);
        assert_eq!(
            settings.video_cookies_file(),
            Some(PathBuf::from("/tmp/cookies.txt"))
        );

        settings.video_cookies_file = "  ".into();
        assert_eq!(settings.video_cookies_file(), None);
    }

    /// #2669: "Leave magnet links to another program" is shared with the
    /// browser add-on under the original's own key, so its capture rules
    /// leave magnet links to the browser; off by default.
    #[test]
    fn leaving_magnet_links_to_another_program_is_shared() {
        let mut settings = Settings::default();
        assert!(!settings.torrent_no_magnets);
        settings.torrent_no_magnets = true;
        let patch = settings.shared_patch(&Map::new());
        assert_eq!(patch["torrent_no_magnets"], true);
        let mut back = Settings::default();
        back.apply_shared(&patch);
        assert!(back.torrent_no_magnets);
    }

    /// Torrent settings → Encryption (#2654): the three choices keep the
    /// engine's own spelling, which is also the original's, so both programs
    /// read each other's choice; a list saved before this setting existed, or
    /// one with a value neither knows, gets Prefer.
    #[test]
    fn encryption_choice_shares_the_originals_spelling() {
        for (value, policy) in ENCRYPTION_CHOICES {
            assert_eq!(encryption_choice(policy), value);
            assert_eq!(encryption_of(value), policy);
        }
        assert_eq!(encryption_of("something else"), Encryption::Prefer);
        assert_eq!(Settings::default().torrent_encryption, Encryption::Prefer);

        // The original's file, as it writes it.
        let shared: Map<String, Value> =
            serde_json::from_str(r#"{"torrent_encryption": "require"}"#).unwrap();
        let mut read = Settings::default();
        read.apply_shared(&shared);
        assert_eq!(read.torrent_encryption, Encryption::Require);
        let patch = read.shared_patch(&Map::new());
        assert_eq!(patch["torrent_encryption"], "require");

        // A gpui.json from before the setting: no key, so Prefer.
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.torrent_encryption, Encryption::Prefer);
    }

    /// #2577: finished torrents share only once "Keep sharing?" was answered;
    /// the automatic upload cap and the metered pause are on by default, and
    /// the measures travel in the original's own file.
    #[test]
    fn sharing_waits_for_the_answer_and_measures_are_shared() {
        let fresh: Settings = serde_json::from_str("{}").unwrap();
        assert!(fresh.torrent_keep_sharing);
        assert!(!fresh.torrent_share_asked);
        assert!(!fresh.shares_finished());
        assert!(fresh.torrent_upload_auto);
        assert!(fresh.torrent_metered_pause);
        assert!(fresh.torrent_upload_measured.is_empty());

        let mut answered = fresh.clone();
        answered.torrent_share_asked = true;
        assert!(answered.shares_finished());
        answered.torrent_keep_sharing = false;
        assert!(!answered.shares_finished());

        let mut measured = fresh.clone();
        measured.torrent_upload_measured = vec![crate::sharecap::Measured {
            network: "home".into(),
            bps: 2_000_000,
            at: 1_000,
            bounded: false,
        }];
        let patch = measured.shared_patch(&Map::new());
        assert_eq!(patch["torrent_upload_measured"][0]["bps"], 2_000_000);
        let mut back = Settings::default();
        back.apply_shared(&patch);
        assert_eq!(back.torrent_upload_measured[0].network, "home");

        let mut own = fresh;
        own.torrent_upload_on = true;
        own.torrent_upload_kb = 100;
        assert_eq!(own.torrent_upload_limit(), Some(100 * 1024));
        own.torrent_upload_on = false;
        assert_eq!(own.torrent_upload_limit(), None);
    }
}

#[cfg(test)]
mod default_choices_tests {
    use super::{ProxyMode, Settings, browser_proxy};

    #[test]
    fn new_installs_do_not_start_downloads_behind_the_dialog() {
        assert!(!Settings::default().start_immediately);
    }

    #[test]
    fn resuming_running_downloads_at_start_is_off_by_default() {
        assert!(!Settings::default().resume_running_on_start);
    }

    /// #3996: the browser sends a proxy's address without its login; Options'
    /// manual login is used for that very proxy, never for another.
    #[test]
    fn browser_proxy_keeps_the_matching_manual_login() {
        let mut settings = Settings::default();
        settings.proxy.mode = ProxyMode::Manual;
        settings.proxy.url = "http://proxy.test:8080".into();
        settings.proxy.user = "me".into();
        settings.proxy.password = "secret".into();
        settings.proxy.https = false;
        let same = browser_proxy(&settings, "http://PROXY.test:8080/");
        assert_eq!(same.mode, ProxyMode::Manual);
        assert_eq!(same.url, "http://proxy.test:8080");
        assert_eq!(same.user, "me");
        assert_eq!(same.password, "secret");
        assert!(same.http && same.https, "the browser chose this route for the request");
        // Another port, host, scheme or a path is another proxy: no login.
        for other in [
            "http://proxy.test:8081",
            "http://other.test:8080",
            "socks5h://proxy.test:8080",
            "http://proxy.test:8080/path",
        ] {
            let got = browser_proxy(&settings, other);
            assert_eq!(got.url, other, "{other}");
            assert!(got.user.is_empty() && got.password.is_empty(), "{other}");
        }
        // A manual proxy without a login changes nothing.
        settings.proxy.user.clear();
        let plain = browser_proxy(&settings, "http://proxy.test:8080");
        assert!(plain.user.is_empty());
    }
}
