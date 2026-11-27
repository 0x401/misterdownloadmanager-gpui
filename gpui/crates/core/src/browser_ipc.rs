//! The command channel the browser's native-messaging host talks to.
//!
//! The extension installed from the store sends a download to its helper
//! (`com.misterdownloadmanager.host`), and the helper reads `ipc.json` in the
//! original program's data folder to find a running app. By writing that same
//! file and speaking the same one-line JSON protocol, our app receives those
//! downloads without a modified extension.
//!
//! Only the plain "add a download" command is handled here; the rest (video
//! look-ups, remote control, the popup's recent list) is answered as not
//! supported, which the helper treats as a declined command.

use std::io::{BufRead, BufReader, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use serde::{Deserialize, Serialize};

/// The folder the stock helper looks for `ipc.json` in. Non-portable installs
/// use `<data dir>/misterdownloadmanager`; the file must go there even though
/// our own list lives in a folder of its own.
pub fn endpoint_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MDM_IPC_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(PathBuf::from).map(|h| h.join("Library/Application Support"));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    base.map(|dir| dir.join("misterdownloadmanager"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A link captured by the browser, with the bits worth keeping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub url: String,
    pub dir: Option<String>,
    pub name: Option<String>,
    pub referer: Option<String>,
    pub checksum: Option<String>,
}

/// What we write for the helper to find us.
#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
    pid: u32,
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
    // Flags that ask for a JSON answer rather than a plain `ok`. We don't
    // support them, but must recognise them to answer honestly.
    #[serde(default)]
    query: Option<serde_json::Value>,
    #[serde(default)]
    api: Option<serde_json::Value>,
    #[serde(default)]
    action: Option<serde_json::Value>,
    #[serde(default)]
    pair: bool,
    #[serde(default)]
    video_lookup: Option<serde_json::Value>,
    #[serde(default)]
    video_poll: Option<serde_json::Value>,
    #[serde(default)]
    video_pick: Option<serde_json::Value>,
    #[serde(default)]
    recent: Option<serde_json::Value>,
    #[serde(default)]
    recent_act: Option<serde_json::Value>,
}

impl Envelope {
    fn wants_reply(&self) -> bool {
        self.query.is_some()
            || self.api.is_some()
            || self.action.is_some()
            || self.pair
            || self.video_lookup.is_some()
            || self.video_poll.is_some()
            || self.video_pick.is_some()
            || self.recent.is_some()
            || self.recent_act.is_some()
            || (self.url.is_some() && self.checksum.is_some())
    }

    fn capture(&self) -> Option<Capture> {
        let url = self.url.clone()?;
        Some(Capture {
            url,
            dir: self.dir.clone(),
            name: self.name.clone(),
            referer: self.referer.clone(),
            checksum: self.checksum.clone(),
        })
    }
}

/// The listening end, kept alive for the app's lifetime.
pub struct BrowserIpc {
    rx: Receiver<Capture>,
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
        let endpoint = endpoint_dir().join("ipc.json");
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

    /// The next captured link, if any.
    pub fn take_capture(&self) -> Option<Capture> {
        self.rx.try_recv().ok()
    }

    /// Re-publish our endpoint if something overwrote it with a stale one.
    /// Another copy's crash can leave an `ipc.json` naming a dead port; until
    /// it is fixed the browser hands downloads to a socket nobody owns (and
    /// they end up in the browser's own list).
    pub fn repair(&self) {
        let path = endpoint_dir().join("ipc.json");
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
    let path = endpoint_dir().join("ipc.json");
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
pub fn deliver_or_start(url: &str, referer: Option<&str>, name: Option<&str>) -> bool {
    if deliver(url, referer, name) {
        return true;
    }
    // `deliver` already failed, so nothing is listening at that port. A
    // second app would be stopped by the single-instance lock, so it is safe
    // to start one even if a stale `ipc.json` was left by a crash.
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
        // A new session: the browser must not take the app down with us.
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    if command.spawn().is_err() {
        return false;
    }
    // The new app writes ipc.json as it comes up; retry while it does.
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(150));
        if deliver(url, referer, name) {
            return true;
        }
    }
    false
}

/// Send one download to the running app through `ipc.json`. Used by our own
/// native-messaging helper, in the same way the stock helper does.
/// `None` means no app is listening (or it refused the link).
pub fn deliver(url: &str, referer: Option<&str>, name: Option<&str>) -> bool {
    let json = match std::fs::read(endpoint_dir().join("ipc.json")) {
        Ok(bytes) => bytes,
        Err(_) => return false,
    };
    let Ok(endpoint) = serde_json::from_slice::<Endpoint>(&json) else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port)),
        std::time::Duration::from_millis(500),
    ) else {
        return false;
    };
    let mut body = serde_json::Map::new();
    body.insert("token".into(), serde_json::json!(endpoint.token));
    body.insert("url".into(), serde_json::json!(url));
    if let Some(referer) = referer {
        body.insert("referer".into(), serde_json::json!(referer));
    }
    if let Some(name) = name {
        body.insert("name".into(), serde_json::json!(name));
    }
    if stream
        .write_all(format!("{}\n", serde_json::Value::Object(body)).as_bytes())
        .is_err()
    {
        return false;
    }
    let mut answer = String::new();
    if BufReader::new(&stream).read_line(&mut answer).is_err() {
        return false;
    }
    answer.trim() == "ok"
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

fn accept_loop(listener: TcpListener, token: String, tx: Sender<Capture>) {
    for conn in listener.incoming().flatten() {
        if !conn.peer_addr().is_ok_and(|addr| addr.ip().is_loopback()) {
            continue;
        }
        let token = token.clone();
        let tx = tx.clone();
        std::thread::spawn(move || handle(conn, &token, &tx));
    }
}

fn handle(conn: TcpStream, token: &str, tx: &Sender<Capture>) {
    let mut reader = BufReader::new(&conn);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    // A web page probing the port doesn't get an answer, as in the original.
    if line.starts_with("GET ") || line.starts_with("POST ") {
        return;
    }
    let answer = match serde_json::from_str::<Envelope>(&line) {
        Ok(env) if env.token == token => {
            if env.wants_reply() {
                "not-supported"
            } else if let Some(capture) = env.capture() {
                match tx.send(capture) {
                    Ok(()) => "ok",
                    Err(_) => "gone",
                }
            } else {
                "refused"
            }
        }
        Ok(_) => "refused",
        Err(_) => "refused",
    };
    let mut conn = conn;
    let _ = writeln!(conn, "{answer}");
    let _ = conn.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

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
            })
        );
    }

    #[test]
    fn questions_are_recognised_as_needing_an_answer() {
        let env: Envelope =
            serde_json::from_str(r#"{"token":"t","recent":{"limit":10}}"#).unwrap();
        assert!(env.wants_reply());
        assert!(env.capture().is_none());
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
        assert_eq!(rx.recv().unwrap().url, "https://x.test/f");
    }
}
