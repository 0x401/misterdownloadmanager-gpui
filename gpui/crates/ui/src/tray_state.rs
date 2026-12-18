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

/// A copy for the menu, tooltip and downloads panel.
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
    if shell_is_running() {
        return;
    }
    apply_hidden_download_actions();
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

/// Pause, Resume and Cancel asked from the tray icon's panel or mini mode
/// while no main window is open. The shell is the one owner when it runs;
/// without it the snapshot and the process-wide engines carry the action.
fn apply_hidden_download_actions() {
    for action in crate::take_hidden_download_actions() {
        match action {
            crate::TrayAction::Pause(id) | crate::TrayAction::Cancel(id) => stop_task(id),
            crate::TrayAction::Resume(id) => {
                if !resume_task(id) {
                    // Still paused (a video/gallery needs the window's
                    // look-up, or nothing to start): keep it listed in mini
                    // mode with Resume until the main window picks it up.
                    crate::mini_mode::restore_paused(id);
                }
            }
            _ => {}
        }
    }
}

fn task_clone(id: u64) -> Option<Task> {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .snapshot
        .tasks
        .iter()
        .find(|task| task.id == id)
        .cloned()
}

fn update_row(id: u64, change: impl FnOnce(&mut Task)) {
    let settings = mdm_core::settings::load().unwrap_or_default();
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = state.snapshot.tasks.iter_mut().find(|task| task.id == id) {
        change(slot);
        save_locked(&mut state, &settings);
    }
}

/// The tray icon's panel's Pause/Cancel while no window exists: stop the
/// engine's job and mark the row paused, as the shell's Stop does.
fn stop_task(id: u64) {
    let engines = engine();
    {
        let mut jobs = crate::engine::jobs();
        if let Some(pos) = jobs.iter().position(|job| job.id() == id) {
            jobs[pos].cancel();
            jobs.remove(pos);
        }
    }
    if let Some(task) = task_clone(id) {
        if let Some(video_id) = task.video_id
            && let Some(hub) = &engines.video
        {
            hub.stop(video_id);
        }
        if let Some(gallery_id) = task.gallery_id
            && let Some(hub) = &engines.gallery
        {
            hub.stop(gallery_id);
        }
        if let Some(torrent_id) = task.torrent_id
            && let Some(hub) = &engines.torrent
        {
            hub.stop(torrent_id);
        }
    }
    update_row(id, |slot| {
        let was_retrying = slot.retry.take().is_some();
        if was_retrying {
            slot.status = Status::Paused;
        }
        if slot.status.is_active() || slot.status == Status::Queued {
            slot.status = Status::Paused;
        }
        slot.retried = 0;
        slot.rate = 0;
        slot.upload_rate = 0;
        slot.connections = 0;
    });
}

/// Resume asked from the tray icon's panel or mini mode while no window
/// exists. False when the row stays paused for lack of the window.
fn resume_task(id: u64) -> bool {
    let engines = engine();
    let Some(task) = task_clone(id) else {
        return false;
    };
    if crate::engine::jobs().iter().any(|job| job.id() == id) {
        return true;
    }
    if let Some(torrent_id) = task.torrent_id {
        if let Some(hub) = &engines.torrent {
            hub.resume(torrent_id);
            update_row(id, |slot| {
                slot.status = Status::Running;
                slot.error = None;
            });
            return true;
        }
        return false;
    }
    if let Some(hash) = task.torrent_hash.clone()
        && let Some(hub) = &engines.torrent
    {
        let job = hub.restore_kept(
            hash,
            task.name.clone(),
            task.status == Status::Done,
            task.dir.clone(),
            task.torrent_files.clone(),
            task.torrent_priorities.clone(),
        );
        hub.set_share_limits(job, task.torrent_share);
        hub.resume(job);
        update_row(id, |slot| {
            slot.torrent_id = Some(job);
            slot.status = Status::Running;
            slot.error = None;
        });
        return true;
    }
    // A video or a gallery needs the window's look-up to start again.
    if task.video_id.is_some() || task.gallery_id.is_some() || task.source.is_empty() {
        return false;
    }
    let settings = mdm_core::settings::load().unwrap_or_default();
    let path = task.path();
    let applied = mdm_core::request::applied(&settings, &task, &task.source);
    let proxy = mdm_core::request::proxy(&settings, &task);
    let auth = mdm_core::request::auth(&settings, &task.source);
    let connections = settings.connections();
    let speed_limit = if task.speed_limit > 0 {
        Some(task.speed_limit)
    } else {
        settings.speed_limit_bytes()
    };
    if mdm_jobs::can_resume(&path) {
        let replace = task.replace_file.as_deref() == Some(path.as_path());
        match engines.runner.resume(
            id,
            path,
            &proxy,
            &task.checksum,
            &applied,
            &task.own,
            connections,
            task.cookies.as_deref(),
            task.referer.as_deref(),
            auth,
            replace,
        ) {
            Ok(job) => {
                job.set_limit(speed_limit);
                crate::engine::jobs().push(job);
                update_row(id, |slot| {
                    slot.status = Status::Connecting;
                    slot.waits_for_address = false;
                });
                true
            }
            Err(why) => {
                eprintln!("could not resume {}: {why}", task.path().display());
                update_row(id, |slot| {
                    slot.status = Status::Failed;
                    slot.error = Some(why);
                });
                true
            }
        }
    } else {
        let url = task
            .final_url
            .as_deref()
            .filter(|url| !url.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| task.source.clone());
        let replace_at = (task.replace_file.as_deref() == Some(path.as_path()))
            .then(|| path.clone());
        let result = match replace_at {
            Some(replace_at) => engines.runner.start_replacing(
                id,
                &url,
                task.dir.clone(),
                replace_at,
                connections,
                &proxy,
                &task.checksum,
                &applied,
                &task.own,
                task.cookies.as_deref(),
                task.referer.as_deref(),
                task.post.as_deref(),
                auth,
                None,
                settings.ignore_mtime,
            ),
            None => engines.runner.start(
                id,
                &url,
                task.dir.clone(),
                connections,
                &proxy,
                &task.checksum,
                &applied,
                &task.own,
                task.cookies.as_deref(),
                task.referer.as_deref(),
                task.post.as_deref(),
                auth,
                None,
                settings.ignore_mtime,
            ),
        };
        match result {
            Ok(job) => {
                job.set_limit(speed_limit);
                crate::engine::jobs().push(job);
                update_row(id, |slot| {
                    slot.status = Status::Connecting;
                    slot.waits_for_address = false;
                });
                true
            }
            Err(why) => {
                update_row(id, |slot| {
                    slot.status = Status::Failed;
                    slot.error = Some(why);
                });
                true
            }
        }
    }
}
