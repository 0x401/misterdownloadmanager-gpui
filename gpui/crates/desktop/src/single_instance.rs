//! One copy of the program at a time.
//!
//! The first run listens on a socket in the data folder. A later run connects,
//! sends one byte ("please show your window") and exits, so two processes
//! never write the same download list. The listener wakes the GPUI loop
//! through a channel, which activates the app on the next tick.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

/// The socket's name, beside the download list and the settings.
const SOCKET: &str = "instance.sock";

fn path() -> PathBuf {
    mdm_core::store::data_dir().join(SOCKET)
}

/// The end the running copy keeps: a channel the listener thread feeds.
pub struct Instance {
    rx: Receiver<()>,
}

impl Instance {
    /// Claim the socket. `None` means another copy owns it; that copy has
    /// already been asked to show its window, so this one should exit.
    pub fn claim() -> Option<Self> {
        #[cfg(unix)]
        {
            let path = path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // A leftover socket from a crash has no listener on the other
            // end: a connect fails, so it is safe to replace.
            if UnixStream::connect(&path).is_ok() {
                let _ = wake();
                return None;
            }
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path).ok()?;
            let (tx, rx) = channel();
            let incoming = listener.try_clone().ok()?;
            std::thread::spawn(move || {
                for stream in incoming.incoming() {
                    if let Ok(mut stream) = stream {
                        let mut byte = [0u8; 1];
                        let _ = stream.read_exact(&mut byte);
                        let _ = tx.send(());
                    }
                }
            });
            Some(Self { rx })
        }
        #[cfg(not(unix))]
        None
    }

    /// True once per wake-up request from another launch.
    pub fn take_wake(&self) -> bool {
        self.rx.try_recv().is_ok()
    }
}

/// Ask the running copy to show its window. True when it was listening.
#[cfg(unix)]
fn wake() -> std::io::Result<()> {
    let mut stream = UnixStream::connect(path())?;
    stream.write_all(&[1])
}
