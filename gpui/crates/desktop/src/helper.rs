//! The browser-native-messaging helper, sharing the desktop binary.
//!
//! Browsers start `misterdownloadmanager-gpui --nmhost` and speak the Native
//! Messaging protocol on stdin/stdout: each message is a little-endian u32
//! length followed by that many JSON bytes. A download message is turned into
//! one line on the app's IPC channel; the browser gets `{"ok": true}` back.
//! Everything else is declined politely, so the browser lets the page have it.

use std::io::{Read as _, Write as _};

use serde::Deserialize;

/// What the extension sends for a plain download. Unknown fields are ignored.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Message {
    url: String,
    referrer: Option<String>,
    filename: Option<String>,
    /// A right-click "Download with MDM" is never filtered by the extension.
    explicit: bool,
    /// Only asking for rules / saying hello: nothing for us to download.
    rules: bool,
    hello: bool,
}

impl Message {
    fn is_download(&self) -> bool {
        !self.url.is_empty() && !self.rules && !self.hello
    }
}

/// Read exactly `len` bytes from stdin.
fn read_exact(len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; len];
    let mut filled = 0;
    while filled < len {
        match std::io::stdin().read(&mut buf[filled..]) {
            Ok(0) => return None,
            Ok(n) => filled += n,
            Err(_) => return None,
        }
    }
    Some(buf)
}

/// Write one Native Messaging reply: u32 LE length + JSON bytes.
fn reply(value: serde_json::Value) {
    let bytes = serde_json::to_vec(&value).unwrap_or_else(|_| br#"{"ok":false}"#.to_vec());
    let len = (bytes.len() as u32).to_le_bytes();
    let mut out = std::io::stdout();
    if out.write_all(&len).is_ok() && out.write_all(&bytes).is_ok() {
        let _ = out.flush();
    }
}

/// Serve messages until the browser closes stdin. Returns the number of
/// downloads handed to the app; the CLI prints it for the registration check.
pub fn serve() -> usize {
    let mut delivered = 0;
    loop {
        let mut head = [0u8; 4];
        match std::io::stdin().read_exact(&mut head) {
            Ok(()) => {}
            // Clean end of stream: the browser closed the port.
            Err(_) => break,
        }
        let len = u32::from_le_bytes(head) as usize;
        // A runaway length would allocate unbounded memory; 1 MB matches the
        // original host's own limit.
        if len == 0 || len > 1024 * 1024 {
            break;
        }
        let Some(bytes) = read_exact(len) else {
            break;
        };
        let message = match serde_json::from_slice::<Message>(&bytes) {
            Ok(message) => message,
            Err(_) => {
                reply(serde_json::json!({ "ok": false, "why": "bad-message" }));
                continue;
            }
        };
        if !message.is_download() {
            reply(serde_json::json!({ "ok": true }));
            continue;
        }
        let ok = mdm_core::browser_ipc::deliver(
            &message.url,
            message.referrer.as_deref(),
            message.filename.as_deref(),
        );
        if ok {
            delivered += 1;
        }
        reply(serde_json::json!({
            "ok": ok,
            // The extension asks for the app version on `hello`; giving one
            // keeps it from nagging about an update.
            "version": env!("CARGO_PKG_VERSION"),
        }));
    }
    delivered
}
