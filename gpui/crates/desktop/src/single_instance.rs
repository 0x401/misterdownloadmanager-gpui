//! One copy of the program at a time, and a way to hand it a link.
//!
//! The first run listens on a socket in the data folder. A later run connects,
//! sends either `W` (show your window) or `U` + a URL (start this download),
//! and exits. Two processes never write the same download list, and a link
//! passed on the command line reaches the copy that is already running.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

/// The socket's name, beside the download list and the settings.
const SOCKET: &str = "instance.sock";

/// What a second launch wants from the running one.
#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Wake,
    Download(String),
}

fn path() -> PathBuf {
    mdm_core::store::data_dir().join(SOCKET)
}

/// The end the running copy keeps: a channel the listener thread feeds.
pub struct Instance {
    rx: Receiver<Message>,
}

impl Instance {
    /// Claim the socket for this run. `None` means another copy owns it: the
    /// message has already been delivered, so this one should exit.
    pub fn claim(message: &Message) -> Option<Self> {
        #[cfg(unix)]
        {
            let path = path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // A leftover socket from a crash has no listener on the other
            // end: a connect fails, so it is safe to replace.
            if UnixStream::connect(&path).is_ok() {
                let _ = send(message);
                return None;
            }
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path).ok()?;
            let (tx, rx) = channel();
            let incoming = listener.try_clone().ok()?;
            std::thread::spawn(move || {
                for stream in incoming.incoming() {
                    if let Ok(mut stream) = stream {
                        let mut buf = Vec::new();
                        let _ = stream.read_to_end(&mut buf);
                        let message = match buf.first() {
                            Some(b'U') => Message::Download(
                                String::from_utf8_lossy(&buf[1..]).into_owned(),
                            ),
                            _ => Message::Wake,
                        };
                        let _ = tx.send(message);
                    }
                }
            });
            Some(Self { rx })
        }
        #[cfg(not(unix))]
        {
            let _ = message;
            None
        }
    }

    /// The next message from another launch, if any.
    pub fn take_message(&self) -> Option<Message> {
        self.rx.try_recv().ok()
    }
}

/// Send a message to the running copy. True when it was listening.
#[cfg(unix)]
fn send(message: &Message) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(path())?;
    match message {
        Message::Wake => stream.write_all(b"W"),
        Message::Download(url) => {
            stream.write_all(b"U")?;
            stream.write_all(url.as_bytes())
        }
    }
}

/// Hand this launch's intent to whichever program is running — the original
/// or this one: both listen on the same channel, in the same folder. An empty
/// command brings the running app to the front (a second launch's).
pub fn hand_over(message: &Message) {
    let cmd = match message {
        Message::Wake => mdm_ipc::Command::default(),
        Message::Download(url) => mdm_ipc::Command {
            url: Some(url.clone()),
            ..Default::default()
        },
    };
    let _ = mdm_ipc::Handover::new(cmd).send_waiting(std::time::Duration::from_secs(5));
}

/// Drop this launch's socket when it turns out another program owns the list.
pub fn release() {
    #[cfg(unix)]
    let _ = std::fs::remove_file(path());
}
