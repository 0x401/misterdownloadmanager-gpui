//! The download figures the menu-bar icon shows.
//!
//! The shell owns the list while a window is open and publishes a snapshot
//! here. When macOS hides the window the shell goes away, but the process-wide
//! engines keep downloading: this module then polls those same engines so the
//! icon's tooltip and downloads menu stay honest until the window returns.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use mdm_core::{Settings, Status, Task};

use crate::engine::engine;

/// What the tray draws, copied out of the shell so no window is needed.
#[derive(Clone, Default)]
pub struct TraySnapshot {
    pub tasks: Vec<Task>,
    pub speed: u64,
    pub limiter: bool,
    pub queue_running: bool,
}

struct State {
    snapshot: TraySnapshot,
    last_shell_tick: Instant,
    last_saved: Instant,
}

impl Default for State {
    fn default() -> Self {
        let settings = mdm_core::settings::load().unwrap_or_default();
        let tasks = mdm_core::store::load().unwrap_or_default();
        let snapshot = Snapshot::from(&tasks, &settings);
        Self {
            snapshot,
            last_shell_tick: Instant::now(),
            last_saved: Instant::now(),
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

/// Derived figures, in one place so the shell and the hidden poller agree.
struct Snapshot;

impl Snapshot {
    fn from(tasks: &[Task], settings: &Settings) -> TraySnapshot {
        TraySnapshot {
            speed: tasks
                .iter()
                .filter(|task| task.status.is_active())
                .map(|task| task.rate)
                .sum(),
            limiter: settings.speed_limit_bytes().is_some(),
            queue_running: tasks.iter().any(|task| {
                task.status.is_active() || task.status == Status::Queued
            }),
            tasks: tasks.to_vec(),
        }
    }
}

/// Called by the shell on its tick: the window is the source of truth while it
/// is alive.
pub fn publish(tasks: &[Task], settings: &Settings) {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    state.snapshot = Snapshot::from(tasks, settings);
    state.last_shell_tick = Instant::now();
}

/// A copy for the menu and its tooltip.
pub fn snapshot() -> TraySnapshot {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .snapshot
        .clone()
}

/// Whether a shell tick has been seen recently. The tray must not poll jobs
/// that the window is already polling: `Job::poll` samples a rate between
/// calls, so two pollers would corrupt each other's speed.
pub fn shell_is_running() -> bool {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .last_shell_tick
        .elapsed()
        < Duration::from_millis(600)
}

/// Refresh the figures from the process-wide engines while no window exists.
/// Downloads and the menu both keep working after the last window closes.
pub fn poll_hidden_engines() {
    // While a list window is open its shell owns the rows and the list file.
    // This snapshot is a copy for the menu bar, so writing it back would put a
    // stale list over the window's — and polling the jobs from both sides
    // would corrupt the rates the window shows.
    if crate::has_main_window() || shell_is_running() {
        return;
    }
    let engines = engine();
    let mut job_updates = Vec::new();
    {
        let mut jobs = crate::engine::jobs();
        for job in jobs.iter_mut() {
            job_updates.push(job.poll());
        }
    }
    let video_updates: Vec<(u64, mdm_core::video::Progress)> = {
        let tasks = snapshot().tasks;
        if let Some(hub) = &engines.video {
            tasks
                .iter()
                .filter_map(|task| {
                    task.video_id
                        .and_then(|id| hub.progress(id).map(|p| (task.id, p)))
                })
                .collect()
        } else {
            Vec::new()
        }
    };
    let gallery_updates: Vec<(u64, mdm_core::gallery::Progress)> = {
        let tasks = snapshot().tasks;
        if let Some(hub) = &engines.gallery {
            tasks
                .iter()
                .filter_map(|task| {
                    task.gallery_id
                        .and_then(|id| hub.progress(id).map(|p| (task.id, p)))
                })
                .collect()
        } else {
            Vec::new()
        }
    };
    let torrent_updates: Vec<(u64, mdm_core::torrent::Progress)> = {
        let tasks = snapshot().tasks;
        if let Some(hub) = &engines.torrent {
            tasks
                .iter()
                .filter_map(|task| {
                    task.torrent_id
                        .and_then(|id| hub.progress(id).map(|p| (task.id, p)))
                })
                .collect()
        } else {
            Vec::new()
        }
    };

    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    for update in job_updates {
        if let Some(slot) = state.snapshot.tasks.iter_mut().find(|t| t.id == update.id) {
            copy_job(slot, update);
        }
    }
    for (id, progress) in video_updates {
        if let Some(slot) = state.snapshot.tasks.iter_mut().find(|t| t.id == id) {
            let status = match progress.state {
                mdm_core::video::State::Running => Status::Running,
                mdm_core::video::State::Done(_) => Status::Done,
                mdm_core::video::State::Failed(ref why) => {
                    slot.error = Some(why.clone());
                    Status::Failed
                }
                mdm_core::video::State::Stopped => Status::Paused,
            };
            slot.status = status;
            slot.done = progress.downloaded;
            slot.size = progress.total;
            slot.rate = progress.speed as u64;
        }
    }
    for (id, progress) in gallery_updates {
        if let Some(slot) = state.snapshot.tasks.iter_mut().find(|t| t.id == id) {
            let status = match progress.state {
                mdm_core::gallery::State::Running => Status::Running,
                mdm_core::gallery::State::Done(_) => Status::Done,
                mdm_core::gallery::State::Failed(ref why) => {
                    slot.error = Some(why.clone());
                    Status::Failed
                }
                mdm_core::gallery::State::Stopped => Status::Paused,
            };
            slot.status = status;
            slot.done = progress.downloaded;
            slot.size = progress.total;
            slot.rate = progress.speed as u64;
        }
    }
    for (id, progress) in torrent_updates {
        if let Some(slot) = state.snapshot.tasks.iter_mut().find(|t| t.id == id) {
            slot.status = match progress.state {
                mdm_core::torrent::State::Metadata => Status::Connecting,
                mdm_core::torrent::State::Running | mdm_core::torrent::State::Seeding => {
                    Status::Running
                }
                mdm_core::torrent::State::Done => Status::Done,
                mdm_core::torrent::State::Failed(ref why) => {
                    slot.error = Some(why.clone());
                    Status::Failed
                }
                mdm_core::torrent::State::Paused => Status::Paused,
            };
            let speed = if matches!(slot.status, mdm_core::Status::Running) {
                progress.up_speed.max(progress.down_speed) as u64
            } else {
                0
            };
            slot.done = progress.done;
            slot.size = Some(progress.total);
            slot.rate = speed;
            if let Some(hash) = progress.hash {
                slot.torrent_hash = Some(hash);
            }
            if !progress.name.is_empty() {
                slot.name = progress.name;
            }
        }
    }
    let settings = mdm_core::settings::load().unwrap_or_default();
    state.snapshot.speed = state
        .snapshot
        .tasks
        .iter()
        .filter(|task| task.status.is_active())
        .map(|task| task.rate)
        .sum();
    state.snapshot.limiter = settings.speed_limit_bytes().is_some();
    state.snapshot.queue_running = state
        .snapshot
        .tasks
        .iter()
        .any(|task| task.status.is_active() || task.status == Status::Queued);
    // A reopened window reads the list from disk; keep it in step while hidden.
    if state.last_saved.elapsed() >= Duration::from_secs(2) {
        save_locked(&mut state, &settings);
    }
}

fn copy_job(slot: &mut Task, update: Task) {
    slot.name = update.name;
    slot.host = update.host;
    slot.size = update.size;
    slot.done = update.done;
    slot.status = update.status;
    slot.rate = update.rate;
    slot.error = update.error;
    slot.connections = update.connections;
    slot.connections_max = update.connections_max;
    slot.segments = update.segments;
}

fn save_locked(state: &mut State, settings: &Settings) {
    let rows: Vec<Task> = if settings.keep_private_downloads {
        state.snapshot.tasks.clone()
    } else {
        state
            .snapshot
            .tasks
            .iter()
            .filter(|task| !task.private)
            .cloned()
            .collect()
    };
    if let Err(why) = mdm_core::store::save(&rows) {
        eprintln!("the download list could not be written by the menu bar: {why}");
    }
    state.last_saved = Instant::now();
}

/// Persist the snapshot: used before quitting from the menu.
pub fn save() {
    let settings = mdm_core::settings::load().unwrap_or_default();
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    save_locked(&mut state, &settings);
}
