//! One download, running: the engine's [`Download`] with the bookkeeping the
//! interface needs on top of it (a rate, the name, the host).
//!
//! The engine reports a [`Snapshot`] whenever it is asked; this crate turns two
//! snapshots into the numbers a row shows, and nothing else. It owns no thread:
//! the caller's Tokio runtime runs the download, and the caller polls [`Job::poll`].

use std::path::PathBuf;
use std::time::Instant;

use mdm_core::ownrequest::OwnRequest;
use mdm_core::settings::ProxySettings;
use mdm_ipc::siterules::Applied;
use mdm_core::{Category, Segment, Status, Task};
use mdm_engine::download::State;
use mdm_engine::{Destination, Download, Error, Options, Proxy, Request, Snapshot};

/// Makes the download's folder when it isn't there yet (and any missing
/// parent), as a path typed into the new-task dialog may not exist before the
/// download starts.
fn create_folder(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| {
        mdm_core::i18n::fmt(
            mdm_core::i18n::t("The folder could not be created: {error}"),
            &[("error", &error.to_string())],
        )
    })
}

/// What checking a candidate fresh address produced (#1744).
pub enum FreshOutcome {
    /// Same file: the new address to put in place.
    Match {
        url: url::Url,
        kept: Option<Box<mdm_engine::KeptAnswer>>,
    },
    Mismatch(mdm_engine::FreshMismatch),
    /// The check itself failed, in the interface's words.
    Failed(String),
    Cancelled,
}

/// A download the interface started.
pub struct Job {
    id: u64,
    download: Download,
    dir: PathBuf,
    /// The last poll's bytes and when: a rate is a difference between two.
    last: Option<(u64, Instant)>,
    rate: u64,
    /// What to call it before the engine has settled its name.
    hint: String,
    host: String,
    /// The connection cap it was started with, for the row's "11 / 11".
    connections_max: u16,
}

impl Job {
    /// Starts downloading `url` into `dir` over at most `connections`
    /// connections. Must be called inside a Tokio runtime.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        id: u64,
        url: &str,
        dir: PathBuf,
        connections: u32,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        cookies: Option<&str>,
        referer: Option<&str>,
        post: Option<&str>,
        auth: Option<(String, String)>,
        unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
        ignore_mtime: bool,
        speed_limit: Option<u64>,
    ) -> Result<Job, String> {
        Self::start_with(
            id, url, dir, None, connections, proxy, checksum, applied, own, cookies, referer,
            post, auth, unlocker, ignore_mtime, speed_limit,
        )
    }

    /// Start a download that replaces `replace_at` as it completes (#1698):
    /// the new copy downloads to its part file and is renamed over the old
    /// file only when complete, so a failure or Stop leaves the old one.
    #[allow(clippy::too_many_arguments)]
    pub fn start_replacing(
        id: u64,
        url: &str,
        dir: PathBuf,
        replace_at: PathBuf,
        connections: u32,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        cookies: Option<&str>,
        referer: Option<&str>,
        post: Option<&str>,
        auth: Option<(String, String)>,
        unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
        ignore_mtime: bool,
        speed_limit: Option<u64>,
    ) -> Result<Job, String> {
        Self::start_with(
            id,
            url,
            dir,
            Some(replace_at),
            connections,
            proxy,
            checksum,
            applied,
            own,
            cookies,
            referer,
            post,
            auth,
            unlocker,
            ignore_mtime,
            speed_limit,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn start_with(
        id: u64,
        url: &str,
        dir: PathBuf,
        replace_at: Option<PathBuf>,
        connections: u32,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        cookies: Option<&str>,
        referer: Option<&str>,
        post: Option<&str>,
        auth: Option<(String, String)>,
        unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
        ignore_mtime: bool,
        speed_limit: Option<u64>,
    ) -> Result<Job, String> {
        // The folder may have been typed in the new-task dialog and not exist
        // yet: make it (and any missing parent) when the download starts.
        create_folder(&dir)?;
        // A site or the clipboard may hand over a bare host or a protocol-relative
        // link. Read it the way a browser would instead of failing on the url
        // crate's "relative URL without a base".
        let parsed = mdm_core::address::parse_address(url).map_err(|e| {
            let why = if matches!(e, url::ParseError::RelativeUrlWithoutBase) {
                "a full address starting with https:// is needed".to_owned()
            } else {
                e.to_string()
            };
            format!("Not a download link: {url} ({why})")
        })?;
        // The name the address gives, by the engine's own rule (percent
        // decoding, `?file=` and site link shapes), until the first answer
        // names the file.
        let hint = mdm_engine::naming::file_name(None, &parsed);
        let host = mdm_ipc::capture::host_of(parsed.as_str());

        let (req, options) = build_request(
            parsed,
            dir.clone(),
            replace_at.as_deref(),
            connections,
            proxy,
            checksum,
            applied,
            own,
            cookies,
            referer,
            post,
            auth,
            unlocker,
            ignore_mtime,
            speed_limit,
        )?;
        let connections = options.max_connections;
        let download = Download::start(req, options);
        Ok(Job {
            id,
            download,
            dir,
            last: None,
            rate: 0,
            hint,
            host,
            connections_max: connections.min(u32::from(u16::MAX)) as u16,
        })
    }

    /// Continues a download that stopped, from the state the engine left beside
    /// its part file. The state carries the address and the destination, so the
    /// caller only says where the file was going. Its own request settings
    /// (#1778, #2429) are given again as they are when it starts.
    #[allow(clippy::too_many_arguments)]
    pub fn resume(
        id: u64,
        dest: PathBuf,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        limit: u32,
        speed_limit: Option<u64>,
        cookies: Option<&str>,
        referer: Option<&str>,
        auth: Option<(String, String)>,
        replace_existing: bool,
    ) -> Result<Job, String> {
        let dir = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        create_folder(&dir)?;
        let state = mdm_engine::state::state_path(&dest);
        let saved = mdm_engine::state::ResumeState::load(&state).map_err(|why| why)?;
        let mut headers = Vec::new();
        if let Some(cookies) = cookies {
            headers.push(("Cookie".into(), cookies.to_owned()));
        }
        if let Some(referer) = referer.and_then(|r| mdm_core::address::sent_referrer(&saved.url, r)) {
            headers.push(("Referer".into(), referer));
        }
        if let Some((name, value)) = auth {
            headers.push((name, value));
        }
        headers.extend(applied.headers.iter().cloned());
        let req = Request::with_headers(
            saved.url.clone(),
            Destination::Dir(dir.clone()),
            &headers,
        );
        let connections = applied
            .connections
            .unwrap_or(limit)
            .clamp(1, mdm_engine::download::MAX_CONNECTIONS_UNLOCKED);
        let mut options = Options {
            max_connections: connections,
            proxy: engine_proxy(proxy),
            checksum: mdm_engine::verify::Hash::parse(checksum),
            mirrors: own.mirror_urls(),
            speed_limit,
            replace_existing,
            ..Options::default()
        };
        apply_agent(&mut options, applied);
        options.browser_first = applied.browser_like;
        let download = Download::resume(state, req.headers, options).map_err(|e| e.to_string())?;
        let hint = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "download".into());
        Ok(Job {
            id,
            download,
            dir,
            last: None,
            rate: 0,
            hint,
            host: String::new(),
            connections_max: connections.min(u32::from(u16::MAX)) as u16,
        })
    }

    /// The id its row carries.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Its state now, as a row shows it. The rate is measured between calls, so
    /// this must be called at a steady pace (the interface's 8 Hz is right).
    pub fn poll(&mut self) -> Task {
        let snap = self.download.snapshot();
        let now = Instant::now();
        if let Some((was, at)) = self.last {
            let elapsed = now.duration_since(at).as_secs_f64();
            if elapsed >= 0.05 {
                let gained = snap.downloaded.saturating_sub(was);
                // The engine's counter moves in bursts (a connection flushes a
                // segment's worth at once), so one sample is noise: the row
                // shows a smoothed rate rather than the last interval's.
                let instant = gained as f64 / elapsed;
                self.rate = if self.rate == 0 {
                    instant as u64
                } else {
                    (self.rate as f64 * 0.7 + instant * 0.3) as u64
                };
            }
        }
        self.last = Some((snap.downloaded, now));

        let status = status_of(&snap);
        if !matches!(status, Status::Running | Status::Connecting) {
            self.rate = 0;
        }

        if let Some(host) = snap.url.host_str()
            && !host.is_empty()
        {
            self.host = host.to_string();
        }
        let mut task = Task::new(self.id, self.name(&snap), self.dir.clone());
        task.source = snap.url.to_string();
        task.host = self.host.clone();
        task.size = snap.size;
        task.done = snap.downloaded;
        task.status = status;
        task.error = describe(snap.failure.as_ref(), snap.error.as_ref());
        // Whether this failure may pass, so the row can be tried again by
        // itself (#2694), and a busy server's own waiting time.
        if let Some(failure) = snap.failure.as_ref() {
            task.transient = failure.transient();
            if let mdm_engine::Error::Throttled(_, Some(after)) = failure {
                task.retry_after = Some(after.as_secs());
            }
        }
        // Whether this failure is a dead address a fresh one would mend (#1744).
        task.waits_for_address = snap
            .failure
            .as_ref()
            .is_some_and(|failure| failure.wants_new_address());
        task.rate = self.rate;
        task.connections = snap.connections.len() as u16;
        task.connections_max = self.connections_max;
        task.segments = snap
            .segments
            .iter()
            .map(|s| Segment {
                start: s.start,
                cursor: s.cursor,
                end: s.end,
            })
            .collect();
        task
    }

    /// Caps how fast it goes, in bytes a second; `None` lifts the cap.
    pub fn set_limit(&self, bytes_per_second: Option<u64>) {
        self.download.set_speed_limit(bytes_per_second);
    }

    /// Changes its number of connections while it runs (#2687): fewer close as
    /// soon as they have written what they received, more open within what its
    /// server allows. The row's "open / allowed" then counts towards `n`.
    pub fn set_connections(&mut self, n: u32) {
        self.download.set_connections(n);
        self.connections_max = n.min(u32::from(u16::MAX)) as u16;
    }

    /// Stop it: the connections close and what arrived stays on disk.
    pub fn cancel(&self) {
        self.download.cancel();
    }

    /// Is it finished, one way or another?
    pub fn is_over(&self) -> bool {
        matches!(
            self.download.snapshot().state,
            State::Done | State::Failed | State::Cancelled
        )
    }

    fn name(&self, snap: &Snapshot) -> String {
        snap.file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.hint.clone())
    }
}

/// A request and the engine's options for a download or a fresh-address
/// check (#1744): the browser's cookies, Referer and authorization, the site
/// rules' headers, its own request settings and mirror addresses.
#[allow(clippy::too_many_arguments)]
fn build_request(
    parsed: url::Url,
    dir: PathBuf,
    replace_at: Option<&std::path::Path>,
    connections: u32,
    proxy: &ProxySettings,
    checksum: &str,
    applied: &Applied,
    own: &OwnRequest,
    cookies: Option<&str>,
    referer: Option<&str>,
    post: Option<&str>,
    auth: Option<(String, String)>,
    unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
    ignore_mtime: bool,
    speed_limit: Option<u64>,
) -> Result<(Request, Options), String> {
    let mut headers = Vec::new();
    if let Some(cookies) = cookies {
        headers.push(("Cookie".into(), cookies.to_owned()));
    }
    // The page the browser captured the link from. File hosts that check
    // it answer 403 without one; the browser's own policy decides how much
    // of the page address to send.
    if let Some(referer) = referer.and_then(|r| mdm_core::address::sent_referrer(&parsed, r)) {
        headers.push(("Referer".into(), referer));
    }
    // A Sites Logins entry for this host: Basic (or Bearer) authorization,
    // scoped to this request so a redirect to another host drops it.
    if let Some((name, value)) = auth {
        headers.push((name, value));
    }
    // Site rules are appended last so they replace a header the browser
    // handed over (a rule's Referer wins over the captured one).
    headers.extend(applied.headers.iter().cloned());
    let dest = match replace_at {
        Some(path) => Destination::File(path.to_owned()),
        None => Destination::Dir(dir),
    };
    let req = Request::with_headers(parsed, dest, &headers);
    let connections = applied.connections.unwrap_or(connections);
    let mut options = Options {
        max_connections: connections,
        proxy: engine_proxy(proxy),
        checksum: mdm_engine::verify::Hash::parse(checksum),
        ignore_mtime,
        speed_limit,
        // A Redownload keeps the old file until the new copy completes (#1698).
        replace_existing: replace_at.is_some(),
        // Mirrors (#2429): other addresses of the same file.
        mirrors: own.mirror_urls(),
        ..Options::default()
    };
    apply_agent(&mut options, applied);
    options.browser_first = applied.browser_like;
    options.unlocker = unlocker;
    if let Some(body) = post {
        mdm_engine::download::set_post(&mut options, body);
    }
    Ok((req, options))
}

/// The text the settings keep, turned into the choice the engine uses. The
/// mapping lives in core so the engine and the video helpers cannot drift.
fn engine_proxy(p: &ProxySettings) -> Proxy {
    mdm_core::settings::engine_proxy(p)
}

/// Puts the User-Agent a site rule or the download's own settings chose into
/// the engine's options (#1778). A User-Agent named as a header wins like any
/// other header; keep the options' agent in step since the browser-like
/// client reads it too. A chosen agent is sent as it is: no fallback.
fn apply_agent(options: &mut Options, applied: &Applied) {
    if let Some(agent) = &applied.user_agent {
        options.speak_as(agent.clone());
        options.agent_fallback = None;
        options.own_agent = None;
    }
    if let Some((_, agent)) = applied
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
    {
        options.speak_as(agent.clone());
        options.agent_fallback = None;
        options.own_agent = None;
    }
}

/// Why a download failed, in the interface's words. The engine words its
/// failures in English (it is also a command line); the failure it carries as
/// data is what lets a window say the same thing in the interface's language.
/// The source texts are the original interface's (`crates/app/src/errors.rs`),
/// so the shared catalogs translate every one of them in all 91 languages.
fn describe(failure: Option<&Error>, english: Option<&String>) -> Option<String> {
    use mdm_core::i18n::{fmt, t};
    let text = match failure? {
        Error::Status(code) => fmt(
            t("the server answered {status}"),
            &[("status", &code.as_u16().to_string())],
        ),
        Error::BotCheck => t("this site lets only browsers through; Alt+click the link").to_owned(),
        Error::Throttled(code, _) => fmt(
            t("the server is busy ({status}); try again later"),
            &[("status", &code.as_u16().to_string())],
        ),
        Error::ShortBody => t("the connection closed before the part was complete").to_owned(),
        Error::FileChanged => t("the file changed on the server").to_owned(),
        Error::NoRanges => {
            t("the server can't send parts of the file, so it can't be resumed").to_owned()
        }
        Error::DiskFull => t("the disk is full").to_owned(),
        Error::ChecksumMismatch(algo) => fmt(
            t("the file's {algorithm} checksum doesn't match (the data is kept; redownload it)"),
            &[("algorithm", algo)],
        ),
        Error::DriveGone => t("the drive or network share is no longer available").to_owned(),
        Error::DestinationUnavailable(at) => fmt(
            t("the folder {path} is not available (drive removed or network share offline?)"),
            &[("path", &at.display().to_string())],
        ),
        Error::InUse(at) => fmt(
            t("already being downloaded: {path}"),
            &[("path", &at.display().to_string())],
        ),
        Error::BadState(why) => fmt(
            t("cannot resume: {detail}"),
            &[("detail", &why.to_string())],
        ),
        Error::Io(why) => fmt(
            t("disk error: {error}"),
            &[("error", &why.to_string())],
        ),
        Error::BadRange(what) => fmt(
            t("the server sent an unexpected part of the file ({detail})"),
            &[("detail", what)],
        ),
        Error::GotWebPage => t(
            "the site sent a web page instead of the file (a waiting page, a captcha or a sign-in): open the link in your browser, finish there, and the download comes back to MDM",
        )
        .to_owned(),
        Error::Cancelled => return None,
        Error::Http(why) => {
            if why.is_connect() {
                t("cannot connect to the server").to_owned()
            } else if why.is_timeout() {
                t("the server did not answer in time").to_owned()
            } else if why.is_body() || why.is_decode() {
                t("the connection was lost while receiving data").to_owned()
            } else if why.is_redirect() {
                t("too many redirects").to_owned()
            } else {
                t("network error").to_owned()
            }
        }
        // Everything else keeps the engine's own words until it is worded here.
        _ => english.cloned()?,
    };
    Some(text)
}

/// The engine's finer states, as a row's chip says them.
fn status_of(snap: &Snapshot) -> Status {
    match snap.state {
        State::Probing => Status::Connecting,
        State::Downloading | State::Verifying | State::Completing | State::Merging => Status::Running,
        State::Stopping | State::Cancelled => Status::Paused,
        State::Done => Status::Done,
        State::Failed => Status::Failed,
    }
}

/// Where the engine keeps this file's resume state.
pub fn state_path(dest: &std::path::Path) -> std::path::PathBuf {
    mdm_engine::state::state_path(dest)
}

/// Is there a resume state beside this file, so it can be continued rather
/// than fetched again?
pub fn can_resume(dest: &std::path::Path) -> bool {
    mdm_engine::state::state_path(dest).is_file()
}

/// The category a finished download files under, for the sidebar's tree.
pub fn category_of(task: &Task) -> Category {
    Category::of(&task.name)
}

/// The runtime the downloads run on. The interface owns one for the whole
/// program; the engine's tasks live and die with it.
pub struct Runner {
    rt: tokio::runtime::Runtime,
}

impl Runner {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self {
            rt: tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("mdm-downloads")
                .build()?,
        })
    }

    /// The runtime downloads run on. The remote-control server uses the same
    /// one, so one process has one set of I/O threads.
    pub fn handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    /// Starts a download. `Job::start` has to run inside the runtime, which is
    /// what `enter` does on this thread for the one call that spawns it.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        id: u64,
        url: &str,
        dir: PathBuf,
        connections: u32,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        cookies: Option<&str>,
        referer: Option<&str>,
        post: Option<&str>,
        auth: Option<(String, String)>,
        unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
        ignore_mtime: bool,
        speed_limit: Option<u64>,
    ) -> Result<Job, String> {
        let _inside = self.rt.enter();
        Job::start(
            id, url, dir, connections, proxy, checksum, applied, own, cookies, referer, post,
            auth, unlocker, ignore_mtime, speed_limit,
        )
    }

    /// Starts a download that replaces `replace_at` as it completes (#1698).
    #[allow(clippy::too_many_arguments)]
    pub fn start_replacing(
        &self,
        id: u64,
        url: &str,
        dir: PathBuf,
        replace_at: PathBuf,
        connections: u32,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        cookies: Option<&str>,
        referer: Option<&str>,
        post: Option<&str>,
        auth: Option<(String, String)>,
        unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
        ignore_mtime: bool,
        speed_limit: Option<u64>,
    ) -> Result<Job, String> {
        let _inside = self.rt.enter();
        Job::start_replacing(
            id, url, dir, replace_at, connections, proxy, checksum, applied, own, cookies, referer,
            post, auth, unlocker, ignore_mtime, speed_limit,
        )
    }

    /// Continues a stopped download from its state file.
    #[allow(clippy::too_many_arguments)]
    pub fn resume(
        &self,
        id: u64,
        dest: PathBuf,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        limit: u32,
        speed_limit: Option<u64>,
        cookies: Option<&str>,
        referer: Option<&str>,
        auth: Option<(String, String)>,
        replace_existing: bool,
    ) -> Result<Job, String> {
        let _inside = self.rt.enter();
        Job::resume(
            id,
            dest,
            proxy,
            checksum,
            applied,
            own,
            limit,
            speed_limit,
            cookies,
            referer,
            auth,
            replace_existing,
        )
    }

    /// Checks a candidate fresh address (#1744) on this runtime and leaves
    /// its outcome in `slot`. Returns the handle to abort it when the waiting
    /// window closes.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_fresh_check(
        &self,
        slot: std::sync::Arc<std::sync::Mutex<Option<FreshOutcome>>>,
        url: &str,
        dir: PathBuf,
        connections: u32,
        proxy: &ProxySettings,
        checksum: &str,
        applied: &Applied,
        own: &OwnRequest,
        cookies: Option<&str>,
        referer: Option<&str>,
        post: Option<&str>,
        auth: Option<(String, String)>,
        unlocker: Option<std::sync::Arc<dyn mdm_engine::Unlocker>>,
        ignore_mtime: bool,
        state_file: Option<PathBuf>,
        size: Option<u64>,
        file_name: String,
        expected_type: Option<String>,
    ) -> Result<tokio::task::AbortHandle, String> {
        let parsed = mdm_core::address::parse_address(url).map_err(|e| e.to_string())?;
        let (req, options) = build_request(
            parsed.clone(),
            dir,
            None,
            connections,
            proxy,
            checksum,
            applied,
            own,
            cookies,
            referer,
            post,
            auth,
            unlocker,
            ignore_mtime,
            None,
        )?;
        let expect = mdm_engine::FreshExpect {
            state_file,
            size,
            file_name,
            expected_type,
        };
        let handle = self.rt.spawn(async move {
            let outcome = match mdm_engine::check_fresh_address(
                parsed.clone(),
                req.headers,
                &options,
                expect,
            )
            .await
            {
                Ok(mdm_engine::FreshCheck::Match { kept, .. }) => FreshOutcome::Match {
                    url: parsed,
                    kept,
                },
                Ok(mdm_engine::FreshCheck::Mismatch(m)) => FreshOutcome::Mismatch(m),
                Err(Error::Cancelled) => FreshOutcome::Cancelled,
                Err(e) => FreshOutcome::Failed(
                    describe(Some(&e), None).unwrap_or_else(|| e.to_string()),
                ),
            };
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
        });
        Ok(handle.abort_handle())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdm_core::settings::ProxyMode;

    #[test]
    fn a_missing_download_folder_is_made_when_the_download_starts() {
        let root = std::env::temp_dir().join(format!("mdm-create-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let nested = root.join("typed").join("by").join("hand");
        create_folder(&nested).expect("missing folders are made");
        assert!(nested.is_dir());
        // A plain file where the folder should go is reported, not ignored.
        let file = root.join("not-a-folder");
        std::fs::write(&file, b"x").unwrap();
        assert!(create_folder(&file).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_proxy_becomes_an_engine_choice() {
        let mut proxy = ProxySettings::default();
        assert_eq!(proxy.mode, ProxyMode::System, "the upstream default");
        assert_eq!(engine_proxy(&proxy), Proxy::System);

        proxy.mode = ProxyMode::None;
        assert_eq!(engine_proxy(&proxy), Proxy::Direct);

        proxy.mode = ProxyMode::System;
        assert_eq!(engine_proxy(&proxy), Proxy::System);

        proxy.mode = ProxyMode::Manual;
        proxy.url = "http://proxy.test:8080".into();
        proxy.user = "me".into();
        proxy.password = "secret".into();
        proxy.https = false;
        assert_eq!(
            engine_proxy(&proxy),
            Proxy::Manual {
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
            Proxy::Pac {
                script: "function FindProxyForURL(u, h) { return 'DIRECT'; }".into(),
            }
        );
    }

    /// Redownload writes the new copy to the part file and replaces the old
    /// finished file only as it completes (#1698), in the same place and name.
    #[test]
    fn replacing_download_keeps_the_old_file_until_complete_then_overwrites_it() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!(
            "mdm-replacing-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("file.bin");
        std::fs::write(&dest, b"old").unwrap();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let body = b"new-content";
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });

        let runner = Runner::new().unwrap();
        let mut job = runner
            .start_replacing(
                1,
                &format!("http://{addr}/file.bin"),
                dir.clone(),
                dest.clone(),
                1,
                &ProxySettings::default(),
                "",
                &Applied::default(),
                &OwnRequest::default(),
                None,
                None,
                None,
                None,
                None,
                false,
                None,
            )
            .unwrap();
        let mut done = false;
        for _ in 0..300 {
            let task = job.poll();
            if task.status == Status::Done {
                done = true;
                break;
            }
            if task.status == Status::Failed {
                panic!("download failed: {:?}", task.error);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(done, "download did not finish");
        assert_eq!(std::fs::read(&dest).unwrap(), b"new-content");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
