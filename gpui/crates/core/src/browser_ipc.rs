//! The command channel between our browser extension's native host and the app.
//!
//! Our helper (`com.misterdownloadmanager.gpui.host`) reads our own
//! `browser-port.json` to find a running app. The extension's message format
//! is unchanged — only the host name and the endpoint file are ours.
//!
//! Besides the plain "add a download" command, the browser's quality menu and
//! its popup ask questions that need a JSON answer. Those requests carry a
//! reply channel: the socket thread hands them to the UI, which writes the
//! answer on its next tick. A request the UI never answers times out, so a
//! busy window can never hang the helper.

use std::io::{BufRead, BufReader, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// How long the socket thread waits for the UI's answer before giving up.
const REPLY_WAIT: Duration = Duration::from_secs(5);

/// Our own data folder, where the helper finds our endpoint file. Never the
/// stock app's folder: that belongs to another program.
pub fn endpoint_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MDM_IPC_DIR") {
        return PathBuf::from(dir);
    }
    crate::store::data_dir()
}

/// The file our helper reads to find the running app.
fn endpoint_file() -> PathBuf {
    endpoint_dir().join("browser-port.json")
}

/// A link captured by the browser, with the bits worth keeping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub url: String,
    pub dir: Option<String>,
    pub name: Option<String>,
    pub referer: Option<String>,
    pub checksum: Option<String>,
    /// The `Cookie` header from the browser, for downloads that need a login.
    pub cookies: Option<String>,
    /// The address after redirects: what the engine should actually fetch.
    pub final_url: Option<String>,
    /// A form POST's body, when the browser captured one.
    pub post: Option<String>,
    /// From the browser's private window.
    pub private: bool,
    /// The proxy the browser used for this address, if any.
    pub proxy: Option<String>,
    pub proxy_pac: Option<String>,
}

/// What we write for the helper to find us.
#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
    pid: u32,
}

/// The browser popup's list request: which downloads, and how many.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RecentAsk {
    pub filter: String,
    pub search: String,
    pub limit: usize,
}

/// One of the popup's buttons on a download.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RecentAct {
    pub act: String,
    pub id: u64,
}

/// One part of a long list of links from a page.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct LinksPart {
    pub batch: String,
    pub index: usize,
    pub count: usize,
}

impl LinksPart {
    /// A part we can place: a batch name and a position below its count.
    pub fn valid(&self) -> bool {
        !self.batch.is_empty()
            && self.batch.len() <= 64
            && self.batch.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && self.count > 0
            && self.index < self.count
    }
}

/// A page the browser's quality menu wants looked up.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VideoLookup {
    pub address: String,
    pub title: Option<String>,
    /// The page the button was on, and the stream its player plays.
    pub page: Option<String>,
    pub src: Option<String>,
    /// The page's `Cookie` header, for look-ups that need a login.
    pub cookies: Option<String>,
    /// The browser's full cookie jar, so yt-dlp can send site cookies to
    /// other hosts (a video stream on a different subdomain, for example).
    #[serde(default, alias = "cookieJar")]
    pub cookie_jar: Vec<mdm_ipc::BrowserCookie>,
    /// The browser's cookie store (Firefox containers): a choice is only
    /// taken from the same store it looked the page up in.
    pub store_id: Option<String>,
}

impl VideoLookup {
    /// yt-dlp looks up the stream when there is one, else the page.
    pub fn target(&self) -> &str {
        for candidate in [self.src.as_deref(), self.page.as_deref(), Some(self.address.as_str())] {
            if let Some(value) = candidate
                && !value.is_empty()
            {
                return value;
            }
        }
        ""
    }
}

/// A choice made in the browser's quality menu.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VideoPick {
    pub token: String,
    pub choice: usize,
    pub store_id: Option<String>,
}

/// One request from the helper, already sorted into its kind.
pub enum Request {
    /// A plain link to download, handled exactly as before.
    Capture(Capture),
    /// The popup asks for its list of downloads.
    Recent { ask: RecentAsk, reply: SyncSender<String> },
    /// The popup asks to act on one download.
    RecentAct { act: RecentAct, reply: SyncSender<String> },
    /// The quality menu asks us to look a page up, with the browser's request
    /// context (Referer, Origin, User-Agent, cookies, private window).
    VideoLookup { lookup: VideoLookup, context: mdm_ipc::Command, reply: SyncSender<String> },
    /// The quality menu asks how a look-up is going.
    VideoPoll { token: String, reply: SyncSender<String> },
    /// The quality menu picks one of the qualities.
    VideoPick { pick: VideoPick, reply: SyncSender<String> },
    /// A button in the extension: open/show a window, reveal a download, or
    /// ask about the video button's panel rules.
    UiControl { kind: String, value: Option<String>, reply: SyncSender<String> },
    /// Links from a page, possibly one part of a longer list.
    Links {
        urls: Vec<String>,
        referer: Option<String>,
        cookies: Option<String>,
        part: Option<LinksPart>,
        reply: SyncSender<String>,
    },
}

/// One line from the helper: the token plus a flattened command.
#[derive(Deserialize)]
struct Envelope {
    token: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    dir: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, alias = "referrer")]
    referer: Option<String>,
    #[serde(default)]
    checksum: Option<String>,
    #[serde(default)]
    cookies: Option<String>,
    #[serde(default, alias = "userAgent")]
    user_agent: Option<String>,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default, alias = "pageUrl")]
    page_url: Option<String>,
    #[serde(default, alias = "cookieJar")]
    cookie_jar: Vec<mdm_ipc::BrowserCookie>,
    #[serde(default, alias = "finalUrl")]
    final_url: Option<String>,
    #[serde(default)]
    post: Option<String>,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    proxy: Option<String>,
    #[serde(default, alias = "proxyPac")]
    proxy_pac: Option<String>,
    #[serde(default)]
    recent: Option<RecentAsk>,
    #[serde(default)]
    recent_act: Option<RecentAct>,
    #[serde(default)]
    video_lookup: Option<VideoLookup>,
    #[serde(default)]
    video_poll: Option<String>,
    #[serde(default)]
    video_pick: Option<VideoPick>,
    #[serde(default)]
    open: Option<bool>,
    #[serde(default, alias = "openOptions")]
    open_options: Option<serde_json::Value>,
    #[serde(default, alias = "showDownload")]
    show_download: Option<String>,
    #[serde(default, alias = "showSite")]
    show_site: Option<String>,
    #[serde(default, alias = "hideSite")]
    hide_site: Option<String>,
    #[serde(default)]
    panel: Option<serde_json::Value>,
    #[serde(default, alias = "excludeSite")]
    exclude_site: Option<String>,
    #[serde(default, alias = "includeSite")]
    include_site: Option<String>,
    #[serde(default)]
    links: Vec<String>,
    #[serde(default, alias = "linksPart")]
    links_part: Option<LinksPart>,
    // Acknowledged but not implemented: an automation query, a pair request,
    // or any of the other commands beyond IDM. Recognising them lets us answer
    // honestly instead of mistaking them for a download.
    #[serde(default)]
    query: Option<serde_json::Value>,
    #[serde(default)]
    api: Option<serde_json::Value>,
    #[serde(default)]
    action: Option<serde_json::Value>,
    #[serde(default)]
    pair: bool,
}

impl Envelope {
    fn wants_reply(&self) -> bool {
        self.recent.is_some()
            || self.recent_act.is_some()
            || self.video_lookup.is_some()
            || self.video_poll.is_some()
            || self.video_pick.is_some()
            || self.open.unwrap_or(false)
            || self.open_options.is_some()
            || self.show_download.is_some()
            || self.show_site.is_some()
            || self.hide_site.is_some()
            || self.panel.is_some()
            || self.exclude_site.is_some()
            || self.include_site.is_some()
            || !self.links.is_empty()
            || self.query.is_some()
            || self.api.is_some()
            || self.action.is_some()
            || self.pair
            // A download whose checksum is expected gets an answer, so a bad
            // hash can be reported instead of silently starting the download.
            || (self.url.is_some() && self.checksum.is_some())
    }

    /// The browser's request context in the stock app's own form, so the
    /// video helpers can take it unchanged.
    fn command(&self) -> mdm_ipc::Command {
        mdm_ipc::Command {
            url: self.url.clone(),
            dir: self.dir.clone(),
            name: self.name.clone(),
            referer: self.referer.clone(),
            page_url: self.page_url.clone(),
            origin: self.origin.clone(),
            cookies: self.cookies.clone(),
            cookie_jar: self.cookie_jar.clone(),
            user_agent: self.user_agent.clone(),
            final_url: self.final_url.clone(),
            post: self.post.clone(),
            private: self.private,
            proxy: self.proxy.clone(),
            proxy_pac: self.proxy_pac.clone(),
            ..Default::default()
        }
    }

    fn capture(&self) -> Option<Capture> {
        let url = self.url.clone()?;
        Some(Capture {
            url,
            dir: self.dir.clone(),
            name: self.name.clone(),
            referer: self.referer.clone(),
            checksum: self.checksum.clone(),
            cookies: self.cookies.clone(),
            final_url: self.final_url.clone(),
            post: self.post.clone(),
            private: self.private,
            proxy: self.proxy.clone(),
            proxy_pac: self.proxy_pac.clone(),
        })
    }
}

/// Turn a parsed line into one of the requests we can answer. `Some` requests
/// carry `reply`; the caller waits on its receiver for the UI's JSON answer.
fn classify(env: Envelope, reply: SyncSender<String>) -> Option<Request> {
    if let Some(ask) = env.recent {
        return Some(Request::Recent { ask, reply });
    }
    if let Some(act) = env.recent_act {
        return Some(Request::RecentAct { act, reply });
    }
    if let Some(lookup) = env.video_lookup.clone() {
        let mut context = env.command();
        // Older extensions send the page's cookies inside `video_lookup`
        // rather than on the flattened command.
        if context.cookies.is_none() {
            context.cookies = lookup.cookies.clone();
        }
        if context.cookie_jar.is_empty() {
            context.cookie_jar = lookup.cookie_jar.clone();
        }
        return Some(Request::VideoLookup { lookup, context, reply });
    }
    if let Some(token) = env.video_poll {
        return Some(Request::VideoPoll { token, reply });
    }
    if let Some(pick) = env.video_pick {
        return Some(Request::VideoPick { pick, reply });
    }
    if !env.links.is_empty() {
        return Some(Request::Links {
            urls: env.links,
            referer: env.referer,
            cookies: env.cookies,
            part: env.links_part,
            reply,
        });
    }
    let control = if env.open.unwrap_or(false) {
        Some(("open", None))
    } else if env.open_options.is_some() {
        Some(("open-options", None))
    } else if let Some(addr) = env.show_download {
        Some(("show-download", Some(addr)))
    } else if env.show_site.is_some() {
        Some(("show-site", None))
    } else if env.hide_site.is_some() {
        Some(("hide-site", None))
    } else if env.panel.is_some() {
        Some(("panel", env.url.clone()))
    } else if let Some(host) = env.exclude_site {
        Some(("exclude-site", Some(host)))
    } else if let Some(host) = env.include_site {
        Some(("include-site", Some(host)))
    } else {
        None
    };
    if let Some((kind, value)) = control {
        return Some(Request::UiControl { kind: kind.into(), value, reply });
    }
    None
}

/// The listening end, kept alive for the app's lifetime.
pub struct BrowserIpc {
    rx: Receiver<Request>,
    port: u16,
    token: String,
}

impl BrowserIpc {
    /// Start listening and publish the endpoint. Returns `None` when the port
    /// could not be bound or the endpoint file could not be written.
    pub fn start() -> Option<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).ok()?;
        let port = listener.local_addr().ok()?.port();
        let token = make_token();
        let endpoint = endpoint_file();
        if let Some(dir) = endpoint.parent() {
            std::fs::create_dir_all(dir).ok()?;
        }
        let json = serde_json::to_vec(&Endpoint {
            port,
            token: token.clone(),
            pid: std::process::id(),
        })
        .ok()?;
        std::fs::write(&endpoint, json).ok()?;

        let (tx, rx) = channel();
        let listener_token = token.clone();
        std::thread::Builder::new()
            .name("mdm-browser-ipc".into())
            .spawn(move || accept_loop(listener, listener_token, tx))
            .ok()?;
        Some(Self { rx, port, token })
    }

    /// The next request from the browser, if any.
    pub fn take(&self) -> Option<Request> {
        self.rx.try_recv().ok()
    }

    /// Re-publish our endpoint if something overwrote it with a stale one.
    /// Another copy's crash can leave a `browser-port.json` naming a dead port; until
    /// it is fixed the browser hands downloads to a socket nobody owns (and
    /// they end up in the browser's own list).
    pub fn repair(&self) {
        let path = endpoint_file();
        let stale = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Endpoint>(&bytes).ok())
            .is_none_or(|ep| ep.pid != std::process::id());
        if stale {
            let json = serde_json::to_vec(&Endpoint {
                port: self.port,
                token: self.token.clone(),
                pid: std::process::id(),
            });
            if let Ok(json) = json {
                let _ = std::fs::write(path, json);
            }
        }
    }
}

impl Drop for BrowserIpc {
    fn drop(&mut self) {
        clear_endpoint_if_ours(Some(&self.token));
    }
}

/// Remove our endpoint, but never one that belongs to another copy of the
/// app (or the stock one): another process may have published it after us.
fn clear_endpoint_if_ours(token: Option<&str>) {
    let path = endpoint_file();
    let ours = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Endpoint>(&bytes).ok())
        .is_some_and(|ep| {
            ep.pid == std::process::id()
                && token.is_none_or(|token| ep.token == token)
        });
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

/// Remove the endpoint on a clean quit, so a later helper doesn't talk to a
/// port nobody owns.
pub fn clear_endpoint() {
    clear_endpoint_if_ours(None);
}

/// The main program beside our helper. Both binaries ship in one folder.
/// When the helper was copied to a browser-safe folder, an `app-path` file
/// there names the real program (the copy's own folder has no main binary).
fn main_program() -> Option<std::path::PathBuf> {
    let exe = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let dir = exe.parent()?;
    if let Ok(path) = std::fs::read_to_string(dir.join("app-path")) {
        let path = path.trim();
        if !path.is_empty() && std::path::Path::new(path).is_file() {
            return Some(std::path::PathBuf::from(path));
        }
    }
    Some(dir.join(format!(
        "misterdownloadmanager-gpui{}",
        std::env::consts::EXE_SUFFIX
    )))
}

/// Deliver a download, starting the app first when it isn't running. The
/// stock host does the same: an extension must work without the user having
/// opened the manager by hand. The app is started detached, outside the
/// browser's process tree (browsers kill a host's whole tree).
pub fn deliver_or_start_line(line: &str) -> bool {
    deliver_or_start_line_reply(line).is_some_and(|answer| answer == "ok")
}

/// Send one line, starting the app first when it isn't running. Unlike
/// [`deliver_or_start_line`] this returns the app's answer whatever it is, so
/// a popup question (which answers with JSON) survives an app that was not
/// open yet.
pub fn deliver_or_start_line_reply(line: &str) -> Option<String> {
    if let Some(answer) = deliver_line(line) {
        return Some(answer);
    }
    // Nothing is listening at our port. Starting a second copy would be
    // stopped by the single-instance lock, so this is safe even after a crash
    // left a stale endpoint file.
    if !start_app() {
        return None;
    }
    // The new app writes browser-port.json as it comes up; retry while it does.
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(150));
        if let Some(answer) = deliver_line(line) {
            return Some(answer);
        }
    }
    None
}

/// Start the app detached, outside the browser's process tree (browsers kill
/// a native host's whole tree). Also used by the extension's "Open" button
/// when no copy is running yet.
pub fn start_app() -> bool {
    let Some(app) = main_program() else {
        return false;
    };
    if !app.is_file() {
        return false;
    }
    let mut command = std::process::Command::new(&app);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    command.spawn().is_ok()
}

/// Send one already-built JSON line (with the token added here) to the app and
/// return its one-line answer. The helper passes a popup or quality-menu
/// question through this, unchanged apart from the token.
pub fn deliver_line(line: &str) -> Option<String> {
    let json = std::fs::read(endpoint_file()).ok()?;
    let endpoint: Endpoint = serde_json::from_slice(&json).ok()?;
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port)),
        std::time::Duration::from_millis(500),
    )
    .ok()?;
    let mut body: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(line).ok()?;
    body.insert("token".into(), serde_json::json!(endpoint.token));
    stream
        .write_all(format!("{}\n", serde_json::Value::Object(body)).as_bytes())
        .ok()?;
    let mut answer = String::new();
    BufReader::new(&stream).read_line(&mut answer).ok()?;
    Some(answer.trim().to_owned())
}

fn make_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{:016x}{:016x}{:016x}",
        nanos,
        std::process::id() as u128,
        nanos ^ (std::process::id() as u128).wrapping_mul(0x9e3779b97f4a7c15)
    )
}

fn accept_loop(listener: TcpListener, token: String, tx: Sender<Request>) {
    for conn in listener.incoming().flatten() {
        if !conn.peer_addr().is_ok_and(|addr| addr.ip().is_loopback()) {
            continue;
        }
        let token = token.clone();
        let tx = tx.clone();
        std::thread::spawn(move || handle(conn, &token, &tx));
    }
}

fn handle(conn: TcpStream, token: &str, tx: &Sender<Request>) {
    let mut reader = BufReader::new(&conn);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    // A web page probing the port doesn't get an answer, as in the original.
    if line.starts_with("GET ") || line.starts_with("POST ") {
        return;
    }
    let mut conn = conn;
    let answer: String = match serde_json::from_str::<Envelope>(&line) {
        Ok(env) if env.token == token => {
            if env.wants_reply() {
                // Questions that need a JSON line carry a reply channel. The
                // UI answers on its next tick; a stuck UI times out.
                let (rtx, rrx) = sync_channel(1);
                match classify(env, rtx) {
                    Some(request) => {
                        if tx.send(request).is_err() {
                            "gone".into()
                        } else {
                            rrx.recv_timeout(REPLY_WAIT)
                                .unwrap_or_else(|_| "timeout".into())
                        }
                    }
                    // Recognised but not implemented (automation query, pair,
                    // a checksum add): answer honestly rather than pretending.
                    None => "not-supported".into(),
                }
            } else if let Some(capture) = env.capture() {
                match tx.send(Request::Capture(capture)) {
                    Ok(()) => "ok".into(),
                    Err(_) => "gone".into(),
                }
            } else {
                "refused".into()
            }
        }
        Ok(_) => "refused".into(),
        Err(_) => "refused".into(),
    };
    let _ = writeln!(conn, "{answer}");
    let _ = conn.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_lookup_uses_the_stream_then_the_page() {
        let lookup: VideoLookup = serde_json::from_str(
            r#"{"page":"https://site.test/watch","src":"https://cdn.test/v.mp4"}"#,
        )
        .unwrap();
        assert_eq!(lookup.target(), "https://cdn.test/v.mp4");
        let page_only: VideoLookup = serde_json::from_str(
            r#"{"page":"https://site.test/watch"}"#,
        )
        .unwrap();
        assert_eq!(page_only.target(), "https://site.test/watch");
    }

    #[test]
    fn a_video_lookup_keeps_the_browsers_request_context() {
        let env: Envelope = serde_json::from_str(
            r#"{"token":"t","video_lookup":{"address":"https://x.test/v","store_id":"work"},"referer":"https://x.test/watch","pageUrl":"https://x.test/watch","origin":"https://x.test","userAgent":"Browser/2","cookieJar":[{"name":"sid","value":"1","domain":".x.test"}],"private":true}"#,
        )
        .unwrap();
        let command = env.command();
        assert_eq!(command.referer.as_deref(), Some("https://x.test/watch"));
        assert_eq!(command.page_url.as_deref(), Some("https://x.test/watch"));
        assert_eq!(command.origin.as_deref(), Some("https://x.test"));
        assert_eq!(command.user_agent.as_deref(), Some("Browser/2"));
        assert!(command.private);
        assert_eq!(command.cookie_jar.len(), 1);

        let (tx, _rx) = sync_channel(1);
        match classify(env, tx) {
            Some(Request::VideoLookup { lookup, context, .. }) => {
                assert_eq!(lookup.store_id.as_deref(), Some("work"));
                assert!(context.private);
                assert_eq!(context.user_agent.as_deref(), Some("Browser/2"));
            }
            _ => panic!("expected a video lookup"),
        }
    }

    #[test]
    fn a_link_part_is_placed_only_with_a_sane_batch() {
        let good: LinksPart = serde_json::from_str(
            r#"{"batch":"abc-123","index":1,"count":3}"#,
        )
        .unwrap();
        assert!(good.valid());
        let bad: LinksPart = serde_json::from_str(
            r#"{"batch":"","index":0,"count":1}"#,
        )
        .unwrap();
        assert!(!bad.valid());
    }

    #[test]
    fn a_download_reply_needs_only_ok() {
        let env: Envelope = serde_json::from_str(
            r#"{"token":"t","url":"https://example.com/a.zip","referer":"https://example.com/"}"#,
        )
        .unwrap();
        assert!(!env.wants_reply());
        assert_eq!(
            env.capture(),
            Some(Capture {
                url: "https://example.com/a.zip".into(),
                dir: None,
                name: None,
                referer: Some("https://example.com/".into()),
                checksum: None,
                cookies: None,
                final_url: None,
                post: None,
                private: false,
                proxy: None,
                proxy_pac: None,
            })
        );
    }

    #[test]
    fn questions_are_classified_into_requests() {
        let env: Envelope =
            serde_json::from_str(r#"{"token":"t","recent":{"limit":10}}"#).unwrap();
        assert!(env.wants_reply());
        assert!(env.capture().is_none());
        let (tx, _rx) = sync_channel(1);
        assert!(matches!(classify(env, tx), Some(Request::Recent { .. })));

        let env: Envelope = serde_json::from_str(
            r#"{"token":"t","video_lookup":{"address":"https://x.test/v"}}"#,
        )
        .unwrap();
        let (tx, _rx) = sync_channel(1);
        assert!(matches!(classify(env, tx), Some(Request::VideoLookup { .. })));

        // An automation query is recognised but has no request handler.
        let env: Envelope = serde_json::from_str(r#"{"token":"t","query":"list"}"#).unwrap();
        assert!(env.wants_reply());
        let (tx, _rx) = sync_channel(1);
        assert!(classify(env, tx).is_none());
    }

    #[test]
    fn delivering_a_capture_answers_ok() {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                handle(conn, "secret", &tx);
                break;
            }
        });
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client
            .write_all(b"{\"token\":\"secret\",\"url\":\"https://x.test/f\"}\n")
            .unwrap();
        let mut answer = String::new();
        BufReader::new(client).read_line(&mut answer).unwrap();
        assert_eq!(answer.trim(), "ok");
        assert!(matches!(rx.recv().unwrap(), Request::Capture(c) if c.url == "https://x.test/f"));
    }

    #[test]
    fn a_question_gets_the_uis_answer() {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                handle(conn, "secret", &tx);
                break;
            }
        });
        // Stand in for the UI: answer the first question with a JSON line.
        let ui = std::thread::spawn(move || match rx.recv().unwrap() {
            Request::Recent { reply, .. } => {
                reply.send(r#"{"downloads":[]}"#.into()).unwrap();
            }
            _ => panic!("expected a recent request"),
        });
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client
            .write_all(b"{\"token\":\"secret\",\"recent\":{\"limit\":10}}\n")
            .unwrap();
        let mut answer = String::new();
        BufReader::new(client).read_line(&mut answer).unwrap();
        assert_eq!(answer.trim(), r#"{"downloads":[]}"#);
        ui.join().unwrap();
    }
}
