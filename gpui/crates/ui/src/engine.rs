//! Download engines that live for the whole process, not for one window.
//!
//! Closing the last macOS window leaves the app running. Every engine used to
//! sit in `Shell`, so that window closing also dropped the Tokio runtimes and
//! stopped every download. The shells now borrow these Arc handles instead:
//! a new window attaches to the jobs and sessions that are already running.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// The process-wide download state. A window reads it; it never owns it.
pub struct Engine {
    pub runner: Arc<mdm_jobs::Runner>,
    /// Job handles need `&mut` to poll, so they stay behind one lock. Only the
    /// UI thread touches them, but a rebuilt shell has to find the same jobs.
    pub jobs: Arc<Mutex<Vec<mdm_jobs::Job>>>,
    pub video: Option<Arc<mdm_core::video::VideoHub>>,
    pub gallery: Option<Arc<mdm_core::gallery::GalleryHub>>,
    pub torrent: Option<Arc<mdm_core::torrent::TorrentHub>>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

/// Create the engines on first use and keep them until the process exits.
pub fn engine() -> &'static Engine {
    ENGINE.get_or_init(|| {
        let settings = mdm_core::settings::load().unwrap_or_default();
        Engine {
            runner: Arc::new(
                mdm_jobs::Runner::new().expect("could not start the download runtime"),
            ),
            jobs: Arc::new(Mutex::new(Vec::new())),
            video: mdm_core::video::VideoHub::new().map(Arc::new),
            gallery: mdm_core::gallery::GalleryHub::new().map(Arc::new),
            torrent: mdm_core::torrent::TorrentHub::new(&settings).map(Arc::new),
        }
    })
}

/// Job handles in a short critical section; callers must not hold the guard
/// while calling back into the shell.
pub(crate) fn jobs() -> MutexGuard<'static, Vec<mdm_jobs::Job>> {
    engine()
        .jobs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The runtime downloads and the remote-control server share.
pub fn runtime_handle() -> tokio::runtime::Handle {
    engine().runner.handle()
}
