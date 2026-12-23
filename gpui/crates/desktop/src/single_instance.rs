//! One copy of the program at a time, and a way to hand it a link.
//!
//! The first run listens on a socket in the data folder. A later run connects,
//! sends either `W` (show your window) or `U` + a URL (start this download),
//! and exits. Two processes never write the same download list, and a link
//! passed on the command line reaches the copy that is already running.
//!
//! macOS and Linux use a Unix socket (`instance.sock`); Windows has no Unix
//! socket, so the same exchange runs over a named pipe whose name is derived
//! from the data folder (`windows` below).

#[cfg(unix)]
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
#[cfg(unix)]
use std::sync::mpsc::channel;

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
    /// Windows: the listening pipe handle. Closing it (on drop) ends the
    /// listener thread's `ConnectNamedPipe`, which is what lets a later
    /// launch claim the pipe again.
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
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
        #[cfg(windows)]
        {
            windows::claim(message)
        }
    }

    /// The next message from another launch, if any.
    pub fn take_message(&self) -> Option<Message> {
        self.rx.try_recv().ok()
    }
}

/// Closing the listening end ends the listener thread (its blocking
/// `ConnectNamedPipe` fails), so the pipe is free for the next launch.
#[cfg(windows)]
#[allow(unsafe_code)]
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: `handle` is the valid pipe handle this value owns.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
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

/// Windows: the same single-instance exchange over a named pipe.
///
/// The pipe's name carries a hash of the data folder, so copies with
/// different data folders (`MDM_DATA_DIR`, a portable copy) each have their
/// own. The first copy creates the pipe with `FILE_FLAG_FIRST_PIPE_INSTANCE`
/// (a second creator fails); a later launch connects to it, sends its
/// message and leaves. The running copy's listener thread turns each
/// connection into a [`Message`] on the channel.
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use super::{Instance, Message};
    use std::sync::mpsc::channel;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_WRITE,
        GetLastError, HANDLE, INVALID_HANDLE_VALUE, WIN32_ERROR,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile,
        WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    /// The pipe's name for this data folder, NUL-terminated for the Win32 calls.
    fn pipe_name() -> Vec<u16> {
        let dir = super::path();
        let text = dir.to_string_lossy().to_lowercase();
        // FNV-1a: the same folder always names the same pipe, a different one
        // almost never collides.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        let name = format!(r"\\.\pipe\misterdownloadmanager-instance-{hash:016x}");
        name.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The message as the pipe carries it: `W`, or `U` + the URL's bytes.
    fn payload(message: &Message) -> Vec<u8> {
        match message {
            Message::Wake => b"W".to_vec(),
            Message::Download(url) => {
                let mut bytes = Vec::with_capacity(1 + url.len());
                bytes.push(b'U');
                bytes.extend_from_slice(url.as_bytes());
                bytes
            }
        }
    }

    /// Connect to the running copy's pipe and write `message`. True when a
    /// listener took it. `attempts` retries cover the moment a listener is
    /// between two connections (the pipe reports busy).
    fn send_to(name: &[u16], message: &Message, attempts: u32) -> bool {
        let mut handle: HANDLE = INVALID_HANDLE_VALUE;
        for attempt in 0..attempts {
            // SAFETY: `name` is a NUL-terminated pipe name; no security
            // attributes are asked for.
            handle = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                break;
            }
            // SAFETY: plain call, no pointers.
            let error: WIN32_ERROR = unsafe { GetLastError() };
            if error != ERROR_PIPE_BUSY && error != ERROR_FILE_NOT_FOUND {
                return false;
            }
            if attempt + 1 < attempts {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
        if handle == INVALID_HANDLE_VALUE {
            return false;
        }
        // Windows only lets the foreground's process raise another window:
        // this launch was started by the user, so it passes that right on to
        // the running copy, which then brings its window forward.
        if let Some(pid) = mdm_ipc::app_pid() {
            // SAFETY: plain call with a process id read from the channel file.
            unsafe {
                AllowSetForegroundWindow(pid);
            }
        }
        let bytes = payload(message);
        let mut written = 0u32;
        // SAFETY: `handle` is an open pipe; `bytes` is readable for its length
        // and `written` is a valid output.
        let ok = unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        // SAFETY: the handle is ours and not used again.
        unsafe {
            CloseHandle(handle);
        }
        ok != 0 && written as usize == bytes.len()
    }

    pub(super) fn claim(message: &Message) -> Option<Instance> {
        let name = pipe_name();
        // A copy already listening: hand it the message and leave.
        if send_to(&name, message, 1) {
            return None;
        }
        // SAFETY: `name` is a NUL-terminated pipe name; the mode constants are
        // the documented byte-mode, blocking inbound server pipe.
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            // Another launch created the pipe between our probe and here:
            // it is the running copy now, so hand it the message.
            let _ = send_to(&name, message, 20);
            return None;
        }
        let (tx, rx) = channel();
        // The handle is an untyped pointer and is not `Send`: carry it as an
        // integer into the listener thread, which owns it from there.
        let raw = handle as usize;
        std::thread::Builder::new()
            .name("mdm-instance".into())
            .spawn(move || {
                let handle = raw as HANDLE;
                let mut buffer = [0u8; 512];
                loop {
                    // SAFETY: `handle` stays open for the loop's life (closed
                    // by `Instance::drop`). A synchronous connect returns when
                    // a client connects or the handle is closed.
                    let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
                    if connected == 0 {
                        // SAFETY: plain call, no pointers.
                        let error = unsafe { GetLastError() };
                        // A client that connected between CreateNamedPipe and
                        // ConnectNamedPipe is already there: read it.
                        if error != ERROR_PIPE_CONNECTED {
                            break;
                        }
                    }
                    let mut bytes = Vec::new();
                    loop {
                        let mut read = 0u32;
                        // SAFETY: `handle` is connected; `buffer` and `read`
                        // are valid for the length given.
                        let ok = unsafe {
                            ReadFile(
                                handle,
                                buffer.as_mut_ptr(),
                                buffer.len() as u32,
                                &mut read,
                                std::ptr::null_mut(),
                            )
                        };
                        if ok == 0 || read == 0 {
                            break;
                        }
                        bytes.extend_from_slice(&buffer[..read as usize]);
                        if bytes.len() >= 64 * 1024 {
                            break;
                        }
                    }
                    let message = match bytes.first() {
                        Some(b'U') => Message::Download(
                            String::from_utf8_lossy(&bytes[1..]).into_owned(),
                        ),
                        _ => Message::Wake,
                    };
                    let _ = tx.send(message);
                    // SAFETY: the client has closed its end; disconnect so the
                    // handle can accept the next one.
                    unsafe {
                        DisconnectNamedPipe(handle);
                    }
                }
            })
            .ok()?;
        Some(Instance { rx, handle })
    }
}