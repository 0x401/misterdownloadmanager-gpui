//! Video downloads, backed by the upstream `mdm-tools` engine.
//!
//! The engine is async (tokio) and the GPUI views live on their own thread,
//! so this module owns a small runtime and hands results back through
//! channels the UI polls, the same way [`crate::browser_ipc`] does. Only the
//! plain path is wired for now: look a page up, show the quality choices,
//! start one with yt-dlp, and report progress.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use serde::{Deserialize, Serialize};

/// One quality line offered to the user, copied out of the engine's `Choice`
/// so the UI never has to name upstream types.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quality {
    pub label: String,
    /// yt-dlp's `-f` selector; kept in the hub, not sent to the UI again.
    #[serde(skip)]
    pub selector: String,
    pub ext: String,
    pub size: Option<u64>,
    pub approx: bool,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub codec: Option<String>,
    pub range: Option<String>,
    pub kbps: Option<u32>,
}

/// Turn the picker's subtitle selection into the engine's `Subs`. Index 0 is
/// no subtitles, 1 every uploader language, 2+ the language at `index - 2`.
pub fn chosen_subs(subtitles: &[Subtitle], index: usize, embed: bool) -> LookupSubs {
    let mut subs = LookupSubs {
        embed,
        ..LookupSubs::default()
    };
    match index {
        0 => {}
        1 => subs.langs.push(mdm_tools::video::ALL_UPLOADERS.to_owned()),
        n => {
            if let Some(lang) = subtitles.get(n - 2) {
                subs.langs.push(lang.code.clone());
                subs.automatic = lang.automatic;
            }
        }
    }
    subs
}

impl Quality {
    /// The label shown in the picker: the engine's own short description.
    pub fn text(&self) -> String {
        let mut text = self.label.clone();
        if let Some(kbps) = self.kbps {
            text.push_str(&format!(" · {kbps} kbps"));
        }
        text
    }
}

/// Whether the choice saves the subtitles alone, without the video (#2542).
pub fn subtitles_only(q: &Quality) -> bool {
    mdm_tools::resolve::subtitles_only(&q.selector)
}

/// The selector that saves only the video's picture (#3524), which the picker
/// lists as a file of its own when the page names one.
pub const COVER_SELECTOR: &str = mdm_tools::resolve::THUMB_ONLY;

/// The selector that saves the chosen subtitles alone, without the video
/// (#2542).
pub const SUBS_SELECTOR: &str = mdm_tools::resolve::SUBS_ONLY;

/// The ticked subtitle rows of the picker as the engine's `Subs`: the
/// uploader's tracks and the site's automatic captions come apart, since one
/// run carries one mode. A set with no `langs` is the mode nobody ticked.
pub fn ticked_subs(subtitles: &[Subtitle], checked: &[bool]) -> (LookupSubs, LookupSubs) {
    let mut uploader = LookupSubs::default();
    let mut automatic = LookupSubs {
        automatic: true,
        ..LookupSubs::default()
    };
    for (index, sub) in subtitles.iter().enumerate() {
        if !checked.get(index).copied().unwrap_or(false) {
            continue;
        }
        if sub.automatic {
            automatic.langs.push(sub.code.clone());
        } else {
            uploader.langs.push(sub.code.clone());
        }
    }
    (uploader, automatic)
}

/// The Subtitles list's entry that `pref` (the last choice) stands for in this
/// page's list (#68, #2670): 0 none, 1 all the uploader's, 2+ the language at
/// `index - 2` in `subtitles`.
pub fn pick_subtitle(subtitles: &[Subtitle], pref: &LookupSubs) -> usize {
    let Some(want) = pref.langs.first() else {
        return 0;
    };
    if want == mdm_tools::video::ALL_UPLOADERS {
        return 1;
    }
    let base = mdm_tools::resolve::base_language;
    subtitles
        .iter()
        .position(|s| s.code == *want && s.automatic == pref.automatic)
        .or_else(|| subtitles.iter().position(|s| s.code == *want))
        .or_else(|| subtitles.iter().position(|s| base(&s.code) == base(want)))
        .map_or(0, |i| i + 2)
}

/// The subtitle rows a picker opens with, from the last choice (`pref`, #68):
/// every uploader track for "all the uploader's", the languages it names
/// otherwise; none when it names none.
pub fn pref_ticked(subtitles: &[Subtitle], pref: &LookupSubs) -> Vec<bool> {
    if pref.langs.iter().any(|lang| lang == mdm_tools::video::ALL_UPLOADERS) {
        return subtitles.iter().map(|s| !s.automatic).collect();
    }
    subtitles
        .iter()
        .map(|s| pref.langs.iter().any(|lang| *lang == s.code) && s.automatic == pref.automatic)
        .collect()
}

/// What "Subtitles only" saves when the browser's video button asked for it
/// with no language picked there (#2731), as the window would pick: the
/// language of the last choice (`pref`) when this video has it, else
/// [`mdm_tools::resolve::subs_only_pick`]'s (the interface's, the video's own,
/// the first); none when the video has none to offer.
pub fn subs_only_default(
    subtitles: &[Subtitle],
    spoken: Option<&str>,
    pref: &LookupSubs,
) -> LookupSubs {
    let kept = chosen_subs(subtitles, pick_subtitle(subtitles, pref), false);
    if !kept.langs.is_empty() {
        return kept;
    }
    mdm_tools::resolve::subs_only_pick(subtitles, crate::i18n::code(), spoken)
        .map(|s| LookupSubs {
            langs: vec![s.code.clone()],
            automatic: s.automatic,
            embed: false,
        })
        .unwrap_or_default()
}

/// The synthetic quality line for "Subtitles only" in the browser's quality
/// menu (#2731), which the menu offers apart from the video qualities.
pub fn subtitles_only_quality() -> Quality {
    Quality {
        label: mdm_tools::resolve::SUBS_ONLY_LABEL.to_owned(),
        selector: mdm_tools::resolve::SUBS_ONLY.to_owned(),
        ext: "srt".to_owned(),
        size: None,
        approx: false,
        height: None,
        fps: None,
        codec: None,
        range: None,
        kbps: None,
    }
}

/// A playlist's Subtitles list (#2670): its videos aren't looked up one by
/// one, so it offers the last video's languages, the interface's and
/// English, from the uploader, then the site's automatic captions in them
/// ("All the uploader's" comes first). A video without the language chosen is
/// saved without subtitles.
pub fn playlist_subtitles(pref: &LookupSubs, interface: &str) -> Vec<Subtitle> {
    let mut codes: Vec<&str> = Vec::new();
    for c in pref
        .langs
        .iter()
        .map(String::as_str)
        .chain([interface, "en"])
    {
        let c = c.trim();
        if !c.is_empty()
            && c != mdm_tools::video::ALL_UPLOADERS
            && !codes.iter().any(|k| k.eq_ignore_ascii_case(c))
        {
            codes.push(c);
        }
    }
    [false, true]
        .into_iter()
        .flat_map(|automatic| {
            codes.iter().map(move |c| Subtitle {
                code: (*c).to_owned(),
                name: crate::i18n::language_name(c),
                automatic,
            })
        })
        .collect()
}

/// The name a playlist's video is saved under, before cleaning: `template`
/// filled for it, its number as many digits wide as the list's size has (at
/// least two) (#2653).
pub fn playlist_name(template: &str, entry: &PlaylistEntry, width: usize) -> String {
    mdm_tools::playlist::fill(template, entry, width)
}

/// How many digits the videos' numbers get: as many as the list's size has
/// (or its last number listed, when the site doesn't say its size), at least
/// two (#2653).
pub fn playlist_number_width(total: Option<u64>, entries: &[PlaylistEntry]) -> usize {
    let last = entries.iter().map(|e| e.index).max().unwrap_or(0);
    mdm_tools::playlist::number_width(total.unwrap_or(0).max(last))
}

/// `template` with `field` added at its end, after ` - ` when it ends in a
/// word or a field (#2653).
pub fn template_with_field(template: &str, field: &str) -> String {
    let trimmed = template.trim_end();
    if trimmed.ends_with(|c: char| c.is_alphanumeric() || c == '}') {
        format!("{trimmed} - {field}")
    } else {
        format!("{template}{field}")
    }
}

/// A page's lookup result, ready for the picker.
#[derive(Clone, Debug)]
pub struct Lookup {
    pub url: String,
    pub title: String,
    pub duration: Option<f64>,
    pub qualities: Vec<Quality>,
    pub needs_js_runtime: bool,
    /// The language the video is spoken in, when the site says (#2731): the
    /// fallback for automatic subtitle languages.
    pub language: Option<String>,
    /// Subtitle languages this page offers (uploader's first), for the picker.
    pub subtitles: Vec<Subtitle>,
    /// The page names a picture of the video (#3524): the picker lists it as a
    /// file of its own, saved with [`COVER_SELECTOR`].
    pub thumbnail: bool,
    /// The browser's request context, carried to the download so a site that
    /// checks Referer, Origin or User-Agent still sees the page that played it.
    pub context: mdm_ipc::Command,
    /// yt-dlp's own answer for a browser quality-menu look-up, kept so the
    /// chosen download starts without reading the page again (its links can
    /// expire in the time the menu is open). Plain Add-sheet look-ups have
    /// none.
    pub info: Option<LookupInfo>,
}

/// The browser's request, in the form the stock app passes to its video
/// helpers. Kept here so the UI doesn't need to depend on the IPC crate.
pub type VideoContext = mdm_ipc::Command;

/// A kept quality-menu look-up and the subtitles to save, both in the
/// engine's own form. Aliased so the UI never needs the engine crate.
pub type LookupInfo = mdm_tools::video::InfoSlot;
pub type LookupSubs = mdm_tools::video::Subs;

/// One subtitle language a video offers, in the engine's own form (aliased
/// so the UI never needs the engine crate).
/// One entry of the subtitles list. Machine translations (YouTube's
/// `tlang=`) are already left out by `mdm_tools::resolve::sub_choices`: the
/// list holds the uploader's tracks and the automatic captions worth a place,
/// and the interface only filters it by kind.
pub type Subtitle = mdm_tools::resolve::SubChoice;

/// What Preview can play of a running video (`VideoJob::preview`): the part
/// file joined so far, how many bytes, and the container those bytes hold
/// (#2541, #3124). Re-exported so the UI doesn't name upstream types.
pub use mdm_tools::pieces::{Container as PreviewContainer, Growing as GrowingPreview};
/// What a running video does now (reading its page, starting its streams,
/// downloading, merging, finishing), as the upstream engine reports it (#2731).
pub use mdm_tools::video::Stage;
pub use mdm_tools::streams::Helper as StreamHelper;
pub use mdm_tools::video::NoPreview;

/// The file a video is saved in (#2667): an MP4 as before, or an MKV, which
/// takes every stream as it comes (any picture or sound codec, the subtitles
/// as text tracks), copied, never encoded again. Aliased so the UI never
/// needs the engine crate.
pub type VideoContainer = mdm_tools::video::Container;

/// Whether the choice `q` can be saved as an MKV: a video, not a sound alone
/// and not the subtitles alone (those keep their own files).
pub fn takes_container(q: &Quality) -> bool {
    !mdm_tools::resolve::sound_only(&q.selector, &q.ext)
        && !mdm_tools::resolve::subtitles_only(&q.selector)
}

/// The file the choice `q` is actually saved in: the one asked for, when it
/// is a video and ffmpeg can join and move its streams; otherwise as before.
pub fn container_for(q: &Quality, chosen: VideoContainer, ffmpeg: bool) -> VideoContainer {
    if ffmpeg && takes_container(q) {
        chosen
    } else {
        VideoContainer::Mp4
    }
}

/// The type of the file the choice `q` is saved as: `mkv` when it goes into
/// an MKV, else the choice's own.
pub fn saved_ext(q: &Quality, container: VideoContainer) -> String {
    match container {
        VideoContainer::Mkv => "mkv".to_owned(),
        VideoContainer::Mp4 => q.ext.clone(),
    }
}

/// `name` with its type `was` (`Talk.mp4`, any case) made `now`
/// (`Talk.mkv`); a name of another type (typed so) stays as it is.
pub fn with_type(name: &str, was: &str, now: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case(was) && !stem.is_empty() => {
            format!("{stem}.{now}")
        }
        _ => name.to_owned(),
    }
}

/// One entry of a playlist, in the engine's own form.
pub type PlaylistEntry = mdm_tools::playlist::Entry;

/// A menu choice only counts when it comes from the same cookie store as the
/// look-up (Firefox containers). Older senders leave both unset: an empty
/// store name is the default one.
pub fn same_store(looked_up: Option<&str>, picked: Option<&str>) -> bool {
    looked_up.unwrap_or("") == picked.unwrap_or("")
}

/// Turn yt-dlp's English failure into a word the person can act on, the way
/// the original program does. GPUI has no "Options → Sites Logins" browser
/// choice, so only the advice that holds here is given; the rest keeps
/// yt-dlp's own text. `cookies` is whether the page's browser context sent
/// any, and `private` whether it came from a private window.
pub fn lookup_error(e: &str, cookies: bool, private: bool) -> String {
    let lower = e.to_ascii_lowercase();
    let auth = [
        "sign in",
        "log in",
        "login",
        "private video",
        "members-only",
        "members only",
        "authentication",
        "anti-bot",
        "not a bot",
        "confirm your age",
    ]
    .iter()
    .any(|s| lower.contains(s));
    if private && auth {
        let hint = crate::i18n::t(
            "Private-window downloads do not use Cookies for video sites from Options. Open the page in a private window, sign in there, and use its Download video button again.",
        );
        return format!("{e}\n\n{hint}");
    }
    let advice = if lower.contains("anti-bot") {
        if cookies {
            "The site's bot check (Cloudflare) refused yt-dlp, even with your browser's cookies for this page. Try again later, or from another browser."
        } else {
            "The site's bot check (Cloudflare) refused yt-dlp, even with your browser's cookies for this page. Try again later, or from another browser."
        }
    } else if mdm_tools::proc::untrusted_certificate(e) {
        "The site's certificate isn't trusted, by yt-dlp nor by this computer: an antivirus's web filter or a proxy that reads HTTPS may be in the way. Turn its HTTPS scanning off, or add its certificate to the computer's, then look the page up again."
    } else if lower.contains("drm") {
        "This video is protected (DRM): no tool can save it."
    } else if lower.contains("unsupported url") {
        "No video found on this page. Play the video, then use the Download video button over it."
    } else if lower.contains("sign in") || lower.contains("login") || lower.contains("private video") {
        if cookies {
            "The site wants you signed in, even with your browser's cookies for this page. Sign in to it in your browser, then try again."
        } else {
            "This video needs you to be signed in. Use the Download video button over it in your browser, which passes your sign-in on, or choose your browser in Options → Sites Logins → Cookies for video sites."
        }
    } else {
        return e.to_owned();
    };
    format!("{e}\n\n{}", crate::i18n::t(advice))
}

/// Why a look-up failed, in words, and whether it is the failure of an
/// outdated system yt-dlp that MDM's own copy can replace (#2973).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookupFailure {
    pub message: String,
    /// The error looks like an outdated yt-dlp, MDM ran the system's copy
    /// (which MDM never updates itself), and helpers aren't frozen.
    pub outdated_system_ytdlp: bool,
}

impl LookupFailure {
    /// A failure that says nothing about the tool's age (a playlist, a
    /// panicked thread).
    fn plain(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            outdated_system_ytdlp: false,
        }
    }

    /// `e` is yt-dlp's own failure text; `system_ytdlp` whether the look-up
    /// ran the system's copy. A missing JavaScript runtime keeps its own
    /// remedy and never counts as outdated.
    fn of(e: &str, cookies: bool, private: bool, system_ytdlp: bool) -> Self {
        let runtime_missing = mdm_tools::proc::runtime_missing_failure(e);
        let outdated_system_ytdlp = !runtime_missing
            && system_ytdlp
            && !mdm_tools::helpers_frozen()
            && mdm_tools::autoupdate::outdated(mdm_tools::autoupdate::Tool::YtDlp, e);
        Self {
            message: lookup_error(e, cookies, private),
            outdated_system_ytdlp,
        }
    }
}

/// The button that installs MDM's own yt-dlp (instead of an outdated system
/// copy) is only offered where MDM has a build to install (#2973).
pub fn can_install_own_ytdlp() -> bool {
    mdm_tools::ytdlp_asset().is_some()
}

/// What yt-dlp needs from the browser's request, in the engine's own form.
/// The stock app's `videodlg::from_browser` does the same; that crate isn't a
/// dependency here, so the small mapping lives in the shared core instead.
pub fn from_browser(c: &mdm_ipc::Command) -> mdm_tools::proc::FromBrowser {
    mdm_tools::proc::FromBrowser {
        private: c.private,
        referer: c.referer.clone(),
        origin: c.origin.clone(),
        user_agent: c.user_agent.clone(),
        cookies: c.cookies.clone(),
        jar: c.cookie_jar.clone(),
        google: c.google_account.clone(),
        // The look-up's own retry list (#2559) picks a User-Agent after the
        // first try fails; the first try is the browser's own, as before.
        agent: mdm_tools::proc::AgentPick::Auto,
    }
}

/// Append the browser's own subtitle tracks (`ext:0`, `ext:1`, …) to a video's
/// list, as the stock app's `videolookup::merge_external_subs` does: `yt-dlp`
/// fetches an `ext:` track by index from the same request the page got (#2395).
pub fn merge_external_subs(video: &mut mdm_tools::resolve::Video, subs: &[mdm_ipc::ExternalSub]) {
    for (i, sub) in subs.iter().enumerate() {
        let code = format!("ext:{i}");
        if video.subtitles.iter().any(|t| t.code == code) {
            continue;
        }
        let lang = sub.lang.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let name_field = sub.name.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let ext = sub
            .ext
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("vtt")
            .to_ascii_uppercase();
        let label = match (name_field, lang) {
            (Some(n), Some(l)) if !n.to_ascii_lowercase().contains(&l.to_ascii_lowercase()) => {
                format!("{n} ({l}, {ext})")
            }
            (Some(n), _) => format!("{n} ({ext})"),
            (None, Some(l)) => format!("{} ({ext})", l.to_ascii_uppercase()),
            (None, None) => crate::i18n::fmt(
                crate::i18n::t("Subtitle {n} ({ext})"),
                &[("n", &(i + 1).to_string()), ("ext", &ext)],
            ),
        };
        video
            .subtitles
            // Captured from the page itself, not a translation (`tlang=`).
            .push(mdm_tools::resolve::Track {
                code,
                name: label,
                translated: false,
            });
    }
}

/// What the hub tells the UI through its channel.
#[derive(Clone, Debug)]
pub enum Event {
    Lookup(Result<Lookup, LookupFailure>),
    /// A look-up the browser's quality menu asked for, carrying its token so
    /// the UI can answer the right menu.
    LookupTagged { token: String, result: Result<Lookup, LookupFailure> },
    /// yt-dlp is missing: the UI offers to install it.
    NeedInstall,
    Installed {
        kind: crate::helpers::HelperKind,
        result: Result<String, String>,
    },
    Started { id: u64 },
    Failed { id: u64, why: String },
    /// The page turned out to be a list: its title and size. The UI asks for
    /// its entries with [`VideoHub::list`].
    ListPage { title: String, total: Option<u64> },
    /// A playlist's entries as yt-dlp lists them. Sent repeatedly with the
    /// entries seen since the last one, until `done`.
    List {
        title: String,
        total: Option<u64>,
        entries: Vec<PlaylistEntry>,
        done: bool,
        error: Option<String>,
        /// yt-dlp's last warning when it ended by itself without an error
        /// (#2731): a list that came short says why there.
        warning: Option<String>,
    },
}

/// A video's state, read by the UI on each tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Done(PathBuf),
    Failed(String),
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub state: State,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: f64,
    /// What the job does now, from the engine's own stage (#2731).
    pub stage: Stage,
}

/// A running video job, keyed by an id the UI keeps.
struct Job {
    handle: mdm_tools::video::VideoJob,
}

/// The engine side. Create once and keep it for the app's lifetime.
pub struct VideoHub {
    runtime: tokio::runtime::Runtime,
    jobs: Arc<Mutex<Vec<Option<Job>>>>,
    next_id: Arc<std::sync::atomic::AtomicU64>,
    tx: mpsc::Sender<Event>,
    rx: Mutex<mpsc::Receiver<Event>>,
}

impl VideoHub {
    pub fn new() -> Option<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mdm-video")
            .enable_all()
            .build()
            .ok()?;
        let (tx, rx) = mpsc::channel();
        Some(Self {
            runtime,
            jobs: Arc::new(Mutex::new(Vec::new())),
            next_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            tx,
            rx: Mutex::new(rx),
        })
    }

    /// Events waiting for the UI.
    pub fn take_events(&self) -> Vec<Event> {
        let Ok(rx) = self.rx.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Ok(event) = rx.try_recv() {
            out.push(event);
        }
        out
    }

    /// Ask the engine what a page offers. Returns immediately; the answer
    /// arrives as [`Event::Lookup`].
    pub fn lookup(&self, url: String) {
        self.spawn_lookup(url, None, mdm_ipc::Command::default());
    }

    /// The same, with the browser's own request: its cookies sign a
    /// members-only page in for the quality list, as they will for the
    /// download the list starts.
    pub fn lookup_with(&self, url: String, context: mdm_ipc::Command) {
        self.spawn_lookup(url, None, context);
    }

    /// Look a page up for the browser's quality menu. The answer comes back
    /// as [`Event::LookupTagged`] with the same token. `context` is the
    /// browser's request, kept in the answer for the download it starts.
    pub fn lookup_for_browser(
        &self,
        url: String,
        token: String,
        context: mdm_ipc::Command,
    ) {
        self.spawn_lookup(url, Some(token), context);
    }

    fn spawn_lookup(
        &self,
        url: String,
        token: Option<String>,
        context: mdm_ipc::Command,
    ) {
        let tx = self.tx.clone();
        let tools = crate::store::data_dir().join("tools");
        // The stock app looks pages up with `yt-dlp -J`. The engine's HTTP
        // `manifest::fetch` only reads .m3u8 lists, so it can't answer for a
        // normal video site.
        let Some(installed) = mdm_tools::installed(&tools) else {
            let _ = tx.send(Event::NeedInstall);
            return;
        };
        let keep = token.is_some();
        let system_ytdlp = installed.is_system();
        let born = std::time::Instant::now();
        let list_tx = tx.clone();
        self.runtime.spawn(async move {
            let from = from_browser(&context);
            let exe = installed.exe.clone();
            let answer = tokio::task::spawn_blocking(move || {
                // Keep yt-dlp's own answer for a browser menu look-up: the
                // chosen download reuses it so it doesn't read the page again.
                let info = keep.then(|| mdm_tools::video::InfoSlot::new(born));
                let (looked, out) = match mdm_tools::resolve::look_up_kept(&exe, &url, &from) {
                    Ok(pair) => pair,
                    Err(e) => {
                        let sent = !from.jar.is_empty()
                            || from.cookies.as_deref().is_some_and(|c| !c.trim().is_empty());
                        return Err(LookupFailure::of(
                            &e.to_string(),
                            sent,
                            from.private,
                            system_ytdlp,
                        ));
                    }
                };
                match looked {
                    mdm_tools::resolve::Looked::Video(mut video) => {
                        // The browser's own subtitle tracks (`<track>` elements
                        // and subtitle responses) join the ones the site lists,
                        // as they do in the stock app.
                        merge_external_subs(&mut video, &context.external_subs);
                        // A video with separate picture/sound streams is only
                        // a usable quality when ffmpeg can join them. `available()`
                        // only means "we download our own build" (Windows), so
                        // ask for the actual program instead: a chosen copy, our
                        // install, or the system's (Homebrew on macOS).
                        let can_merge = mdm_tools::ffmpeg::installed(&tools).is_some();
                        // The page's real streams only: the picture and the subtitles
                        // are files of their own in the picker (#3524, #2542),
                        // listed there when the page has them.
                        let qualities = mdm_tools::resolve::choices(&video, can_merge)
                            .into_iter()
                            .map(|c| Quality {
                                label: c.label,
                                selector: c.selector,
                                ext: c.ext,
                                size: c.size,
                                approx: c.approx,
                                height: c.height,
                                fps: c.fps,
                                codec: c.codec,
                                range: c.range,
                                kbps: c.kbps,
                            })
                            .collect();
                        if let Some(slot) = &info {
                            slot.fill(out.json, out.without_cookies);
                        }
                        let subtitles = mdm_tools::resolve::sub_choices(
                            &video,
                            crate::i18n::code(),
                        );
                        Ok(Lookup {
                            url,
                            title: video.title,
                            duration: video.duration,
                            qualities,
                            needs_js_runtime: video.needs_js_runtime,
                            language: video.language.clone(),
                            subtitles,
                            thumbnail: video.thumbnail,
                            context,
                            info,
                        })
                    }
                    mdm_tools::resolve::Looked::List(list) => {
                        if keep {
                            // The browser's quality menu only offers single
                            // videos; point the person at the app's window.
                            Err(LookupFailure::plain(crate::i18n::t(
                                "This is a playlist: open it in the app to choose its videos",
                            )))
                        } else {
                            let _ = list_tx.send(Event::ListPage {
                                title: list.title,
                                total: list.total,
                            });
                            Err(LookupFailure::plain(String::new()))
                        }
                    }
                }
            })
            .await
            .unwrap_or_else(|e| Err(LookupFailure::plain(e.to_string())));
            let event = match token {
                Some(token) => Event::LookupTagged { token, result: answer },
                None => Event::Lookup(answer),
            };
            let _ = tx.send(event);
        });
    }

    /// Start downloading one quality into `dir`. The selector comes from the
    /// lookup that produced the picker.
    pub fn start(
        &self,
        url: String,
        selector: String,
        dir: PathBuf,
        name: String,
        context: VideoContext,
        info: Option<LookupInfo>,
        subs: LookupSubs,
        container: VideoContainer,
        settings: &crate::settings::Settings,
    ) -> Option<u64> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // A folder typed in the new-task dialog may not exist yet.
        if let Err(error) = std::fs::create_dir_all(&dir) {
            let why = crate::i18n::fmt(
                crate::i18n::t("The folder could not be created: {error}"),
                &[("error", &error.to_string())],
            );
            let _ = self.tx.send(Event::Failed { id, why });
            return None;
        }
        let tools = crate::store::data_dir().join("tools");
        let Some(installed) = mdm_tools::installed(&tools) else {
            let _ = self.tx.send(Event::NeedInstall);
            return None;
        };
        // Join picture and sound with the same ffmpeg the picker assumed was
        // available: a chosen copy, our install, or the system's.
        let ffmpeg = mdm_tools::ffmpeg::installed(&tools);
        let from = from_browser(&context);
        // The streams yt-dlp finds are fetched by MDM's engine, so the saved
        // Proxy, speed and connection choices apply here too, as they do to
        // ordinary downloads. Site rules win over the page's User-Agent, just
        // as they do for an ordinary request. Without an engine yt-dlp fetches
        // the streams itself.
        let applied = crate::address::parse_address(&url)
            .map(|url| settings.site_settings(&url))
            .unwrap_or_default();
        let mut opts = mdm_engine::Options::default();
        opts.proxy = crate::settings::engine_proxy(&settings.proxy);
        opts.speed_limit = settings.speed_limit_bytes();
        opts.max_connections = applied.connections.unwrap_or_else(|| settings.connections());
        opts.browser_first = applied.browser_like;
        if let Some(agent) = applied.user_agent.as_deref().or(context.user_agent.as_deref()) {
            opts.user_agent = agent.to_owned();
            opts.automatic_agent = false;
        }
        let engine = mdm_tools::streams::Engine {
            handle: self.runtime.handle().clone(),
            named_over_https: mdm_tools::ruleheaders::over_https([
                context.page_url.as_deref(),
                context.referer.as_deref(),
                context.origin.as_deref(),
            ]),
            opts,
        };
        // The browser menu's look-up is reused for this one start, while its
        // links are still fresh. Its selector must match the one chosen here
        // (the engine checks that); a plain Add-sheet start has none.
        let preloaded = info.map(|slot| mdm_tools::video::Preloaded {
            slot,
            selector: selector.clone(),
            label: String::new(),
            merge: true,
        });
        // Chapter handling is a global switch in yt-dlp's runner; set it from
        // the saved preferences before starting, as the stock app does.
        mdm_tools::video::set_chapters(settings.video_chapters);
        mdm_tools::video::set_split_chapters(settings.video_split_chapters);
        let stem = strip_extension(&name);
        let handle = match mdm_tools::video::VideoJob::start_with(
            &installed.exe,
            &url,
            &selector,
            &dir,
            &stem,
            settings.speed_limit_bytes(),
            ffmpeg.as_ref().map(|f| f.exe.as_path()),
            None,
            &from,
            &subs,
            context.external_subs.clone(),
            preloaded,
            Some(engine),
            None,
            None,
            container,
        ) {
            Ok(job) => job,
            Err(e) => {
                let sent = !from.jar.is_empty()
                    || from.cookies.as_deref().is_some_and(|c| !c.trim().is_empty());
                let _ = self.tx.send(Event::Failed {
                    id,
                    why: lookup_error(&e.to_string(), sent, from.private),
                });
                return None;
            }
        };
        let mut jobs = self.jobs.lock().ok()?;
        while jobs.len() <= id as usize {
            jobs.push(None);
        }
        jobs[id as usize] = Some(Job { handle });
        let _ = self.tx.send(Event::Started { id });
        Some(id)
    }

    /// Install (or update) one helper, the way the stock app does on first
    /// use. `proxy` comes from the user's Proxy settings.
    pub fn install_helper(
        &self,
        kind: crate::helpers::HelperKind,
        proxy: &crate::settings::ProxySettings,
    ) {
        let tx = self.tx.clone();
        let tools = crate::store::data_dir().join("tools");
        let mut options = mdm_engine::Options::default();
        options.proxy = crate::settings::engine_proxy(proxy);
        self.runtime.spawn(async move {
            let result = async {
                match kind {
                    crate::helpers::HelperKind::YtDlp => {
                        mdm_tools::install_latest(&tools, &options, None).await
                    }
                    crate::helpers::HelperKind::Ffmpeg => {
                        mdm_tools::ffmpeg::install_latest(&tools, &options, None).await
                    }
                    crate::helpers::HelperKind::JsRuntime => {
                        mdm_tools::jsruntime::install_latest(&tools, &options, None).await
                    }
                    crate::helpers::HelperKind::GalleryDl => {
                        mdm_tools::gallery::install_latest(&tools, &options, None).await
                    }
                }
                .map(|installed| installed.version.to_string())
                .map_err(|e| crate::helpers::describe(&e))
            }
            .await;
            let _ = tx.send(Event::Installed { kind, result });
        });
    }

    /// Install yt-dlp (the shortcut used by the Add sheet).
    pub fn install(&self, proxy: &crate::settings::ProxySettings) {
        self.install_helper(crate::helpers::HelperKind::YtDlp, proxy);
    }

    pub fn forget_helper(&self, kind: crate::helpers::HelperKind) -> Result<(), String> {
        let dir = crate::store::data_dir().join("tools");
        if kind == crate::helpers::HelperKind::JsRuntime {
            return mdm_tools::jsruntime::forget(&dir).map_err(|e| crate::helpers::describe(&e));
        }
        let which = match kind {
            crate::helpers::HelperKind::YtDlp => mdm_tools::chosen::Helper::YtDlp,
            crate::helpers::HelperKind::Ffmpeg => mdm_tools::chosen::Helper::Ffmpeg,
            crate::helpers::HelperKind::GalleryDl => mdm_tools::chosen::Helper::GalleryDl,
            crate::helpers::HelperKind::JsRuntime => unreachable!(),
        };
        mdm_tools::chosen::forget(&dir, which).map_err(|e| crate::helpers::describe(&e))
    }

    /// Current progress of a job, if it still exists.
    pub fn progress(&self, id: u64) -> Option<Progress> {
        let jobs = self.jobs.lock().ok()?;
        let job = jobs.get(id as usize)?.as_ref()?;
        let p = job.handle.progress();
        let stage = p.stage();
        Some(Progress {
            stage,
            state: match p.state {
                mdm_tools::video::State::Running => State::Running,
                mdm_tools::video::State::Done(path) => State::Done(path),
                mdm_tools::video::State::Failed(why) => State::Failed(why),
                mdm_tools::video::State::Stopped => State::Stopped,
            },
            downloaded: p.downloaded,
            total: p.total,
            speed: p.speed,
        })
    }

    pub fn stop(&self, id: u64) {
        if let Ok(jobs) = self.jobs.lock() {
            if let Some(Some(job)) = jobs.get(id as usize) {
                job.handle.stop();
            }
        }
    }

    /// Applies a new global speed cap (bytes a second, `None` lifts it) to
    /// every running video job at once.
    pub fn set_speed_limit(&self, rate: Option<u64>) {
        if let Ok(jobs) = self.jobs.lock() {
            for job in jobs.iter().flatten() {
                job.handle.set_speed_limit(rate);
            }
        }
    }

    /// What Preview plays of a running video (#2541, #3124): its stream
    /// joined so far from its start, or why it can't be played yet. Under
    /// the hood this is upstream's `VideoJob::preview`.
    pub fn preview(&self, id: u64) -> Result<GrowingPreview, NoPreview> {
        let Ok(jobs) = self.jobs.lock() else {
            return Err(NoPreview::NotYet);
        };
        let Some(Some(job)) = jobs.get(id as usize) else {
            return Err(NoPreview::NotYet);
        };
        job.handle.preview()
    }

    /// Part files a player still holds after their stream was made into its
    /// file, for Preview's leftover cleanup (#3124).
    pub fn preview_kept(&self, id: u64) -> Vec<PathBuf> {
        let Ok(jobs) = self.jobs.lock() else {
            return Vec::new();
        };
        jobs.get(id as usize)
            .and_then(|job| job.as_ref())
            .map(|job| job.handle.preview_kept())
            .unwrap_or_default()
    }

    /// List a page's videos (a playlist or channel) the way the original
    /// window does: yt-dlp runs flat and lazy, and the entries are handed to
    /// the UI as they arrive. `context` is the browser's request so a site
    /// needing a login lists the same videos the page showed.
    pub fn list(&self, url: String, context: VideoContext) -> Result<(), String> {
        let tools = crate::store::data_dir().join("tools");
        let installed = mdm_tools::installed(&tools)
            .ok_or_else(|| crate::i18n::t("yt-dlp is not installed (Tasks → Download video from a page installs it)").to_owned())?;
        let listing = mdm_tools::playlist::Listing::start(
            &installed.exe,
            &url,
            &from_browser(&context),
            1,
            None,
        )
        .map_err(|e| e.to_string())?;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let listing = tokio::task::spawn_blocking(move || {
                let mut seen = 0usize;
                loop {
                    let progress = listing.progress();
                    let fresh = listing.entries_from(seen);
                    seen += fresh.len();
                    let done = progress.done;
                    let _ = tx.send(Event::List {
                        title: progress.title.unwrap_or_default(),
                        total: progress.total,
                        entries: fresh,
                        done,
                        error: progress.error,
                        warning: progress.warning,
                    });
                    if done {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            });
            let _ = listing.await;
        });
        Ok(())
    }
}

fn strip_extension(name: &str) -> &str {
    name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2653, #2670: a playlist's template names its videos (numbers padded to
    /// the list's size), a field added after a word keeps the separator apart
    /// from the field, and the playlist's Subtitles list offers the last
    /// languages, the interface's and English, uploader then automatic.
    #[test]
    fn a_playlists_template_and_subtitles_list() {
        let entry = PlaylistEntry {
            index: 7,
            url: "https://v.test/7".into(),
            title: "Moon base".into(),
            channel: Some("Lab".into()),
            date: Some("2026-12-06".into()),
            id: Some("id7".into()),
            ..Default::default()
        };
        assert_eq!(playlist_name("{title}", &entry, 2), "Moon base");
        let width = playlist_number_width(Some(120), std::slice::from_ref(&entry));
        assert_eq!(width, 3);
        assert_eq!(
            playlist_name("{number} - {channel} - {title}", &entry, width),
            "007 - Lab - Moon base"
        );
        assert_eq!(template_with_field("{title}", "{number}"), "{title} - {number}");
        assert_eq!(template_with_field("{title} - ", "{id}"), "{title} - {id}");

        let pref = LookupSubs {
            langs: vec!["de".into()],
            automatic: false,
            embed: true,
        };
        let subs = playlist_subtitles(&pref, "fr");
        let codes: Vec<(&str, bool)> = subs
            .iter()
            .map(|s| (s.code.as_str(), s.automatic))
            .collect();
        assert_eq!(
            codes,
            [
                ("de", false),
                ("fr", false),
                ("en", false),
                ("de", true),
                ("fr", true),
                ("en", true)
            ]
        );
        assert_eq!(pick_subtitle(&subs, &pref), 2);
        let all = LookupSubs {
            langs: vec![mdm_tools::video::ALL_UPLOADERS.into()],
            ..Default::default()
        };
        assert_eq!(pick_subtitle(&subs, &all), 1);
        assert_eq!(pick_subtitle(&subs, &LookupSubs::default()), 0);
        let chosen = chosen_subs(&subs, 5, false);
        assert_eq!(chosen.langs, ["de"]);
        assert!(chosen.automatic);
        let only = Quality {
            label: "Subtitles only".into(),
            selector: mdm_tools::resolve::SUBS_ONLY.into(),
            ext: "srt".into(),
            size: None,
            approx: false,
            height: None,
            fps: None,
            codec: None,
            range: None,
            kbps: None,
        };
        assert!(subtitles_only(&only));
        assert!(!takes_container(&only));
    }

    /// #2731: "Subtitles only" with no language picked uses the saved language
    /// when the video has it, else the interface's (English here), the spoken
    /// one, then the first; never embedded.
    #[test]
    fn subtitles_only_picks_a_language() {
        let subs = vec![
            Subtitle { code: "de".into(), name: "Deutsch".into(), automatic: false },
            Subtitle { code: "fr".into(), name: "Français".into(), automatic: false },
            Subtitle { code: "en".into(), name: "English".into(), automatic: true },
        ];
        let pref = LookupSubs {
            langs: vec!["fr".into()],
            automatic: false,
            embed: true,
        };
        let kept = subs_only_default(&subs, Some("de"), &pref);
        assert_eq!(kept.langs, ["fr"]);
        assert!(!kept.automatic);
        assert!(!kept.embed);
        let none = LookupSubs::default();
        // The interface's language (English here) wins over the spoken one.
        let auto = subs_only_default(&subs, Some("fr"), &none);
        assert_eq!(auto.langs, ["en"]);
        assert!(auto.automatic);
        // Without the interface's language, the spoken one, then the first.
        let no_en = &subs[..2];
        let spoken = subs_only_default(no_en, Some("fr"), &none);
        assert_eq!(spoken.langs, ["fr"]);
        assert!(!spoken.automatic);
        let first = subs_only_default(no_en, Some("ja"), &none);
        assert_eq!(first.langs, ["de"]);
        assert!(!first.automatic);
        assert!(subs_only_default(&[], None, &none).langs.is_empty());
        let q = subtitles_only_quality();
        assert!(subtitles_only(&q));
        assert_eq!(q.ext, "srt");
    }

    #[test]
    fn strip_known_extensions() {
        assert_eq!(strip_extension("movie.mkv"), "movie");
        assert_eq!(strip_extension("a.b.mp4"), "a.b");
        assert_eq!(strip_extension("noext"), "noext");
    }

    #[test]
    fn a_choice_from_another_cookie_store_is_not_taken() {
        assert!(same_store(None, None));
        assert!(same_store(Some("work"), Some("work")));
        assert!(!same_store(Some("work"), Some("private")));
        assert!(!same_store(Some("work"), None));
    }

    #[test]
    fn browser_context_reaches_the_engine() {
        let jar = vec![mdm_ipc::BrowserCookie {
            name: "sid".into(),
            value: "secret".into(),
            domain: ".page.test".into(),
            ..Default::default()
        }];
        let c = mdm_ipc::Command {
            private: true,
            referer: Some("https://page.test/watch".into()),
            origin: Some("https://page.test".into()),
            user_agent: Some("Browser/1".into()),
            cookies: Some("sid=secret".into()),
            cookie_jar: jar.clone(),
            ..Default::default()
        };
        let from = from_browser(&c);
        assert!(from.private);
        assert_eq!(from.referer.as_deref(), Some("https://page.test/watch"));
        assert_eq!(from.origin.as_deref(), Some("https://page.test"));
        assert_eq!(from.user_agent.as_deref(), Some("Browser/1"));
        assert_eq!(from.cookies.as_deref(), Some("sid=secret"));
        assert_eq!(from.jar, jar);
    }

    #[test]
    fn lookup_errors_are_explained_in_words() {
        let drm = lookup_error("ERROR: this is DRM protected", false, false);
        assert!(drm.contains("DRM"));
        let sign_in = lookup_error("Sign in to view this video", false, false);
        assert!(sign_in.contains("signed in"));
        let private = lookup_error("Private video", true, true);
        assert!(private.contains("Private-window"));
        let unknown = "some obscure yt-dlp failure";
        assert_eq!(lookup_error(unknown, false, false), unknown);
    }

    #[test]
    fn outdated_system_ytdlp_failure_is_recognised() {
        let reload = "yt-dlp failed: [youtube] aqz-KE-bpKQ: The page needs to be reloaded.";
        let system = LookupFailure::of(reload, false, false, true);
        assert!(system.outdated_system_ytdlp, "system yt-dlp outdated failure");
        assert!(system.message.contains("The page needs to be reloaded"));
        // MDM's own copy is kept up to date by MDM: no note about the system's.
        assert!(!LookupFailure::of(reload, false, false, false).outdated_system_ytdlp);
        // A missing JavaScript runtime keeps its own remedy and takes precedence.
        let runtime = "yt-dlp failed: [youtube] x: Requested format is not available (no supported JavaScript runtime)";
        assert!(!LookupFailure::of(runtime, false, false, true).outdated_system_ytdlp);
        // A refusal a newer yt-dlp can't help (private video).
        assert!(!LookupFailure::of("yt-dlp failed: [youtube] x: Private video.", false, false, true)
            .outdated_system_ytdlp);
        // A plain failure (playlist, thread panic) never claims outdated yt-dlp.
        assert!(!LookupFailure::plain("This is a playlist").outdated_system_ytdlp);
    }

    #[test]
    fn subtitle_choice_maps_to_the_engine_form() {
        let langs = vec![
            Subtitle { code: "de".into(), name: "German".into(), automatic: false },
            Subtitle { code: "en-orig".into(), name: "English".into(), automatic: true },
        ];
        let none = chosen_subs(&langs, 0, false);
        assert!(none.langs.is_empty());
        let all = chosen_subs(&langs, 1, false);
        assert_eq!(all.langs, ["all"]);
        let automatic = chosen_subs(&langs, 3, true);
        assert_eq!(automatic.langs, ["en-orig"]);
        assert!(automatic.automatic);
        assert!(automatic.embed);
    }

    #[test]
    fn quality_label_includes_bitrate() {
        let q = Quality {
            label: "720p".into(),
            selector: "bv*+ba".into(),
            ext: "mp4".into(),
            size: None,
            approx: false,
            height: Some(720),
            fps: None,
            codec: None,
            range: None,
            kbps: Some(128),
        };
        assert_eq!(q.text(), "720p · 128 kbps");
    }

    fn quality(selector: &str, ext: &str, height: Option<u32>) -> Quality {
        Quality {
            label: String::new(),
            selector: selector.into(),
            ext: ext.into(),
            size: None,
            approx: false,
            height,
            fps: None,
            codec: None,
            range: None,
            kbps: None,
        }
    }

    /// #2667: only a video goes into an MKV, and only with ffmpeg; a sound
    /// alone keeps its own file whatever was chosen.
    #[test]
    fn mkv_needs_a_video_and_ffmpeg() {
        let video = quality("bv*+ba/b", "mp4", Some(1080));
        let sound = quality("ba/b", "m4a", None);
        assert!(takes_container(&video));
        assert!(!takes_container(&sound));
        assert_eq!(
            container_for(&video, VideoContainer::Mkv, true),
            VideoContainer::Mkv
        );
        assert_eq!(
            container_for(&video, VideoContainer::Mkv, false),
            VideoContainer::Mp4
        );
        assert_eq!(
            container_for(&sound, VideoContainer::Mkv, true),
            VideoContainer::Mp4
        );
    }

    /// #2667: an MKV's own type, else the choice's; a name of another type
    /// (typed so) keeps it.
    #[test]
    fn the_saved_type_follows_the_choice() {
        let video = quality("bv*+ba/b", "webm", Some(1080));
        assert_eq!(saved_ext(&video, VideoContainer::Mkv), "mkv");
        assert_eq!(saved_ext(&video, VideoContainer::Mp4), "webm");
        assert_eq!(with_type("Talk.webm", "webm", "mkv"), "Talk.mkv");
        assert_eq!(with_type("Talk.MKV", "mkv", "webm"), "Talk.webm");
        assert_eq!(with_type("Talk.mp4", "webm", "mkv"), "Talk.mp4");
        assert_eq!(with_type("Talk", "webm", "mkv"), "Talk");
    }
}
