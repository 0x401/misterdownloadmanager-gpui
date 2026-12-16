//! Image galleries (gallery-dl) as one job in the same list as other downloads.
//!
//! The upstream `mdm_tools::gallery::GalleryJob` does the work: it lists the
//! files with gallery-dl, lets MDM's engine fetch them under the saved proxy
//! and speed choices, and falls back to gallery-dl itself for a site that
//! needs its own headers or sign-in. This hub only owns the job ids and gives
//! the UI their progress, like [`crate::video::VideoHub`] does for videos.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mdm_tools::gallery::{Ask, GalleryJob};

/// The browser request that led to the gallery, reused for cookies and UA.
pub type GalleryContext = mdm_ipc::Command;
pub use mdm_tools::video::{Progress, State};

struct Job {
    handle: GalleryJob,
}

/// The gallery side. Create once and keep it for the app's lifetime.
pub struct GalleryHub {
    runtime: tokio::runtime::Runtime,
    jobs: Arc<Mutex<Vec<Option<Job>>>>,
    next_id: Arc<std::sync::atomic::AtomicU64>,
}

impl GalleryHub {
    pub fn new() -> Option<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mdm-gallery")
            .enable_all()
            .build()
            .ok()?;
        Some(Self {
            runtime,
            jobs: Arc::new(Mutex::new(Vec::new())),
            next_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        })
    }

    /// Start a gallery into `folder`, which becomes the gallery's own folder.
    /// Returns the hub's job id, or `None` when gallery-dl isn't installed or
    /// couldn't start.
    pub fn start(
        &self,
        url: String,
        folder: PathBuf,
        context: GalleryContext,
        settings: &crate::settings::Settings,
    ) -> Option<u64> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tools = crate::store::data_dir().join("tools");
        let installed = mdm_tools::gallery::installed(&tools)?;

        let mut opts = mdm_engine::Options::default();
        opts.proxy = crate::settings::engine_proxy(&settings.proxy);
        opts.speed_limit = settings.speed_limit_bytes();
        opts.max_connections = settings.connections();
        let applied = crate::address::parse_address(&url)
            .map(|url| settings.site_settings(&url))
            .unwrap_or_default();
        if let Some(connections) = applied.connections {
            opts.max_connections = connections;
        }
        opts.browser_first = applied.browser_like;
        if let Some(agent) = applied.user_agent.as_deref().or(context.user_agent.as_deref()) {
            opts.user_agent = agent.to_owned();
            opts.automatic_agent = false;
        }
        let engine = mdm_tools::streams::Engine {
            handle: self.runtime.handle().clone(),
            opts,
        };

        let from = crate::video::from_browser(&context);
        let handle = GalleryJob::start(
            &installed,
            &url,
            &folder,
            &Ask::default(),
            &from,
            Some(engine),
            None,
        )
        .ok()?;

        let mut jobs = self.jobs.lock().ok()?;
        while jobs.len() <= id as usize {
            jobs.push(None);
        }
        jobs[id as usize] = Some(Job { handle });
        Some(id)
    }

    /// Current progress of a job, if it still exists.
    pub fn progress(&self, id: u64) -> Option<Progress> {
        let jobs = self.jobs.lock().ok()?;
        Some(jobs.get(id as usize)?.as_ref()?.handle.progress())
    }

    pub fn stop(&self, id: u64) {
        if let Ok(jobs) = self.jobs.lock()
            && let Some(Some(job)) = jobs.get(id as usize)
        {
            job.handle.stop();
        }
    }
}
