//! The download list and what keeps it true: the queue pump, the engine
//! polling, selection, the keyboard, and the properties strip.

use gpui_kit::base::input::InputState;
use gpui_kit_modern::components::button::Button;
use super::notify::Notification;
use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::Icon;
use gpui_kit_modern::components::button::{pill_button, pill_danger_button};
use mdm_core::i18n::{self, fmt, t as tr, tn};
use mdm_core::{Pick, Status, Task, bytes, duration, eta, rate};

use crate::assets::icon as paths;
use crate::theme::{Tokens, layout};

use super::controls::*;
use super::overlays::{ChecksumDialog, ConfirmKind};
use super::*;

pub(crate) mod list;

/// The 正在下载 tab's heading: Thunder shows the total transfer rate while
/// bytes are moving ("6.1MB/s") and 已暂停 when nothing is — unless the list is
/// empty, where the heading is left out.
pub(crate) fn unfinished_heading(total_rate: u64, has_unfinished: bool) -> Option<String> {
    if !has_unfinished {
        return None;
    }
    if total_rate > 0 {
        Some(rate(total_rate).replace(' ', ""))
    } else {
        Some(tr("Paused").to_owned())
    }
}

/// A file the system Trash refused: the row's name and the tool's reason.
pub(crate) type DeleteFailure = (String, String);

/// What a start's look at the disk beside the window found (#3122): a resume
/// state to continue from, nothing to fetch from, or a fresh start.
enum StartCheck {
    Nothing,
    Resume(Result<mdm_jobs::Job, String>),
    Queue,
}

/// The right-hand properties panel's top-level tabs: Thunder's 属性详情 and
/// 文件列表 (the file list only applies to torrents; its 评论 tab has no data
/// here and is left out).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PanelTab {
    #[default]
    Details,
    Files,
}

/// The secondary tabs inside 属性详情 for a torrent's live diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum InfoTab {
    #[default]
    Peers,
    Trackers,
    Pieces,
}

/// The inspector's retained state. The snapshot comes from the session's own
/// watch thread; this struct only holds what the current frame draws.
#[derive(Default)]
pub(crate) struct TorrentDetails {
    pub(crate) panel_tab: PanelTab,
    pub(crate) info_tab: InfoTab,
    pub(crate) task_id: Option<u64>,
    pub(crate) piece_length: u32,
    pub(crate) swarm: mdm_core::torrent::Swarm,
    /// The files picked in the Files tab (#3133), by their index in the
    /// torrent's file list: Space ticks or unticks all of them, right-click
    /// sets their priority, and Rename needs exactly one.
    pub(crate) picked: Vec<usize>,
    /// Where a Shift-click's run starts (#3133).
    pub(crate) anchor: Option<usize>,
}

/// A file's priority in the interface's words (#2738), as the original's file
/// tree names the four.
pub(crate) fn priority_label(priority: mdm_core::torrent::FilePriority) -> String {
    use mdm_core::torrent::FilePriority;
    tr(match priority {
        FilePriority::Maximum => "Maximum",
        FilePriority::High => "High",
        FilePriority::Normal => "Normal",
        FilePriority::Skip => "Skip",
    })
    .to_owned()
}

/// The peer's own name when it sent one, else the transport librqbit saw,
/// said encrypted when its connection is (#2654), as the original's Peers tab
/// does: a peer whose program is unknown reads "Encrypted" alone.
fn peer_client(peer: &mdm_core::torrent::Peer) -> String {
    let name = peer.client.clone().or_else(|| peer.kind.clone());
    match (peer.encrypted, name) {
        (false, Some(name)) => name,
        (false, None) => "—".to_owned(),
        (true, Some(name)) => fmt(tr("{client}, encrypted"), &[("client", &name)]),
        (true, None) => tr("Encrypted").to_owned(),
    }
}

/// Fold the piece map into a fixed number of columns: two means every piece in
/// the run is here, one means some of them are, zero means none. A square is a
/// run of pieces, so a torrent with thousands of pieces still fits one row.
fn piece_columns(pieces: &[bool], columns: usize) -> Vec<u8> {
    let columns = columns.max(1);
    if pieces.is_empty() {
        return vec![0; columns];
    }
    (0..columns)
        .map(|column| {
            let from = column * pieces.len() / columns;
            let to = ((column + 1) * pieces.len() / columns)
                .max(from + 1)
                .min(pieces.len());
            let run = &pieces[from..to];
            if run.iter().all(|have| *have) {
                2
            } else if run.iter().any(|have| *have) {
                1
            } else {
                0
            }
        })
        .collect()
}

/// The address to fetch: the browser's redirect target when it has one, else
/// the original link. An empty final URL is the browser saying "no redirect";
/// older captures sent `""`, which was parsed as a link and failed with
/// "relative URL without a base".
fn fetch_url(task: &Task) -> String {
    task.final_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| task.source.clone())
}

impl Shell {
    /// The Authorization header for a download, from a saved Sites Logins
    /// entry. Hugging Face-style hosts take the password as a Bearer token.
    pub(crate) fn download_auth(&self, url: &str) -> Option<(String, String)> {
        let parsed = mdm_core::address::parse_address(url).ok()?;
        let login = self.settings.site_login(&parsed)?;
        let bearer = mdm_engine::hub::takes_token(&parsed);
        mdm_core::credentials::authorization(Some(login), bearer)
    }

    /// The Debrid unlocker for a download, when an account takes its host.
    pub(crate) fn download_unlocker(
        &self,
        url: &str,
    ) -> Option<std::sync::Arc<dyn mdm_engine::Unlocker>> {
        if !self.settings.debrid_on {
            return None;
        }
        let parsed = mdm_core::address::parse_address(url).ok()?;
        self.debrid.unlocker_for(&parsed, true)
    }

    /// Where the keyboard is: the focused row's index, or the top.
    pub(crate) fn focus_index(&self) -> usize {
        let rows = self.row_ids();
        self.selection
            .focus()
            .and_then(|id| rows.iter().position(|r| *r == id))
            .unwrap_or(0)
    }
    /// The keyboard moved `by` rows. Shift takes the range, as every list does.
    pub(crate) fn step(&mut self, by: isize, range: bool, cx: &mut Context<Self>) {
        let last = self.tasks.len().saturating_sub(1);
        let from = self.focus_index() as isize;
        let to = (from + by).clamp(0, last as isize) as usize;
        self.move_to(to, range, cx);
    }
    pub(crate) fn move_to(&mut self, to: usize, range: bool, cx: &mut Context<Self>) {
        if self.tasks.is_empty() {
            return;
        }
        let pick = if range {
            Pick::Range { to, add: false }
        } else {
            Pick::Only(to)
        };
        self.select(pick, cx);
    }
    /// Space: starts or stops what is selected — one row, or all of them.
    pub(crate) fn toggle_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.ids().to_vec();
        if ids.is_empty() {
            return;
        }
        // When anything selected is stopped, the key starts them all; otherwise
        // it stops them all. That is what the same key does in a player.
        let any_stopped = ids.iter().any(|id| {
            self.tasks
                .iter()
                .find(|task| task.id == *id)
                .is_some_and(|task| !task.status.is_active())
        });
        for id in ids {
            let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
                continue;
            };
            if any_stopped {
                self.start_at(at, cx);
            } else {
                self.stop_at(at, cx);
            }
        }
        self.persist();
        self.pump(cx);
    }
    /// Upstream's Redownload question: a finished file is replaced when the
    /// new copy completes; a failure or Stop leaves the old one as it was.
    pub(crate) fn ask_redownload(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.iter().find(|task| task.id == id) else {
            return;
        };
        if !task.can_redownload() {
            return;
        }
        let text = fmt(
            tr(
                "Download \"{name}\" again from the start? A finished file is replaced when the new download completes.",
            ),
            &[("name", &i18n::isolate(&task.name))],
        );
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.confirm_dialog = Some(super::overlays::ConfirmDialog {
            text,
            ids: vec![id],
            files: false,
            for_good: false,
            kind: ConfirmKind::Redownload(id),
            focus,
        });
        cx.notify();
    }

    /// Download again from the start in the same row (#1698): clear the old
    /// partial files and state, reset the row, and queue it again. A finished
    /// file is replaced only when the new copy completes (or beside it, if it
    /// cannot be replaced).
    pub(crate) fn redownload_task(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
            return;
        };
        if !self.tasks[at].can_redownload() {
            return;
        }
        if let Some(pos) = self.jobs().iter().position(|job| job.id() == id) {
            let mut jobs = self.jobs();
            jobs[pos].cancel();
            jobs.remove(pos);
        }
        let path = self.tasks[at].path();
        // Upstream's deleter clears the part file and resume state before the
        // fresh start, so it never resumes from them (#1170).
        let _ = std::fs::remove_file(mdm_jobs::state_path(&path));
        let _ = std::fs::remove_file(mdm_engine::naming::part_path(&path));
        if let Some(slot) = self.tasks.get_mut(at) {
            if slot.status == Status::Done || slot.replace_file.is_some() {
                slot.replace_file = Some(path);
            }
            slot.status = Status::Queued;
            slot.manual_queue = false;
            slot.done = 0;
            slot.rate = 0;
            slot.upload_rate = 0;
            slot.connections = 0;
            slot.segments.clear();
            slot.active_ms = 0;
            slot.error = None;
            slot.retry = None;
            slot.retried = 0;
            slot.transient = false;
            slot.retry_after = None;
            slot.waits_for_address = false;
            slot.extract = None;
        }
        self.persist();
        self.pump(cx);
        cx.notify();
    }
    /// Stops the row at `at`: a running download is cancelled (what arrived stays
    /// on disk), a waiting one simply stops waiting.
    pub(crate) fn stop_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(at).cloned() else {
            return;
        };
        let pos = self.jobs().iter().position(|job| job.id() == task.id);
        if let Some(pos) = pos {
            let mut jobs = self.jobs();
            jobs[pos].cancel();
            jobs.remove(pos);
        }
        if let Some(video_id) = task.video_id {
            if let Some(hub) = &self.video {
                hub.stop(video_id);
            }
        }
        if !task.video_files.is_empty()
            && let Some(hub) = &self.video
        {
            for part in &task.video_files {
                if let Some(hub_id) = part.hub_id {
                    hub.stop(hub_id);
                }
            }
        }
        if let Some(gallery_id) = task.gallery_id {
            if let Some(hub) = &self.gallery {
                hub.stop(gallery_id);
            }
        }
        if let Some(torrent_id) = task.torrent_id {
            if let Some(hub) = &self.torrent {
                hub.stop(torrent_id);
            }
        }
        if let Some(slot) = self.tasks.get_mut(at) {
            // A failed row waiting to start again by itself doesn't any more:
            // stopping it stops it, as any other (#2694).
            let was_retrying = slot.retry.take().is_some();
            if was_retrying {
                slot.status = Status::Paused;
            }
            if slot.status.is_active() || slot.status == Status::Queued {
                slot.status = Status::Paused;
                slot.manual_queue = false;
            }
            slot.retried = 0;
            slot.rate = 0;
            slot.upload_rate = 0;
            slot.connections = 0;
            for part in &mut slot.video_files {
                if part.status.is_active() {
                    part.status = Status::Paused;
                }
                part.rate = 0;
            }
        }
        cx.notify();
    }
    /// Starts the row at `at`: continues it from its resume state when there is
    /// one, else puts it back in the queue to start from the beginning. Whether
    /// the resume state is there is a file read, looked at beside the window
    /// (#3122), never on its thread.
    pub(crate) fn start_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(at).cloned() else {
            return;
        };
        if task.trashed {
            return;
        }
        // A grouped video task's files are owned by the video hub; starting
        // the row again as an ordinary file would fetch the page instead.
        if task.is_video_group() {
            return;
        }
        // Started by hand: it no longer waits to start again by itself (#2694),
        // nor for a new address: this try tells if the old one still fails (#1744).
        if let Some(slot) = self.tasks.get_mut(at) {
            slot.retry = None;
            slot.waits_for_address = false;
            slot.manual_queue = false;
        }
        if self.jobs().iter().any(|job| job.id() == task.id) {
            return;
        }
        // A torrent resumes from librqbit's own saved state, not the HTTP
        // runner's partial file.
        if let Some(torrent_id) = task.torrent_id {
            if let Some(hub) = &self.torrent {
                hub.resume(torrent_id);
            }
            if let Some(slot) = self.tasks.get_mut(at) {
                slot.status = Status::Running;
                slot.error = None;
            }
            cx.notify();
            return;
        }
        // A restored list entry whose job wasn't bridged yet (a row imported
        // from a backup): start it from its kept .torrent and choice (#2800).
        if let Some(hash) = task.torrent_hash.clone()
            && let Some(hub) = &self.torrent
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
            if let Some(slot) = self.tasks.get_mut(at) {
                slot.torrent_id = Some(job);
                slot.status = Status::Running;
                slot.error = None;
            }
            cx.notify();
            return;
        }
        let id = task.id;
        let path = task.path();
        let replace = task.replace_file.as_deref() == Some(path.as_path());
        let source_empty = task.source.is_empty();
        let checksum = task.checksum.clone();
        let applied = Self::request_applied(&self.settings, &task);
        let proxy = Self::request_proxy(&self.settings, &task);
        let own = task.own.clone();
        let connection_limit = self.settings.connections();
        let limit = self.limit_for(&task);
        let cookies = task.cookies.clone();
        let referer = task.referer.clone();
        let auth = self.download_auth(&task.source);
        let was = task.status;
        let runner = self.runner.clone();
        // Mark the row as starting so a Stop pressed while the disk answers
        // keeps it stopped: the file read's answer then finds it changed.
        if let Some(slot) = self.tasks.get_mut(at) {
            slot.status = Status::Connecting;
        }
        cx.spawn(async move |this, cx| {
            let checked = cx
                .background_executor()
                .spawn(async move {
                    let resume_state = mdm_jobs::can_resume(&path);
                    if source_empty && !resume_state {
                        return StartCheck::Nothing;
                    }
                    if resume_state {
                        StartCheck::Resume(runner.resume(
                            id,
                            path,
                            &proxy,
                            &checksum,
                            &applied,
                            &own,
                            connection_limit,
                            limit,
                            cookies.as_deref(),
                            referer.as_deref(),
                            auth,
                            replace,
                        ))
                    } else {
                        StartCheck::Queue
                    }
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let Some(at) = shell.tasks.iter().position(|task| task.id == id) else {
                    return;
                };
                if shell.tasks[at].status != Status::Connecting
                    || shell.jobs().iter().any(|job| job.id() == id)
                {
                    return;
                }
                match checked {
                    // Nothing to fetch from: the row only says why, as before.
                    StartCheck::Nothing => {
                        shell.tasks[at].status = was;
                    }
                    StartCheck::Resume(Ok(job)) => {
                        job.set_limit(limit);
                        shell.jobs().push(job);
                        shell.tasks[at].status = Status::Connecting;
                    }
                    StartCheck::Resume(Err(why)) => {
                        eprintln!(
                            "could not resume {}: {why}",
                            shell.tasks[at].path().display()
                        );
                        shell.tasks[at].status = Status::Failed;
                        shell.tasks[at].error = Some(why);
                    }
                    StartCheck::Queue => {
                        shell.tasks[at].status = Status::Queued;
                        shell.pump(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    /// One key on one row: the row under the keyboard.
    pub(crate) fn toggle_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(at) else {
            return;
        };
        if task.trashed {
            return;
        }
        if task.status.is_active() || (task.status == Status::Queued && !task.manual_queue) {
            self.stop_at(at, cx);
        } else {
            self.start_at(at, cx);
        }
        self.persist();
    }
    /// ⌘C: the selected rows' addresses, one per line.
    pub(crate) fn copy_link(&mut self, cx: &mut Context<Self>) {
        let links: Vec<String> = self
            .selection
            .ids()
            .iter()
            .filter_map(|id| self.tasks.iter().find(|task| task.id == *id))
            .map(|task| task.source.clone())
            .filter(|source| !source.is_empty())
            .collect();
        if links.is_empty() {
            return;
        }
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(links.join("\n"));
        }
        cx.notify();
    }
    /// ⌘O / ⌘R: open the focused file, or show it in its folder.
    pub(crate) fn open_selected(&mut self, reveal: bool) {
        if let Some(task) = self.shown() {
            if reveal {
                let target = task.reveal_target();
                let target = if target.exists() {
                    target
                } else {
                    task.dir.clone()
                };
                open_with(&target, true);
            } else {
                open_with(&task.path(), false);
            }
        }
    }
    /// Upstream's question: one download, a named download, or many, with the
    /// very same sentences ConfirmDelete asks.
    fn delete_question(count: u64, first: &Task) -> String {
        if count == 1 {
            if first.status != Status::Done {
                // The catalog's source has a literal newline here (TSV `\n`).
                tr(
                    "The selected download is not complete. Are you sure you want to delete\n\
                   it from Mister Download Manager list of downloads?",
                )
                .to_string()
            } else {
                fmt(
                    tr(
                        "Are you sure you want to delete \"{name}\" from Mister Download Manager list of downloads?",
                    ),
                    &[("name", &i18n::isolate(&first.name))],
                )
            }
        } else {
            fmt(
                &tn(
                    count,
                    "Are you sure you want to delete {n} download from Mister Download Manager list of downloads?",
                    "Are you sure you want to delete these {n} downloads from Mister Download Manager list of downloads?",
                ),
                &[("n", &data(count))],
            )
        }
    }
    /// Delete with files (Shift+Delete, ⌘Backspace, or the context menu's
    /// "Remove with files"): always asks, because upstream never moves a file
    /// off the disk unasked (#1563).
    pub(crate) fn ask_delete(
        &mut self,
        ids: Vec<u64>,
        files: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gone: Vec<&Task> = ids
            .iter()
            .filter_map(|id| {
                self.tasks
                    .iter()
                    .find(|task| task.id == *id && !task.status.is_active())
            })
            .collect();
        let Some(first) = gone.first() else {
            return;
        };
        let count = gone.len() as u64;
        let text = Self::delete_question(count, first);
        let finished = gone
            .iter()
            .filter(|task| task.status == Status::Done)
            .count() as u64;
        self.confirm_delete(text, ids, count, files, finished, window, cx);
    }
    /// Plain Delete / Backspace: the current tab decides what it means.
    /// Downloading / Finished move the selected rows to the software recycle
    /// bin untouched; the recycle-bin tab asks before deleting them for good
    /// (like its row action and "Empty recycle bin").
    pub(crate) fn backspace_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selection.ids().to_vec();
        if ids.is_empty() {
            return;
        }
        if matches!(self.view(), View::Trash) {
            let trashed: Vec<u64> = ids
                .into_iter()
                .filter(|id| {
                    self.tasks
                        .iter()
                        .any(|task| task.id == *id && task.trashed)
                })
                .collect();
            if !trashed.is_empty() {
                self.confirm_trash_delete(trashed, window, cx);
            }
        } else {
            let live: Vec<u64> = ids
                .into_iter()
                .filter(|id| {
                    self.tasks
                        .iter()
                        .any(|task| task.id == *id && !task.trashed)
                })
                .collect();
            if !live.is_empty() {
                self.move_to_trash(&live, cx);
            }
        }
    }
    /// The selected rows, with their files only when the user asked for them.
    pub(crate) fn delete_selected(
        &mut self,
        files: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selection.ids().to_vec();
        self.ask_delete(ids, files, window, cx);
    }
    /// Remove these rows and delete their files: to the system Trash, or for
    /// good when Options → General → "Delete files for good" is ticked
    /// (#2661). A file that is already gone is no failure, as in upstream's
    /// deleter.
    pub(crate) fn trash_rows(&mut self, ids: &[u64], cx: &mut Context<Self>) -> Vec<DeleteFailure> {
        let for_good = self.settings.delete_for_good;
        self.remove_files_rows(ids, for_good, cx)
    }
    /// The same rows with their files removed the way the caller asks: sent to
    /// the Trash, or deleted for good.
    pub(crate) fn remove_files_rows(
        &mut self,
        ids: &[u64],
        for_good: bool,
        cx: &mut Context<Self>,
    ) -> Vec<DeleteFailure> {
        let mut failures = Vec::new();
        for &id in ids {
            let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
                continue;
            };
            if let Some(failure) = self.remove_file_row(at, for_good, cx) {
                failures.push(failure);
            }
        }
        failures
    }
    /// One row's file and state go to the Trash (or for good with
    /// `for_good`), then the row is dropped even if the bin kept the file.
    /// Returns the refusal to report, if any.
    pub(crate) fn trash_row(&mut self, at: usize, cx: &mut Context<Self>) -> Option<DeleteFailure> {
        let for_good = self.settings.delete_for_good;
        self.remove_file_row(at, for_good, cx)
    }
    fn remove_file_row(
        &mut self,
        at: usize,
        for_good: bool,
        cx: &mut Context<Self>,
    ) -> Option<DeleteFailure> {
        // `remove_at` changes indices; take what we need first.
        let (name, path, torrent_id) = {
            let Some(task) = self.tasks.get(at) else {
                return None;
            };
            // Upstream leaves a running download on the list.
            if task.status.is_active() {
                return None;
            }
            (task.name.clone(), task.path(), task.torrent_id)
        };
        // A finished torrent keeps seeding until its row is removed; deleting
        // the row also deletes what it wrote, as upstream's Trash does.
        if let Some(torrent_id) = torrent_id
            && let Some(hub) = &self.torrent
        {
            hub.remove(torrent_id, true);
        }
        let mut failure = None;
        if path.exists() {
            let removed = if for_good {
                delete_for_good(&path)
            } else {
                trash(&path)
            };
            if let Err(why) = removed {
                failure = Some((name, why.to_string()));
            } else {
                // Working data goes with it; upstream doesn't report a part
                // file or resume state that the Trash kept.
                let state = mdm_jobs::state_path(&path);
                if state.exists() {
                    if for_good {
                        let _ = std::fs::remove_file(&state);
                    } else {
                        let _ = trash(&state);
                    }
                }
            }
        }
        self.remove_at(at, cx);
        failure
    }
    /// Upstream's `deleter::failures_text`, said in a notification: the first
    /// refusal by name, then how many more there were.
    pub(crate) fn report_delete_failures(
        &mut self,
        failures: Vec<DeleteFailure>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((name, error)) = failures.first() else {
            return;
        };
        let mut text = fmt(
            tr("{file} could not be deleted from the disk: {error}"),
            &[("file", &i18n::isolate(name)), ("error", &data(error))],
        );
        let more = failures.len() - 1;
        if more > 0 {
            text.push('\n');
            text += &fmt(
                &tn(
                    more as u64,
                    "{n} more file could not be deleted either.",
                    "{n} more files could not be deleted either.",
                ),
                &[("n", &data(more))],
            );
        }
        self.show_notification(Notification::error(text).title(tr("Delete")), cx);
    }
    /// 放入回收站: stop the row without deleting any local file, flag it as
    /// trashed so only the recycle-bin tab shows it, and persist. No
    /// confirmation is asked and nothing on disk is touched.
    pub(crate) fn move_to_trash(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        let before = self.row_ids();
        let mut changed = false;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        for &id in ids {
            let Some(at) = self
                .tasks
                .iter()
                .position(|task| task.id == id && !task.trashed)
            else {
                continue;
            };
            // Stop engines/share without removing files. Done rows keep their
            // status (and still show under 已完成 once restored).
            self.stop_at(at, cx);
            if let Some(task) = self.tasks.get_mut(at) {
                task.trashed = true;
                task.trashed_at = now;
                task.retry = None;
                task.rate = 0;
                task.upload_rate = 0;
                task.connections = 0;
            }
            if self.detail_panel == Some(id) {
                self.detail_panel = None;
            }
            changed = true;
        }
        if !changed {
            return;
        }
        let after = self.row_ids();
        self.selection.after_removal(&before, &after);
        if after.is_empty() {
            self.selection = Selection::default();
        }
        self.hover_tip = None;
        self.hover_row = None;
        self.persist();
        self.show_toast(tr("Moved to Recycle Bin"), ToastKind::Success, cx);
        cx.notify();
    }

    /// Ask before permanently deleting recycle-bin rows, in Thunder's
    /// confirmation card; the file box starts ticked as in Thunder.
    pub(crate) fn confirm_trash_delete(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = ids.len() as u64;
        if count == 0 {
            return;
        }
        self.confirm_delete_kind(
            String::new(),
            ids,
            count,
            true,
            0,
            ConfirmKind::Delete,
            window,
            cx,
        );
    }

    /// 清空回收站: ask first; returns false when there is nothing to clear.
    pub(crate) fn confirm_empty_trash(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ids: Vec<u64> = self
            .tasks
            .iter()
            .filter(|task| task.trashed)
            .map(|task| task.id)
            .collect();
        if ids.is_empty() {
            return false;
        }
        self.confirm_trash_delete(ids, window, cx);
        true
    }

    /// 还原任务: take rows out of the software recycle bin. They return to
    /// 已完成 or 正在下载 by their kept status; stopped rows stay paused.
    pub(crate) fn restore_rows(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        let before = self.row_ids();
        let mut changed = false;
        let mut all_done = true;
        for task in &mut self.tasks {
            if task.trashed && ids.contains(&task.id) {
                if task.status != Status::Done {
                    all_done = false;
                }
                task.trashed = false;
                task.trashed_at = 0;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let after = self.row_ids();
        self.selection.after_removal(&before, &after);
        if after.is_empty() {
            self.selection = Selection::default();
        }
        self.hover_tip = None;
        self.hover_row = None;
        self.persist();
        let message = if all_done {
            tr("Restored to Finished list")
        } else {
            tr("Restored to Downloading list")
        };
        self.show_toast(message, ToastKind::Success, cx);
        cx.notify();
    }

    /// Take the row at `at` out of the list.
    pub(crate) fn remove_at(&mut self, at: usize, cx: &mut Context<Self>) {
        if at >= self.tasks.len() {
            return;
        }
        let before = self.row_ids();
        let removed = self.tasks[at].clone();
        let id = removed.id;
        let video_id = removed.video_id;
        let video_files = removed.video_files.clone();
        let gallery_id = self.tasks[at].gallery_id;
        let torrent_id = self.tasks[at].torrent_id;
        let pos = self.jobs().iter().position(|job| job.id() == id);
        if let Some(pos) = pos {
            let mut jobs = self.jobs();
            jobs[pos].cancel();
            jobs.remove(pos);
        }
        if let Some(video_id) = video_id {
            if let Some(hub) = &self.video {
                hub.stop(video_id);
            }
        }
        if let Some(hub) = &self.video {
            for part in &video_files {
                if let Some(hub_id) = part.hub_id {
                    hub.stop(hub_id);
                }
            }
        }
        if let Some(gallery_id) = gallery_id {
            if let Some(hub) = &self.gallery {
                hub.stop(gallery_id);
            }
        }
        if let Some(torrent_id) = torrent_id
            && let Some(hub) = &self.torrent
        {
            // Removing the row stops sharing but keeps the files on disk.
            hub.remove(torrent_id, false);
        }
        self.tasks.remove(at);
        self.record_cancelled(&removed);
        let after = self.row_ids();
        self.selection.after_removal(&before, &after);
        if after.is_empty() {
            self.selection = Selection::default();
        }
        self.hover_tip = None;
        self.hover_row = None;
        self.persist();
        cx.notify();
    }
    /// Take exactly these rows off the list, whatever the selection holds.
    pub(crate) fn remove_rows(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        let before = self.row_ids();
        let removed: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| ids.contains(&task.id))
            .cloned()
            .collect();
        self.tasks.retain(|task| !ids.contains(&task.id));
        for task in &removed {
            self.record_cancelled(task);
        }
        let after = self.row_ids();
        self.selection.after_removal(&before, &after);
        if self.detail_panel.is_some_and(|id| ids.contains(&id)) {
            self.detail_panel = None;
        }
        self.hover_tip = None;
        self.hover_row = None;
        self.persist();
        cx.notify();
    }
    /// Close the one thing floating over the list, topmost first: the checksum
    /// dialog, the confirm box, then the Add sheet. False when nothing is open.
    pub(crate) fn close_topmost(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.search_open {
            self.close_search(window, cx);
            return true;
        }
        if self.surfaces.refresh_dialog.is_some() {
            self.close_refresh_dialog(window, cx);
            return true;
        }
        if self.surfaces.checksum_dialog.is_some() {
            self.close_checksum(window, cx);
            return true;
        }
        if self.surfaces.clipboard_import.is_some() {
            self.close_clipboard_import(window, cx);
            return true;
        }
        if self.surfaces.list_import.is_some() {
            self.close_list_import(window, cx);
            return true;
        }
        if self.surfaces.unfinished_export.is_some() {
            self.close_unfinished_export(window, cx);
            return true;
        }
        if self.surfaces.unfinished_import.is_some() {
            self.close_unfinished_import(window, cx);
            return true;
        }
        if self.surfaces.share_ask.is_some() {
            self.dismiss_share(window, cx);
            return true;
        }
        if self.surfaces.confirm_dialog.is_some() {
            self.close_confirm(window, cx);
            return true;
        }
        if self.surfaces.add.is_some() {
            self.close_add(window, cx);
            return true;
        }
        false
    }
    pub(crate) fn on_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let shift = event.keystroke.modifiers.shift;
        let command = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;

        // Cmd+W (#2938): the topmost sheet or dialog closes, as Escape does;
        // with none open the main window closes, which is exactly the close
        // button's behaviour — into the menu bar, or a quit, as "Keep running
        // when closing the window" says. The downloads go on either way: the
        // engines belong to the process.
        if key == "w" && command && !shift && !event.keystroke.modifiers.alt {
            if self.close_topmost(window, cx) {
                return;
            }
            window.remove_window();
            return;
        }

        if key == "escape" && self.plus_menu_open {
            self.plus_menu_open = false;
            cx.notify();
            return;
        }
        if key == "escape" && self.row_menu.is_some() {
            self.row_menu = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.detail_panel.is_some() {
            self.close_torrent_panel(cx);
            return;
        }
        if key == "escape" && self.surfaces.refresh_dialog.is_some() {
            self.close_refresh_dialog(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.checksum_dialog.is_some() {
            self.close_checksum(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.clipboard_import.is_some() {
            self.close_clipboard_import(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.list_import.is_some() {
            self.close_list_import(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.unfinished_export.is_some() {
            self.close_unfinished_export(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.unfinished_import.is_some() {
            self.close_unfinished_import(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.share_ask.is_some() {
            self.dismiss_share(window, cx);
            return;
        }
        if key == "escape" && self.surfaces.confirm_dialog.is_some() {
            self.close_confirm(window, cx);
            return;
        }

        // While the new-task dialog is open it owns Escape; the textarea
        // keeps plain Enter for new lines, ⌘/Ctrl+Enter starts the download.
        if self.surfaces.add.is_some() {
            match key {
                "escape" => self.close_add(window, cx),
                "enter" if command => self.confirm_add(window, cx),
                _ => {}
            }
            return;
        }

        // With files picked in the Files tab, Space ticks or unticks them all,
        // F2 renames the one picked file or folder, ⌘A picks them all (#3133,
        // #3069). A pick comes first (a click on a row), so the list's keys
        // keep working when nothing in the tab is picked.
        let files_tab = self.detail_panel.is_some()
            && self.torrent_details.panel_tab == PanelTab::Files
            && self
                .panel_task()
                .is_some_and(|task| task.torrent_id.is_some() || task.torrent_hash.is_some());
        if files_tab && !self.torrent_details.picked.is_empty() {
            match (key, command) {
                ("space", false) => {
                    self.toggle_picked_files(cx);
                    return;
                }
                ("f2", false) if self.torrent_details.picked.len() == 1 => {
                    self.rename_picked_file(window, cx);
                    return;
                }
                ("a", true) => {
                    self.pick_all_files(cx);
                    return;
                }
                _ => {}
            }
        }

        match (key, command) {
            ("a", true) => self.select(Pick::All, cx),
            ("n", true) => self.open_add(window, cx),
            ("c", true) => self.copy_link(cx),
            ("o", true) => self.open_selected(false),
            ("r", true) => self.open_selected(true),
            ("backspace", true) => self.delete_selected(true, window, cx),
            ("k", true) => {
                let focus = self.search.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            ("up", _) => self.step(-1, shift, cx),
            ("down", _) => self.step(1, shift, cx),
            ("home", _) => self.move_to(0, shift, cx),
            ("end", _) => {
                let last = self.tasks.len().saturating_sub(1);
                self.move_to(last, shift, cx);
            }
            ("space", false) => self.toggle_selected(cx),
            // Shift+Delete asks with the file box ticked, as upstream does.
            ("delete", _) | ("backspace", _) if shift => {
                self.delete_selected(true, window, cx)
            }
            // Plain Delete / Backspace follows the tab: Downloading / Finished
            // move to the recycle bin, Recycle bin asks before deleting.
            ("delete", _) | ("backspace", _) => self.backspace_selected(window, cx),
            _ => {}
        }
    }
    pub(crate) fn count(&self, keep: impl Fn(Status) -> bool) -> String {
        self.tasks
            .iter()
            .filter(|t| !t.trashed && keep(t.status))
            .count()
            .to_string()
    }
    /// How many rows sit in Mister Download Manager's recycle bin.
    pub(crate) fn trash_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.trashed).count()
    }
    /// Adds a download to the list. It runs when a slot is free: the list may
    /// hold more downloads than the settings let run at once.
    pub(crate) fn start_download(&mut self, url: String, checksum: String, cx: &mut Context<Self>) {
        // A link from a second launch is one the person added by hand.
        let agent = self.own_user_agent();
        let manual = self.settings.only_add_to_queue;
        self.queue_download(
            url, checksum, None, None, None, None, None, None, false, None, None, agent, manual,
            cx,
        );
    }

    /// Options → Downloads → "User-Agent for manually added downloads":
    /// empty means the engine's own automatic choice.
    pub(crate) fn own_user_agent(&self) -> Option<String> {
        let agent = self.settings.user_agent.trim();
        (!agent.is_empty()).then(|| agent.to_owned())
    }
    /// Queue a link, with an optional folder and name from the browser.
    pub(crate) fn queue_download(
        &mut self,
        url: String,
        checksum: String,
        dir: Option<std::path::PathBuf>,
        name: Option<String>,
        cookies: Option<String>,
        referer: Option<String>,
        final_url: Option<String>,
        post: Option<String>,
        private: bool,
        proxy: Option<String>,
        proxy_pac: Option<String>,
        user_agent: Option<String>,
        manual_queue: bool,
        cx: &mut Context<Self>,
    ) {
        // Magnets never bypass the Add sheet: even a link from another launch
        // waits there for the file choice. The tick opens it with the window.
        if super::overlays::is_torrent_link(&url) {
            self.surfaces.pending_add_url = Some(url);
            // A magnet carries its own trackers: no browser request to keep.
            self.surfaces.pending_add_context = None;
            return;
        }
        self.next_id += 1;
        let id = self.next_id;
        let hint = name.unwrap_or_else(|| file_hint(&url));
        // The browser's folder wins; otherwise the category rules decide,
        // taking the page the file comes from into account (#385).
        let site = mdm_core::custom_categories::site_host(None, referer.as_deref(), &url);
        let dir = dir.unwrap_or_else(|| self.settings.destination_for_site(&hint, site.as_deref()));

        // The row exists before anything is fetched, so the list shows it at once.
        let mut row = Task::new(id, hint, dir);
        row.checksum = checksum;
        row.cookies = cookies;
        row.referer = referer.filter(|url| !url.trim().is_empty());
        row.final_url = final_url.filter(|url| !url.trim().is_empty());
        row.post = post;
        row.user_agent = user_agent;
        row.private = private;
        row.proxy = proxy;
        row.proxy_pac = proxy_pac;
        row.source = url;
        row.host = host_of(&row.source);
        row.status = Status::Queued;
        row.manual_queue = manual_queue;
        self.selection.set(id);
        self.tasks.insert(0, row);
        self.persist();
        if !manual_queue {
            self.pump(cx);
        }
        cx.notify();
    }
    /// Start a video download from the quality the user picked. The row goes
    /// into the same list as ordinary downloads; only its engine differs.
    pub(crate) fn start_video(
        &mut self,
        url: String,
        selector: String,
        dir: std::path::PathBuf,
        name: String,
        context: mdm_core::video::VideoContext,
        info: Option<mdm_core::video::LookupInfo>,
        subs: mdm_core::video::LookupSubs,
        container: mdm_core::video::VideoContainer,
        cx: &mut Context<Self>,
    ) {
        let started = self.video.as_ref().and_then(|hub| {
            hub.start(
                url.clone(),
                selector,
                dir.clone(),
                name.clone(),
                context.clone(),
                info,
                subs,
                container,
                &self.settings,
            )
        });
        let Some(video_id) = started else {
            self.video_state = tr("The video download could not start").into();
            cx.notify();
            return;
        };
        // The hub's id is unique on its own; the list's ids are separate.
        self.next_id += 1;
        let id = self.next_id;
        let mut row = Task::new(id, name, dir);
        row.source = url;
        row.host = host_of(&row.source);
        row.status = Status::Running;
        row.video_id = Some(video_id);
        self.selection.set(id);
        self.tasks.insert(0, row);
        self.persist();
        self.surfaces.add = None;
        cx.notify();
    }
    /// Start several video qualities as one folder task: one video hub job per
    /// file, collected in one download row that lists them in its Files panel.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_video_group(
        &mut self,
        url: String,
        dir: std::path::PathBuf,
        folder_name: String,
        parts: Vec<(
            String,
            String,
            mdm_core::video::LookupSubs,
            mdm_core::video::VideoContainer,
        )>,
        context: mdm_core::video::VideoContext,
        info: Option<mdm_core::video::LookupInfo>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(hub) = self.video.clone() else {
            self.video_state = tr("The video download could not start").into();
            cx.notify();
            return false;
        };
        let mut files: Vec<mdm_core::task::VideoFile> = Vec::new();
        for (selector, name, subs, container) in parts {
            if let Some(hub_id) = hub.start(
                url.clone(),
                selector,
                dir.clone(),
                name.clone(),
                context.clone(),
                info.clone(),
                subs,
                container,
                &self.settings,
            ) {
                files.push(mdm_core::task::VideoFile {
                    hub_id: Some(hub_id),
                    name,
                    status: Status::Running,
                    done: 0,
                    size: None,
                    rate: 0,
                    error: None,
                    stage: None,
                });
            }
        }
        if files.is_empty() {
            self.video_state = tr("The video download could not start").into();
            cx.notify();
            return false;
        }
        self.next_id += 1;
        let id = self.next_id;
        let mut row = Task::new(id, folder_name, dir);
        row.source = url;
        row.host = host_of(&row.source);
        row.status = Status::Running;
        row.video_files = files;
        self.selection.set(id);
        self.tasks.insert(0, row);
        self.persist();
        self.surfaces.add = None;
        cx.notify();
        true
    }

    /// Start a gallery through gallery-dl. Its files land in `folder`; the row
    /// joins the same list and is polled like a video row.
    pub(crate) fn start_gallery(
        &mut self,
        url: String,
        folder: std::path::PathBuf,
        name: String,
        context: mdm_core::gallery::GalleryContext,
        only: Option<Vec<std::path::PathBuf>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let started = self.gallery.as_ref().and_then(|hub| {
            hub.start(
                url.clone(),
                folder.clone(),
                context,
                &self.settings,
                only,
            )
        });
        let Some(gallery_id) = started else {
            let message: String =
                tr("gallery-dl is not installed (Add URL with a gallery's address installs it)")
                    .into();
            self.video_state = message.clone();
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.error = Some(message);
            }
            cx.notify();
            return false;
        };
        self.next_id += 1;
        let id = self.next_id;
        let mut row = Task::new(id, name, folder);
        row.source = url;
        row.host = host_of(&row.source);
        row.status = Status::Running;
        row.gallery_id = Some(gallery_id);
        self.selection.set(id);
        self.tasks.insert(0, row);
        self.persist();
        self.surfaces.add = None;
        cx.notify();
        true
    }

    /// Start a torrent whose file list the Add sheet already parsed. No second
    /// swarm lookup, and no row until the user confirmed the ticked files.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_torrent_meta(
        &mut self,
        meta: mdm_core::torrent::Meta,
        url: String,
        dir: std::path::PathBuf,
        name: String,
        create_subfolder: bool,
        files: Option<Vec<usize>>,
        priorities: Vec<u8>,
        paused: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(hub) = &self.torrent else {
            self.video_state = super::overlays::torrent_start_failure(None).into();
            cx.notify();
            return;
        };
        let folder = meta.folder_in_with_subfolder(&dir, create_subfolder);
        let size = meta.total();
        let hash = meta.info_hash.clone();
        let chosen_files = files.clone();
        let torrent_id = hub.start_meta(meta, dir, create_subfolder, files, paused);
        // Priorities set in Add torrent (#2738): the session takes them with
        // the torrent, and the row keeps them for the next run.
        if !priorities.is_empty() {
            hub.set_priorities(torrent_id, priorities.clone());
        }
        self.next_id += 1;
        let id = self.next_id;
        let mut row = Task::new(id, name, folder);
        row.source = url;
        row.host = host_of(&row.source);
        row.status = if paused {
            Status::Paused
        } else {
            Status::Running
        };
        row.size = Some(size);
        row.torrent_id = Some(torrent_id);
        row.torrent_files = chosen_files;
        row.torrent_priorities = priorities;
        // The hash the sheet already knows: Torrent → Save .torrent file as...
        // and the restored session's bridge both read it (#2813).
        row.torrent_hash = Some(hash);
        self.selection.set(id);
        self.tasks.insert(0, row);
        self.persist();
        self.surfaces.add = None;
        cx.notify();
    }

    /// Torrent settings' watched folder (#2738): each .torrent new there opens
    /// Add torrent, or, with "Add them without asking", is looked up and added
    /// straight away. Called once a tick; the folder is looked at every 5 s.
    pub(crate) fn watch_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut finished = Vec::new();
        let mut pending = std::mem::take(&mut self.watch_probes);
        pending.retain(|(path, probe)| match probe.take() {
            Some(answer) => {
                finished.push((path.clone(), answer));
                false
            }
            None => true,
        });
        self.watch_probes = pending;
        for (path, answer) in finished {
            self.watch_add(&path, answer, window, cx);
        }
        let dir = self.settings.torrent_watch_dir.trim().to_owned();
        if dir.is_empty() {
            return;
        }
        let state = mdm_core::store::data_dir().join("torrent");
        let found = self.torrent_watch.due(
            std::path::Path::new(&dir),
            Some(&state),
            std::time::Instant::now(),
        );
        for path in found {
            if !self.settings.torrent_watch_quiet {
                self.open_add_url(path.display().to_string(), window, cx);
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let file = i18n::isolate(&name);
            let failure = match self.torrent.as_ref() {
                None => Some(super::overlays::torrent_start_failure(None)),
                Some(hub) => {
                    match mdm_core::torrent::TorrentHub::file_source(&path.display().to_string()) {
                        None => Some(tr("Torrent files could not be read.").to_owned()),
                        Some(source) => match hub.probe(source) {
                            Some(probe) => {
                                self.watch_probes.push((path.clone(), probe));
                                None
                            }
                            None => Some(super::overlays::torrent_start_failure(Some(hub))),
                        },
                    }
                }
            };
            if let Some(why) = failure {
                let text = fmt(
                    tr("{file} was not added: {error}"),
                    &[("file", &file), ("error", &data(&why))],
                );
                self.show_notification(Notification::error(text).title(tr("Watched folder")), cx);
            }
        }
    }

    /// A watched folder's .torrent, looked up, added without asking: every
    /// file, to the save folder, started. Not when the list has it, or files of
    /// its names are already in the folder (nothing is written into them
    /// unasked); what stops it is said.
    fn watch_add(
        &mut self,
        path: &std::path::Path,
        answer: Result<mdm_core::torrent::Meta, String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file = i18n::isolate(&name);
        let why = match answer {
            Err(e) => e,
            Ok(meta) => {
                if self
                    .tasks
                    .iter()
                    .any(|task| task.torrent_hash.as_deref() == Some(meta.info_hash.as_str()))
                {
                    return;
                }
                let dir = self.settings.save_to.clone();
                if meta.existing_in(&dir).is_empty() {
                    let row_name = meta.name.clone();
                    self.start_torrent_meta(
                        meta,
                        path.display().to_string(),
                        dir,
                        row_name,
                        true,
                        None,
                        Vec::new(),
                        false,
                        cx,
                    );
                    self.show_notification(
                        Notification::info(fmt(
                            tr("Added from the watched folder ({file})"),
                            &[("file", &file)],
                        ))
                        .title(tr("Watched folder")),
                        cx,
                    );
                    return;
                }
                fmt(
                    tr("files of its names are already in {folder}"),
                    &[("folder", &i18n::ltr(&dir.display().to_string()))],
                )
            }
        };
        let text = fmt(
            tr("{file} was not added: {error}"),
            &[("file", &file), ("error", &data(&why))],
        );
        self.show_notification(Notification::error(text).title(tr("Watched folder")), cx);
    }

    /// What applies to `task`'s request (#1778, #2429): its site's rule, then
    /// what the browser or aria2 handed over, then its own settings.
    fn request_applied(
        settings: &mdm_core::settings::Settings,
        task: &Task,
    ) -> mdm_ipc::siterules::Applied {
        Self::request_applied_for(settings, task, &task.source)
    }

    /// [`Self::request_applied`] for an address other than the row's own, as a
    /// candidate fresh address is (#1744): site rules match that address.
    pub(crate) fn request_applied_for(
        settings: &mdm_core::settings::Settings,
        task: &Task,
        url: &str,
    ) -> mdm_ipc::siterules::Applied {
        let mut applied = mdm_core::address::parse_address(url)
            .map(|url| settings.site_settings(&url))
            .unwrap_or_default();
        if applied.user_agent.is_none() {
            applied.user_agent = task.user_agent.clone();
        }
        for (name, value) in &task.headers {
            if !applied
                .headers
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(name))
            {
                applied.headers.push((name.clone(), value.clone()));
            }
        }
        // Its own settings come last: they replace a site rule's or the
        // browser's of the same name.
        let own = &task.own;
        if let Some(agent) = own.effective_agent() {
            applied.user_agent = Some(agent);
            applied
                .headers
                .retain(|(name, _)| !name.eq_ignore_ascii_case("user-agent"));
        }
        for (name, value) in own.extra_headers() {
            applied
                .headers
                .retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
            applied.headers.push((name, value));
        }
        if let Some(n) = own.connections.or(task.own_connections) {
            applied.connections = Some(n.clamp(1, settings.connections()));
        }
        applied
    }

    /// The proxy `task` goes through (#1778): its own choice, else the one the
    /// browser used, else Options'.
    pub(crate) fn request_proxy(
        settings: &mdm_core::settings::Settings,
        task: &Task,
    ) -> mdm_core::settings::ProxySettings {
        if let Some(proxy) = task.own.proxy_settings() {
            return proxy;
        }
        match (&task.proxy, &task.proxy_pac) {
            (Some(url), _) if !url.is_empty() => mdm_core::settings::ProxySettings {
                mode: ProxyMode::Manual,
                url: url.clone(),
                http: true,
                https: true,
                ..Default::default()
            },
            (_, Some(pac)) if !pac.is_empty() => mdm_core::settings::ProxySettings {
                mode: ProxyMode::Pac,
                script: pac.clone(),
                ..Default::default()
            },
            _ => settings.proxy.clone(),
        }
    }

    /// Starts waiting downloads while there is room to run them. Called whenever
    /// the list changes: a new download, a finished one, a setting.
    pub(crate) fn pump(&mut self, cx: &mut Context<Self>) {
        let limit = self.settings.active();
        let mut active = self
            .tasks
            .iter()
            .filter(|task| !task.trashed && task.status.is_active())
            .count();
        if active >= limit {
            return;
        }

        // Oldest first, as a plain queue: the list's display sort is separate
        // from the order downloads actually start.
        let mut waiting: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                !task.trashed
                    && task.status == Status::Queued
                    && !task.manual_queue
                    && !task.source.is_empty()
            })
            .filter(|(_, task)| !self.jobs().iter().any(|job| job.id() == task.id))
            .map(|(ix, _)| ix)
            .collect();
        waiting.sort_by_key(|ix| {
            let task = &self.tasks[*ix];
            (task.added, task.id)
        });

        let mut started = false;
        for ix in waiting {
            if active >= limit {
                break;
            }
            let (
                id,
                url,
                dir,
                replace_at,
                limit,
                checksum,
                applied,
                own,
                cookies,
                referer,
                post,
                proxy,
                auth,
                unlocker,
                connections,
            ) = {
                let task = &self.tasks[ix];
                let url = fetch_url(task);
                let auth = self.download_auth(&url);
                let unlocker = self.download_unlocker(&url);
                let applied = Self::request_applied(&self.settings, task);
                let proxy = Self::request_proxy(&self.settings, task);
                let path = task.path();
                let replace_at =
                    (task.replace_file.as_deref() == Some(path.as_path())).then_some(path);
                (
                    task.id,
                    url,
                    task.dir.clone(),
                    replace_at,
                    self.limit_for(task),
                    task.checksum.clone(),
                    applied,
                    task.own.clone(),
                    task.cookies.clone(),
                    task.referer.clone(),
                    task.post.clone(),
                    proxy,
                    auth,
                    unlocker,
                    self.settings.connections(),
                )
            };
            let start_result = match replace_at {
                Some(replace_at) => self.runner.start_replacing(
                    id,
                    &url,
                    dir,
                    replace_at,
                    connections,
                    &proxy,
                    &checksum,
                    &applied,
                    &own,
                    cookies.as_deref(),
                    referer.as_deref(),
                    post.as_deref(),
                    auth,
                    unlocker,
                    self.settings.ignore_mtime,
                    limit,
                ),
                None => self.runner.start(
                    id,
                    &url,
                    dir,
                    connections,
                    &proxy,
                    &checksum,
                    &applied,
                    &own,
                    cookies.as_deref(),
                    referer.as_deref(),
                    post.as_deref(),
                    auth,
                    unlocker,
                    self.settings.ignore_mtime,
                    limit,
                ),
            };
            match start_result {
                Ok(job) => {
                    job.set_limit(limit);
                    self.jobs().push(job);
                    self.tasks[ix].status = Status::Connecting;
                    self.tasks[ix].waits_for_address = false;
                    self.tasks[ix].manual_queue = false;
                    active += 1;
                    started = true;
                }
                Err(why) => {
                    eprintln!("download did not start: {why}");
                    self.tasks[ix].status = Status::Failed;
                    self.tasks[ix].manual_queue = false;
                    self.tasks[ix].error = Some(why);
                    started = true;
                }
            }
        }
        if started {
            self.persist();
        }
        cx.notify();
    }
    /// The original's "Show download complete dialog": one notification per
    /// finished download, unless it was turned off in Options → Downloads.
    /// Under the title it carries the time taken and average speed when they
    /// are known (#2433), as the original's Download complete does.
    pub(crate) fn notify_done(&mut self, ids: &[u64], window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.show_complete {
            return;
        }
        let mut texts: Vec<String> = Vec::new();
        for id in ids {
            let Some(task) = self.tasks.iter().find(|task| task.id == *id) else {
                continue;
            };
            let mut text = tr("Download complete").to_string();
            if let Some(line) = mdm_core::task::taken_line(task.active_ms, task.average_rate()) {
                text.push_str(" · ");
                text.push_str(&line);
            }
            texts.push(text);
        }
        if texts.is_empty() {
            texts.push(tr("Download complete").to_string());
        }
        // Options → Downloads → "Don't show pop-ups while a full-screen app
        // or presentation is running": wait while this window is full-screen,
        // then show them in order. Other apps' full-screen state isn't told
        // to a program on macOS, as in the original there.
        for text in texts {
            if self.settings.hold_popups && window.is_fullscreen() {
                self.held_popups.push(text);
            } else {
                self.show_toast(text, ToastKind::Success, cx);
            }
        }
    }

    /// Show the pop-ups the full-screen window held, once it is back.
    pub(crate) fn flush_held_popups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.held_popups.is_empty() || (self.settings.hold_popups && window.is_fullscreen()) {
            return;
        }
        for text in std::mem::take(&mut self.held_popups) {
            self.show_toast(text, ToastKind::Success, cx);
        }
    }

    /// Copy the video engine's progress into the matching rows.
    pub(crate) fn poll_videos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = &self.video else {
            return;
        };
        // Collect first: the hub is borrowed immutably while rows are changed.
        let updates: Vec<(u64, mdm_core::video::Progress)> = self
            .tasks
            .iter()
            .filter_map(|task| {
                task.video_id
                    .and_then(|id| hub.progress(id).map(|p| (task.id, p)))
            })
            .collect();
        let group_updates: Vec<(u64, Vec<(usize, mdm_core::video::Progress)>)> = self
            .tasks
            .iter()
            .filter_map(|task| {
                if task.video_files.is_empty() {
                    return None;
                }
                let parts: Vec<(usize, mdm_core::video::Progress)> = task
                    .video_files
                    .iter()
                    .enumerate()
                    .filter_map(|(index, part)| {
                        part.hub_id
                            .and_then(|id| hub.progress(id).map(|p| (index, p)))
                    })
                    .collect();
                (!parts.is_empty()).then_some((task.id, parts))
            })
            .collect();
        if updates.is_empty() && group_updates.is_empty() {
            return;
        }
        let mut changed = false;
        let mut settled = false;
        let mut failed = false;
        let mut completed: Vec<(u64, String)> = Vec::new();
        let mut completed_ids: Vec<u64> = Vec::new();
        let mut failed_ids: Vec<u64> = Vec::new();
        for (task_id, progress) in updates {
            let Some(slot) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
                continue;
            };
            let was = slot.status;
            let next_stage = matches!(progress.state, mdm_core::video::State::Running)
                .then_some(progress.stage);
            if slot.video_stage != next_stage {
                slot.video_stage = next_stage;
                changed = true;
            }
            let status = match progress.state {
                mdm_core::video::State::Running => Status::Running,
                mdm_core::video::State::Done(path) => {
                    if was != Status::Done {
                        completed.push((task_id, path.to_string_lossy().into_owned()));
                        completed_ids.push(task_id);
                    }
                    Status::Done
                }
                mdm_core::video::State::Failed(why) => {
                    slot.error = Some(why);
                    Status::Failed
                }
                mdm_core::video::State::Stopped => Status::Paused,
            };
            if slot.status != status {
                settled = true;
                changed = true;
                if status == Status::Failed {
                    failed = true;
                    failed_ids.push(task_id);
                }
                slot.status = status;
            }
            if slot.done != progress.downloaded || slot.rate != progress.speed as u64 {
                changed = true;
                slot.done = progress.downloaded;
                slot.rate = progress.speed as u64;
            }
            if slot.size != progress.total {
                changed = true;
                slot.size = progress.total;
            }
        }
        for (task_id, parts) in group_updates {
            let Some(slot) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
                continue;
            };
            let was = slot.status;
            for (index, progress) in parts {
                let Some(part) = slot.video_files.get_mut(index) else {
                    continue;
                };
                let next_stage = matches!(progress.state, mdm_core::video::State::Running)
                    .then_some(progress.stage);
                if part.stage != next_stage {
                    part.stage = next_stage;
                    changed = true;
                }
                let status = match progress.state {
                    mdm_core::video::State::Running => Status::Running,
                    mdm_core::video::State::Done(_) => {
                        if part.error.take().is_some() {
                            changed = true;
                        }
                        Status::Done
                    }
                    mdm_core::video::State::Failed(why) => {
                        if part.error.as_deref() != Some(why.as_str()) {
                            part.error = Some(why);
                            changed = true;
                        }
                        Status::Failed
                    }
                    mdm_core::video::State::Stopped => Status::Paused,
                };
                if part.status != status {
                    part.status = status;
                    changed = true;
                }
                if part.done != progress.downloaded || part.rate != progress.speed as u64 {
                    part.done = progress.downloaded;
                    part.rate = progress.speed as u64;
                    changed = true;
                }
                if part.size != progress.total {
                    part.size = progress.total;
                    changed = true;
                }
            }
            let active = slot.video_files.iter().any(|part| part.status.is_active());
            let all_done = slot
                .video_files
                .iter()
                .all(|part| part.status == Status::Done);
            let any_failed = slot
                .video_files
                .iter()
                .any(|part| part.status == Status::Failed);
            let any_paused = slot
                .video_files
                .iter()
                .any(|part| part.status == Status::Paused);
            let status = if active {
                Status::Running
            } else if all_done {
                Status::Done
            } else if any_failed {
                Status::Failed
            } else if any_paused {
                Status::Paused
            } else {
                slot.status
            };
            if slot.status != status {
                slot.status = status;
                settled = true;
                changed = true;
                if status == Status::Done && was != Status::Done {
                    completed.push((task_id, slot.dir.to_string_lossy().into_owned()));
                    completed_ids.push(task_id);
                }
                if status == Status::Failed && was != Status::Failed {
                    failed = true;
                    failed_ids.push(task_id);
                }
            }
            let done: u64 = slot.video_files.iter().map(|part| part.done).sum();
            let rate: u64 = slot.video_files.iter().map(|part| part.rate).sum();
            let size = slot
                .video_files
                .iter()
                .all(|part| part.size.is_some())
                .then(|| slot.video_files.iter().filter_map(|part| part.size).sum());
            if slot.done != done {
                slot.done = done;
                changed = true;
            }
            if slot.rate != rate {
                slot.rate = rate;
                changed = true;
            }
            if slot.size != size {
                slot.size = size;
                changed = true;
            }
            let error = slot
                .video_files
                .iter()
                .find_map(|part| part.error.clone());
            if slot.error != error {
                slot.error = error;
                changed = true;
            }
        }
        self.record_stats(&completed_ids, &failed_ids);
        if failed {
            self.play_event_sound(mdm_core::settings::SoundEvent::Failed);
        }
        let finished_now = !completed.is_empty();
        for (id, path) in completed {
            let slot = self.tasks.iter_mut().find(|t| t.id == id);
            if let Some(slot) = slot {
                // The engine reports the saved file; keep the row's name honest.
                if !slot.is_video_group()
                    && let Some(name) = std::path::Path::new(&path).file_name()
                {
                    slot.name = name.to_string_lossy().into_owned();
                }
            }
            self.play_event_sound(mdm_core::settings::SoundEvent::Done);
        }
        // Preview's hidden links go once their video is made or failed
        // (#3124), so no `.mdm-preview` folder lingers when it is over.
        if !completed_ids.is_empty() || !failed_ids.is_empty() {
            self.previews.retain(|(id, file)| {
                if completed_ids.contains(id) || failed_ids.contains(id) {
                    super::files::clear_preview(file);
                    false
                } else {
                    true
                }
            });
        }
        if finished_now {
            // "Exit MDM when all downloads finish" counts from here (#2487).
            self.all_done_pending = true;
            self.notify_done(&completed_ids, window, cx);
        }
        if settled {
            self.persist();
        }
        if changed {
            cx.notify();
        }
    }
    /// Copy the gallery engine's progress into the matching rows.
    pub(crate) fn poll_galleries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = &self.gallery else {
            return;
        };
        let updates: Vec<(u64, mdm_core::gallery::Progress)> = self
            .tasks
            .iter()
            .filter_map(|task| {
                task.gallery_id
                    .and_then(|id| hub.progress(id).map(|p| (task.id, p)))
            })
            .collect();
        if updates.is_empty() {
            return;
        }
        let mut changed = false;
        let mut settled = false;
        let mut failed = false;
        let mut done = false;
        let mut done_ids: Vec<u64> = Vec::new();
        let mut failed_ids: Vec<u64> = Vec::new();
        for (task_id, progress) in updates {
            let Some(slot) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
                continue;
            };
            let was = slot.status;
            let status = match progress.state {
                mdm_core::gallery::State::Running => Status::Running,
                mdm_core::gallery::State::Done(_) => {
                    if was != Status::Done {
                        done = true;
                        done_ids.push(task_id);
                    }
                    Status::Done
                }
                mdm_core::gallery::State::Failed(why) => {
                    slot.error = Some(why);
                    Status::Failed
                }
                mdm_core::gallery::State::Stopped => Status::Paused,
            };
            if slot.status != status {
                settled = true;
                changed = true;
                if status == Status::Failed {
                    failed = true;
                    failed_ids.push(task_id);
                }
                slot.status = status;
            }
            if slot.done != progress.downloaded || slot.rate != progress.speed as u64 {
                changed = true;
                slot.done = progress.downloaded;
                slot.rate = progress.speed as u64;
            }
            if slot.size != progress.total {
                changed = true;
                slot.size = progress.total;
            }
        }
        self.record_stats(&done_ids, &failed_ids);
        if failed {
            self.play_event_sound(mdm_core::settings::SoundEvent::Failed);
        }
        if done {
            self.all_done_pending = true;
            self.play_event_sound(mdm_core::settings::SoundEvent::Done);
            self.notify_done(&done_ids, window, cx);
        }
        if settled {
            self.persist();
        }
        if changed {
            cx.notify();
        }
    }
    /// Tasks → Export → Download list backup... (#3051): the list, its
    /// categories and the settings written to the file the person picks, off
    /// the window's thread.
    pub(crate) fn export_list_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = tr("Export download list").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    crate::shell::pick_save_path(&prompt, mdm_core::listbackup::FILE_NAME)
                })
                .await;
            let Some(path) = picked else {
                return;
            };
            let _ = this.update_in(cx, |shell, _window, cx| {
                let title = tr("Export download list");
                let saved = shell
                    .tasks
                    .iter()
                    .filter(|task| shell.settings.keep_private_downloads || !task.private)
                    .count();
                let text = mdm_core::listbackup::export(&shell.tasks, &shell.settings);
                match std::fs::write(&path, text) {
                    Ok(()) => shell.show_notification(
                        Notification::info(mdm_core::listbackup::saved_text(
                            std::path::Path::new(&path),
                            saved,
                        ))
                        .title(title),
                        cx,
                    ),
                    Err(e) => shell.show_notification(
                        Notification::error(fmt(
                            tr("The list could not be saved: {error}"),
                            &[("error", &data(e))],
                        ))
                        .title(title),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// Tasks → Import → Download list backup... (#3051): reads the file
    /// picked beside the window and shows what importing it would add.
    pub(crate) fn import_list_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = tr("Import download list").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let path = crate::shell::pick_import_file(&prompt)?;
                    let result = mdm_core::listbackup::read_file(std::path::Path::new(&path))
                        .map_err(|e| {
                            fmt(
                                tr("The file could not be read: {error}"),
                                &[("error", &data(e))],
                            )
                        })
                        .and_then(|text| {
                            mdm_core::listbackup::read(&text).map_err(|refused| refused.text())
                        });
                    Some((path, result))
                })
                .await;
            let Some((path, result)) = read else {
                return;
            };
            let _ = this.update_in(cx, |shell, window, cx| {
                let title = tr("Import download list");
                match result {
                    Ok(incoming) => {
                        shell.open_list_import(std::path::PathBuf::from(path), incoming, window, cx)
                    }
                    Err(why) => shell.show_notification(Notification::error(why).title(title), cx),
                }
            });
        })
        .detach();
    }

    /// Copy the torrent session's progress into its rows. Seeding rows stay
    /// active and show the upload speed until a sharing limit is reached.
    pub(crate) fn poll_torrents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Sharing's guard rails (#2577): the automatic upload cap and the
        // metered gate, once a tick, before the rows are read.
        let measured = self
            .torrent
            .as_ref()
            .and_then(|hub| hub.share_tick(&self.settings));
        if let Some(kept) = measured {
            self.settings.torrent_upload_measured = kept;
            self.persist_settings();
        }
        let Some(hub) = self.torrent.clone() else {
            return;
        };
        // Whatever failed out of sight of a click (#3069): a rename inside a
        // torrent that couldn't finish, said once.
        for notice in hub.take_notices() {
            self.show_notification(Notification::error(notice).title(tr("Rename")), cx);
        }
        // A torrent row without a job (one just imported from a backup):
        // bridge it to its kept .torrent so its details and Resume work
        // (#2800).
        for task in &mut self.tasks {
            if task.torrent_id.is_some() {
                continue;
            }
            let Some(hash) = task.torrent_hash.clone() else {
                continue;
            };
            let job = hub.restore_kept(
                hash,
                task.name.clone(),
                task.status == Status::Done,
                task.dir.clone(),
                task.torrent_files.clone(),
                task.torrent_priorities.clone(),
            );
            hub.set_share_limits(job, task.torrent_share);
            task.torrent_id = Some(job);
        }
        // The inspector follows the row the properties strip describes, not
        // whichever torrent happens to update first this tick.
        let panel_task = self
            .detail_panel
            .and_then(|id| self.tasks.iter().find(|task| task.id == id));
        let selected = panel_task
            .or_else(|| self.shown())
            .and_then(|task| task.torrent_id);
        let updates: Vec<(u64, mdm_core::torrent::Progress)> = self
            .tasks
            .iter()
            .filter_map(|task| {
                task.torrent_id
                    .and_then(|id| hub.progress(id).map(|p| (task.id, p)))
            })
            .collect();
        use mdm_core::torrent::State as TorrentState;
        let mut changed = false;
        let mut settled = false;
        let mut failed = false;
        let mut completed = false;
        let mut done_ids: Vec<u64> = Vec::new();
        // Rows a torrent's own share limit takes off the list (#2738): the
        // session already let the torrent go, with its files when chosen.
        let mut share_gone: Vec<(u64, Option<u64>)> = Vec::new();
        // Finished torrents waiting for "Keep sharing?" (#2577).
        let mut asking_ids: Vec<u64> = Vec::new();
        let mut failed_ids: Vec<u64> = Vec::new();
        for (task_id, progress) in updates {
            let Some(slot) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
                continue;
            };
            if progress.other_seeds != slot.torrent_other_seeds {
                slot.torrent_other_seeds = progress.other_seeds;
                settled = true;
                changed = true;
            }
            if progress.share_end.is_some() && progress.state == mdm_core::torrent::State::Done {
                share_gone.push((task_id, slot.torrent_id));
            }
            let state = progress.state.clone();
            // Everything is there and it is only sharing: #2487 treats that as
            // done, so the row cannot keep "Exit when all downloads finish" open.
            let seeding = state == TorrentState::Seeding;
            let status = match state {
                TorrentState::Metadata => Status::Connecting,
                TorrentState::Running | TorrentState::Seeding => Status::Running,
                TorrentState::Done => Status::Done,
                TorrentState::Failed(why) => {
                    slot.error = Some(why);
                    Status::Failed
                }
                TorrentState::Paused => Status::Paused,
            };
            slot.seeding = seeding;
            if slot.sharing != progress.sharing {
                slot.sharing = progress.sharing;
                changed = true;
            }
            if progress.sharing == mdm_core::torrent::ShareNow::Asking {
                asking_ids.push(task_id);
            }
            if slot.status != status {
                settled = true;
                changed = true;
                if status == Status::Failed {
                    failed = true;
                    failed_ids.push(task_id);
                }
                if status == Status::Done {
                    completed = true;
                    done_ids.push(task_id);
                }
                slot.status = status;
            }
            let speed = if status == Status::Running {
                progress.down_speed as u64
            } else {
                0
            };
            let upload_speed = if status == Status::Running {
                progress.up_speed as u64
            } else {
                0
            };
            if slot.done != progress.done || slot.rate != speed || slot.upload_rate != upload_speed
            {
                changed = true;
                slot.done = progress.done;
                slot.rate = speed;
                slot.upload_rate = upload_speed;
            }
            if slot.size != Some(progress.total) {
                changed = true;
                slot.size = Some(progress.total);
            }
            if let Some(hash) = progress.hash
                && slot.torrent_hash.as_deref() != Some(&hash)
            {
                changed = true;
                slot.torrent_hash = Some(hash);
            }
            if !progress.name.is_empty() && slot.name != progress.name {
                changed = true;
                slot.name = progress.name;
            }
        }
        // "Keep sharing?" (#2577): finished torrents, never asked yet.
        if !asking_ids.is_empty()
            && self.settings.torrent_keep_sharing
            && !self.settings.torrent_share_asked
        {
            self.open_share_ask(asking_ids, window, cx);
        }
        // The question only stays up about torrents still waiting for it.
        if self.surfaces.share_ask.is_some() {
            let still_asking: Vec<u64> = self
                .tasks
                .iter()
                .filter(|task| task.sharing == mdm_core::torrent::ShareNow::Asking)
                .map(|task| task.id)
                .collect();
            let mut closed = false;
            if let Some(ask) = self.surfaces.share_ask.as_mut() {
                let before = ask.ids.len();
                ask.ids.retain(|id| still_asking.contains(id));
                if ask.ids.len() != before {
                    changed = true;
                }
                if ask.ids.is_empty() {
                    closed = true;
                }
            }
            if closed {
                self.surfaces.share_ask = None;
                window.focus(&self.focus.clone(), cx);
                cx.notify();
            }
        }
        if self.torrent_details.task_id != selected {
            self.torrent_details.task_id = selected;
            self.torrent_details.swarm = mdm_core::torrent::Swarm::default();
            self.torrent_details.piece_length = 0;
            self.torrent_details.picked.clear();
            self.torrent_details.anchor = None;
            changed = true;
        }
        if let Some(id) = selected {
            // `seen_swarm` asks the watch thread to keep reading the details.
            // Comparing snapshots keeps a paused torrent from redrawing every
            // tick while its numbers stand still.
            let swarm = hub.swarm(id).unwrap_or_default();
            if swarm != self.torrent_details.swarm {
                self.torrent_details.swarm = swarm;
                let shown: Vec<usize> = self
                    .torrent_details
                    .swarm
                    .files
                    .iter()
                    .map(|file| file.index)
                    .collect();
                self.torrent_details
                    .picked
                    .retain(|index| shown.contains(index));
                if self
                    .torrent_details
                    .anchor
                    .is_some_and(|anchor| !shown.contains(&anchor))
                {
                    self.torrent_details.anchor = None;
                }
                changed = true;
            }
            let piece = hub.piece_length(id);
            if piece != self.torrent_details.piece_length {
                self.torrent_details.piece_length = piece;
                changed = true;
            }
        }
        if !share_gone.is_empty() {
            for (task_id, job) in &share_gone {
                self.tasks.retain(|task| task.id != *task_id);
                if let Some(job) = job {
                    hub.forget(*job);
                }
            }
            let shown: Vec<u64> = self.tasks.iter().map(|task| task.id).collect();
            self.selection.retain(&shown);
            settled = true;
        }
        self.record_stats(&done_ids, &failed_ids);
        if failed {
            self.play_event_sound(mdm_core::settings::SoundEvent::Failed);
        }
        if completed {
            self.all_done_pending = true;
            self.play_event_sound(mdm_core::settings::SoundEvent::Done);
            self.notify_done(&done_ids, window, cx);
        }
        if settled {
            self.persist();
        }
        if changed {
            cx.notify();
        }
    }

    /// Open the right-hand properties panel on a torrent's 文件列表 tab, as
    /// clicking Thunder's "(共 N 个文件)" link does.
    pub(crate) fn open_torrent_panel(
        &mut self,
        task_id: u64,
        job: u64,
        cx: &mut Context<Self>,
    ) {
        self.selection.set(task_id);
        self.detail_panel = Some(task_id);
        self.torrent_details.panel_tab = PanelTab::Files;
        self.torrent_details.info_tab = InfoTab::Peers;
        self.torrent_details.task_id = (job != 0).then_some(job);
        self.torrent_details.picked.clear();
        self.torrent_details.anchor = None;
        if job != 0
            && let Some(hub) = &self.torrent
        {
            self.torrent_details.swarm = hub.swarm(job).unwrap_or_default();
        }
        cx.notify();
    }

    /// 任务详情 from the row menu: open the panel on 属性详情 for that task.
    pub(crate) fn open_task_details(&mut self, task_id: u64, cx: &mut Context<Self>) {
        let job = self
            .tasks
            .iter()
            .find(|task| task.id == task_id)
            .and_then(|task| task.torrent_id);
        self.selection.set(task_id);
        self.detail_panel = Some(task_id);
        self.torrent_details.panel_tab = PanelTab::Details;
        self.torrent_details.info_tab = InfoTab::Peers;
        self.torrent_details.task_id = job;
        self.torrent_details.picked.clear();
        self.torrent_details.anchor = None;
        self.torrent_details.swarm = match (job, &self.torrent) {
            (Some(job), Some(hub)) => hub.swarm(job).unwrap_or_default(),
            _ => mdm_core::torrent::Swarm::default(),
        };
        cx.notify();
    }

    /// Close the properties panel; the row the user selected stays selected,
    /// as Thunder leaves it.
    pub(crate) fn close_torrent_panel(&mut self, cx: &mut Context<Self>) {
        self.detail_panel = None;
        self.torrent_details.panel_tab = PanelTab::Details;
        self.torrent_details.task_id = None;
        self.torrent_details.swarm = mdm_core::torrent::Swarm::default();
        self.torrent_details.picked.clear();
        self.torrent_details.anchor = None;
        cx.notify();
    }

    /// The task the right-hand panel describes (opened by 任务详情 or the
    /// torrent file-count link), not simply the selected row.
    fn panel_task(&self) -> Option<&Task> {
        let id = self.detail_panel?;
        let visible = self.visible();
        visible
            .iter()
            .find(|ix| self.tasks[**ix].id == id)
            .map(|ix| &self.tasks[*ix])
    }

    /// The right-hand slide-out properties panel (属性详情 / 文件列表), with
    /// the dim veil Thunder lays over the list while it is open.
    fn torrent_panel_overlay(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(task) = self.panel_task() else {
            return div().into_any_element();
        };
        let is_torrent = task.torrent_id.is_some() || task.torrent_hash.is_some();
        let has_files = is_torrent || task.is_video_group();
        let active_tab = if has_files {
            self.torrent_details.panel_tab
        } else {
            PanelTab::Details
        };
        let close_shell = cx.entity();
        let panel_shell = cx.entity();
        let scrim = div()
            .absolute()
            .inset_0()
            .bg(t.panel_scrim)
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                close_shell.update(cx, |shell, cx| shell.close_torrent_panel(cx));
            });
        let header = h_flex()
            .w_full()
            .flex_shrink_0()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(16.))
            .gap(px(14.))
            .items_center()
            .child(
                img(list::icon_for(task))
                    .w(px(34.))
                    .h(px(34.))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rems(0.875))
                    .font_semibold()
                    .text_color(t.text_primary)
                    .whitespace_normal()
                    .line_clamp(2)
                    .child(task.name.clone()),
            );
        let tabs = self.panel_tabs(t, task, has_files, active_tab, cx);
        let content = match active_tab {
            PanelTab::Files => {
                if is_torrent {
                    self.panel_files_tab(t, task, cx)
                } else {
                    self.panel_video_files_tab(t, task, cx)
                }
            }
            PanelTab::Details => self.panel_details_tab(t, task, is_torrent, panel_shell, cx),
        };
        let scroll_id = if active_tab == PanelTab::Files {
            "panel-scroll-files"
        } else {
            "panel-scroll-details"
        };
        let body = div()
            .id(gpui_kit::SharedString::from(scroll_id))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                div()
                    .w_full()
                    .px(px(24.))
                    .pt(px(18.))
                    .pb(px(24.))
                    .child(content),
            );
        let panel = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(0.))
            .w(px(440.))
            .flex()
            .flex_col()
            .bg(t.surface)
            .border_l_1()
            .border_color(t.border)
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(-6.),
                    px(0.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.45 } else { 0.12 }),
                )
                .blur_radius(px(24.))
                .spread_radius(px(0.)),
            ])
            .occlude()
            .child(header)
            .child(tabs)
            .child(body)
            .when(active_tab == PanelTab::Files && is_torrent, |this| {
                this.child(self.panel_files_footer(t, task, cx))
            })
            .with_animation(
                ("torrent-panel-slide", task.id),
                gpui_kit::Animation::new(std::time::Duration::from_millis(220))
                    .with_easing(gpui_kit::ease_out_quint()),
                |this, delta| this.right(px(-440. * (1.0 - delta))),
            );
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .child(scrim)
            .child(panel)
            .into_any_element()
    }

    /// Thunder's panel tabs, minus 评论: 文件列表(n) for torrents and grouped
    /// video tasks, and 属性详情 for every task. A task without a file list
    /// shows 属性详情 alone, centred.
    fn panel_tabs(
        &self,
        t: &Tokens,
        task: &Task,
        has_files: bool,
        active: PanelTab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shell = cx.entity();
        let mut row = h_flex()
            .w_full()
            .h(px(44.))
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(t.border);
        if has_files {
            let count = if task.is_video_group() {
                task.video_files.len()
            } else {
                let live = &self.torrent_details.swarm.files;
                if !live.is_empty() {
                    live.iter().filter(|file| file.chosen).count()
                } else {
                    task.torrent_files.as_ref().map(Vec::len).unwrap_or(0)
                }
            };
            let n = mdm_core::i18n::integer(count as u64);
            let label = fmt(tr("File list ({n})"), &[("n", &n)]);
            row = row.child(panel_tab_button(
                t,
                shell.clone(),
                format!("panel-tab-files-{}", task.id),
                label,
                active == PanelTab::Files,
                PanelTab::Files,
            ));
        }
        row = row.child(panel_tab_button(
            t,
            shell,
            format!("panel-tab-details-{}", task.id),
            tr("Details").to_owned(),
            active == PanelTab::Details,
            PanelTab::Details,
        ));
        row.into_any_element()
    }

    /// 属性详情: the old bottom strip's information in Thunder's vertical
    /// property-sheet layout (size, progress bar, detail rows, copy / view
    /// pills), followed for torrents by the seed rows and the 节点 / Tracker /
    /// 分块 diagnostics.
    fn panel_details_tab(
        &self,
        t: &Tokens,
        task: &Task,
        is_torrent: bool,
        shell: Entity<Shell>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = task
            .size
            .map(bytes)
            .unwrap_or_else(|| tr("size unknown").to_owned());
        let progress = task.progress().unwrap_or(0.0).clamp(0.0, 1.0);
        let pct = progress * 100.0;
        let active = task.status.is_active();
        let mut status = task
            .retry_text(std::time::Instant::now())
            .unwrap_or_else(|| super::widgets::status_look(t, task.status).0.to_owned());
        if active {
            status = match task.video_stage {
                Some(mdm_core::video::Stage::GettingVideo) => tr("Getting the video…").to_owned(),
                Some(mdm_core::video::Stage::Starting) => {
                    tr("Starting the video's download…").to_owned()
                }
                Some(mdm_core::video::Stage::Merging) => tr("Merging…").to_owned(),
                Some(mdm_core::video::Stage::Finishing) => tr("Finishing…").to_owned(),
                _ => status,
            };
        }
        let left = task
            .size
            .and_then(|size| eta(size.saturating_sub(task.done), task.rate))
            .unwrap_or_else(|| "—".to_owned());
        let connection_text = if active {
            format!("{} / {}", task.connections, task.connections_max)
        } else if let Some((now, max)) = task.connections_now(self.settings.connections()) {
            format!("{now} / {max}")
        } else {
            "—".to_string()
        };
        let created = if task.added == 0 {
            "—".to_owned()
        } else {
            absolute_time(task.added)
        };
        let mut body = v_flex().w_full().gap(px(10.));
        body = body.child(
            h_flex()
                .w_full()
                .min_h(px(30.))
                .items_center()
                .gap(px(8.))
                .child(panel_label(t, tr("Resource size")))
                .child(
                    div()
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child(size),
                ),
        );
        body = body.child(
            v_flex()
                .w_full()
                .gap(px(8.))
                .pt(px(2.))
                .pb(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(panel_caption(t, tr("Download progress")))
                        .child(
                            div()
                                .text_size(rems(0.8125))
                                .text_color(t.text_secondary)
                                .child(format!("{pct:.2}%")),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(t.track)
                        .child(
                            div()
                                .h(px(4.))
                                .rounded(px(2.))
                                .w(relative(progress))
                                .bg(t.accent),
                        ),
                ),
        );
        if let Some(error) = task.error.clone() {
            body = body.child(
                div()
                    .w_full()
                    .text_size(rems(0.8125))
                    .text_color(t.danger)
                    .child(error),
            );
        }
        body = body.child(panel_row(t, tr("Status"), status));
        body = body.child(panel_row(
            t,
            tr("Transfer rate"),
            if active {
                rate(task.rate)
            } else {
                "—".to_owned()
            },
        ));
        body = body.child(panel_row(t, tr("Time left"), left));
        body = body.child(panel_row(t, tr("Downloaded"), bytes(task.done)));
        body = body.child(panel_row(t, tr("Connection"), connection_text));
        if !is_torrent && !task.host.is_empty() {
            body = body.child(panel_row(t, tr("Server"), task.host.clone()));
        }
        if is_torrent {
            body = body.child(panel_row(
                t,
                tr("Upload speed"),
                if task.upload_rate > 0 {
                    rate(task.upload_rate)
                } else {
                    "—".to_owned()
                },
            ));
        }
        body = body.child(panel_row(
            t,
            tr("Category"),
            task.category.label().to_owned(),
        ));
        body = body.child(panel_row(t, tr("Created at"), created));

        let dir = task.dir.clone();
        let leaf = task
            .dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| task.dir.display().to_string());
        body = body.child(
            h_flex()
                .w_full()
                .min_h(px(34.))
                .items_center()
                .gap(px(8.))
                .child(panel_label(t, tr("Storage location")))
                .child(
                    Icon::new(IconName::Folder)
                        .with_size(px(18.))
                        .text_color(t.text_secondary),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child(leaf),
                )
                .child(
                    panel_pill(
                        gpui_kit::SharedString::from(format!("panel-view-{}", task.id)),
                        tr("View").to_owned(),
                        true,
                        t,
                    )
                    .on_click(move |_, _, _| {
                        open_with(&dir, false);
                    }),
                ),
        );

        if task.source.is_empty() {
            body = body.child(panel_row(t, tr("Download link"), "—".to_owned()));
        } else {
            let source = task.source.clone();
            let copy_source = task.source.clone();
            let copy_toast_shell = shell.clone();
            body = body.child(
                h_flex()
                    .w_full()
                    .min_h(px(34.))
                    .items_center()
                    .gap(px(8.))
                    .child(panel_label(t, tr("Download link")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.875))
                            .text_color(t.text_primary)
                            .child(source),
                    )
                    .child(
                        panel_pill(
                            gpui_kit::SharedString::from(format!("panel-copy-{}", task.id)),
                            tr("Copy").to_owned(),
                            true,
                            t,
                        )
                        .on_click(move |_, _window, cx| {
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                copy_source.clone(),
                            ));
                            copy_toast_shell.update(cx, |shell, cx| {
                                shell.show_toast(tr("Copied to the clipboard."), ToastKind::Success, cx)
                            });
                        }),
                    ),
            );
        }

        if task.status == Status::Done
            && let Some(time) = task.time_taken()
        {
            let average = task
                .average_rate()
                .map(|bps| rate(bps.round() as u64))
                .unwrap_or_else(|| "—".to_owned());
            body = body.child(panel_row(t, tr("Time taken"), time));
            body = body.child(panel_row(t, tr("Average speed"), average));
        }
        body = body.child(panel_row(
            t,
            tr("Resume capability"),
            if task.torrent_id.is_some() {
                tr("Yes").to_owned()
            } else {
                "—".to_owned()
            },
        ));

        let limit = if task.speed_limit > 0 {
            data(format!("{} MB/s", task.speed_limit / 1_000_000))
        } else {
            tr("Follow the global limit").to_owned()
        };
        body = body.child(
            v_flex()
                .w_full()
                .gap(px(8.))
                .pt(px(2.))
                .child(
                    div()
                        .text_size(rems(0.8125))
                        .text_color(t.text_secondary)
                        .child(fmt(
                            tr("Speed Limiter: {limit} per download"),
                            &[("limit", &limit)],
                        )),
                )
                .child(
                    h_flex().gap(px(6.)).children(
                        [0, 1_000_000, 5_000_000, 10_000_000]
                            .into_iter()
                            .map(|bytes| self.row_limit_choice(t, task.id, bytes, cx))
                            .collect::<Vec<_>>(),
                    ),
                ),
        );
        if !task.checksum.is_empty() {
            body = body.child(panel_row(
                t,
                tr("Checksum"),
                shorten(&task.checksum, 40),
            ));
        }
        if let Some(note) = task.extract.clone() {
            let color = if note.starts_with(tr("Couldn't extract")) {
                t.danger
            } else {
                t.success
            };
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(panel_label(t, tr("Extract")))
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(color)
                            .child(note),
                    ),
            );
        }

        if is_torrent {
            body = body.child(
                div()
                    .w_full()
                    .pt(px(8.))
                    .text_size(rems(0.875))
                    .font_semibold()
                    .text_color(t.text_primary)
                    .child(tr("Torrent details")),
            );
            for (label, value) in torrent_general_rows(task, &self.torrent_details, &self.settings) {
                body = body.child(panel_row(t, &label, value));
            }
            let info_tab = self.torrent_details.info_tab;
            let shell = cx.entity();
            let info_tabs = h_flex()
                .w_full()
                .gap(px(18.))
                .items_center()
                .pt(px(8.))
                .child(info_tab_button(
                    t,
                    shell.clone(),
                    "panel-info-peers".into(),
                    tr("Peers").to_owned(),
                    info_tab == InfoTab::Peers,
                    InfoTab::Peers,
                ))
                .child(info_tab_button(
                    t,
                    shell.clone(),
                    "panel-info-trackers".into(),
                    tr("Trackers").to_owned(),
                    info_tab == InfoTab::Trackers,
                    InfoTab::Trackers,
                ))
                .child(info_tab_button(
                    t,
                    shell,
                    "panel-info-pieces".into(),
                    tr("Pieces").to_owned(),
                    info_tab == InfoTab::Pieces,
                    InfoTab::Pieces,
                ));
            body = body.child(info_tabs);
            let sub = match info_tab {
                InfoTab::Peers => self.torrent_peers(t, cx),
                InfoTab::Trackers => self.torrent_trackers(t, cx),
                InfoTab::Pieces => torrent_pieces(t, &self.torrent_details),
            };
            body = body.child(div().w_full().pt(px(2.)).child(sub));
        }
        body.into_any_element()
    }

    /// The fixed footer of 文件列表, as in Thunder: a white outlined 全选 pill
    /// with a circle on the left and a solid blue 下载选中文件 pill on the right,
    /// sitting 24px in from each edge and 16px above the panel bottom.
    fn panel_files_footer(&self, t: &Tokens, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let files = &self.torrent_details.swarm.files;
        let all_chosen = !files.is_empty() && files.iter().all(|file| file.chosen);
        let any_files = !files.is_empty();
        let any_chosen = files.iter().any(|file| file.chosen);
        let row = task.id;
        let all_indices: Vec<usize> = files.iter().map(|file| file.index).collect();
        let check_border = t.border_strong;
        let left = h_flex()
            .id(gpui_kit::SharedString::from(format!("panel-select-all-{row}")))
            .role(Role::Button)
            .aria_label(tr("Select all"))
            .h(px(42.))
            .px(px(14.))
            .gap(px(8.))
            .items_center()
            .rounded(px(21.))
            .bg(t.surface)
            .border_1()
            .border_color(t.border)
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(0.),
                    px(2.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.35 } else { 0.05 }),
                )
                .blur_radius(px(6.))
                .spread_radius(px(0.)),
            ])
            .when(any_files, |this| {
                this.hover(move |s| s.bg(t.neutral_soft))
            })
            .child(
                div()
                    .w(px(18.))
                    .h(px(18.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(all_chosen, |this| {
                        this.bg(t.accent).child(
                            Icon::new(IconName::Check)
                                .with_size(px(12.))
                                .text_color(t.accent_fg),
                        )
                    })
                    .when(!all_chosen, |this| {
                        this.border_1().border_color(check_border)
                    }),
            )
            .child(
                div()
                    .text_size(rems(0.875))
                    .text_color(t.text_secondary)
                    .child(tr("Select all")),
            )
            .when(any_files, |this| {
                let all_chosen = all_chosen;
                this.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    if all_indices.is_empty() {
                        return;
                    }
                    // 全选 when everything is ticked clears the selection.
                    let next = if all_chosen {
                        Vec::new()
                    } else {
                        all_indices.clone()
                    };
                    this.apply_files_choice(row, next, cx);
                }))
            });
        let right = h_flex()
            .id(gpui_kit::SharedString::from(format!("panel-download-selected-{row}")))
            .role(Role::Button)
            .aria_label(tr("Download selected files"))
            .h(px(42.))
            .px(px(18.))
            .items_center()
            .justify_center()
            .rounded(px(21.))
            .bg(t.accent)
            .text_size(rems(0.875))
            .text_color(t.accent_fg)
            .when(!any_chosen, |this| this.opacity(0.45))
            .when(any_chosen, |this| {
                this.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    let chosen: Vec<usize> = this
                        .torrent_details
                        .swarm
                        .files
                        .iter()
                        .filter(|file| file.chosen)
                        .map(|file| file.index)
                        .collect();
                    if chosen.is_empty() {
                        return;
                    }
                    this.apply_files_choice(row, chosen, cx);
                    if let Some(at) = this.tasks.iter().position(|task| task.id == row)
                        && !this.tasks[at].status.is_active()
                    {
                        this.start_at(at, cx);
                    }
                    cx.notify();
                }))
            })
            .child(tr("Download selected files"));
        h_flex()
            .w_full()
            .h(px(74.))
            .flex_shrink_0()
            .px(px(24.))
            .items_center()
            .justify_between()
            .bg(t.surface)
            .child(left)
            .child(right)
            .into_any_element()
    }

    /// 文件列表 for a grouped video task: one Thunder-style row per video file
    /// the task downloads. Finished files can be opened; unfinished ones keep
    /// their 打开 pill disabled.
    fn panel_video_files_tab(
        &self,
        t: &Tokens,
        task: &Task,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if task.video_files.is_empty() {
            return v_flex()
                .w_full()
                .pt(px(60.))
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(rems(0.875))
                        .text_color(t.text_tertiary)
                        .child(tr("No files")),
                )
                .into_any_element();
        }
        let row = task.id;
        let mut list = v_flex().w_full();
        for (index, part) in task.video_files.iter().enumerate() {
            let icon = list::icon_for_name(&part.name).unwrap_or(paths::FIC_VIDEO);
            let size = part.size.map(bytes).unwrap_or_else(|| "—".to_owned());
            let pct = part
                .size
                .filter(|size| *size > 0)
                .map(|size| part.done as f64 / size as f64 * 100.0)
                .unwrap_or(0.0);
            let sub = format!(
                "{}/{} - {} {:.2}%",
                bytes(part.done),
                size,
                tr("Downloaded"),
                pct
            );
            let full_path = task.dir.join(&part.name);
            let can_open = part.status == Status::Done;
            let _ = cx;
            let open = panel_pill(
                gpui_kit::SharedString::from(format!("panel-video-open-{row}-{index}")),
                tr("Open").to_owned(),
                can_open,
                t,
            );
            let open = if can_open {
                open.on_click(move |_, _, _| {
                    open_with(&full_path, false);
                })
                .into_any_element()
            } else {
                open.into_any_element()
            };
            list = list.child(
                h_flex()
                    .id(ElementId::Name(
                        format!("panel-video-file-row-{row}-{index}").into(),
                    ))
                    .w_full()
                    .h(px(62.))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .items_center()
                    .child(img(icon).w(px(32.)).h(px(32.)).flex_shrink_0())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(t.text_primary)
                                    .truncate()
                                    .child(part.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(rems(0.75))
                                    .text_color(if part.status == Status::Failed {
                                        t.danger
                                    } else {
                                        t.text_secondary
                                    })
                                    .truncate()
                                    .child(if let Some(error) = &part.error {
                                        error.clone()
                                    } else {
                                        sub
                                    }),
                            ),
                    )
                    .child(open),
            );
        }
        list.into_any_element()
    }

    /// 文件列表: Thunder's 62px file rows with circle tick, file-kind icon,
    /// name, done/size percentage and 打开 pill. Clicking a circle ticks or
    /// unticks the file; right-click sets priorities or renames as before.
    fn panel_files_tab(&self, t: &Tokens, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let files = self.torrent_details.swarm.files.clone();
        if files.is_empty() {
            return v_flex()
                .w_full()
                .pt(px(60.))
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(rems(0.875))
                        .text_color(t.text_tertiary)
                        .child(tr("No files")),
                )
                .into_any_element();
        }
        let row = task.id;
        let job = task.torrent_id.unwrap_or(0);
        let multiple = files.len() > 1;
        let levels = task.torrent_priorities.clone();
        let picked = self.torrent_details.picked.clone();
        let shell = cx.entity();
        let mut list = v_flex().w_full();
        for file in &files {
            let index = file.index;
            let chosen = file.chosen;
            let path = file.path.clone();
            let normalized = path.replace('\\', "/");
            let pct = if file.size > 0 {
                file.done as f64 / file.size as f64 * 100.0
            } else {
                0.0
            };
            let icon = list::icon_for_name(&path).unwrap_or(paths::FIC_UNKNOWN);
            let sub = format!(
                "{}/{} - {} {:.2}%",
                bytes(file.done),
                bytes(file.size),
                tr("Downloaded"),
                pct
            );
            let full_path = task.dir.join(&path);
            let can_open = file.size > 0 && file.done >= file.size;
            let leaf_depth = normalized.split('/').count().saturating_sub(1);
            let old_name = normalized.rsplit('/').next().unwrap_or(&normalized).to_owned();
            let files_for_menu = files.clone();
            let levels_owned = levels.clone();
            let picked_owned = picked.clone();
            let menu_shell = shell.clone();
            let item_id = ElementId::Name(format!("panel-file-row-{row}-{index}").into());
            list = list.child(
                h_flex()
                    .id(item_id)
                    .w_full()
                    .h(px(62.))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .items_center()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                            if !this.torrent_details.picked.contains(&index) {
                                this.torrent_details.picked = vec![index];
                                this.torrent_details.anchor = Some(index);
                                cx.notify();
                            }
                            use mdm_core::torrent::FilePriority;
                            let menu_targets = if picked_owned.contains(&index) {
                                picked_owned.clone()
                            } else {
                                vec![index]
                            };
                            let mut rows: Vec<ContextMenuRow> = Vec::new();
                            for each in FilePriority::ALL {
                                let all_same = menu_targets.iter().all(|target| {
                                    let chosen = files_for_menu
                                        .iter()
                                        .find(|file| file.index == *target)
                                        .is_some_and(|file| file.chosen);
                                    if each == FilePriority::Skip {
                                        !chosen
                                    } else {
                                        chosen
                                            && mdm_core::torrent::level_at(&levels_owned, *target)
                                                == each
                                    }
                                });
                                let update_shell = menu_shell.clone();
                                let targets = menu_targets.clone();
                                rows.push(ContextMenuRow::Item(
                                    ContextMenuItem::new(
                                        priority_label(each),
                                        move |_, _, app| {
                                            let update_shell = update_shell.clone();
                                            let targets = targets.clone();
                                            app.update_entity(&update_shell, |shell, cx| {
                                                shell.set_files_priority(
                                                    row, job, &targets, each, cx,
                                                )
                                            });
                                        },
                                    )
                                    .checked(all_same),
                                ));
                            }
                            if multiple && menu_targets.len() == 1 {
                                let rename_shell = menu_shell.clone();
                                let old = old_name.clone();
                                rows.push(ContextMenuRow::Separator);
                                rows.push(ContextMenuRow::Item(ContextMenuItem::new(
                                    tr("Rename..."),
                                    move |_, window, app| {
                                        let rename_shell = rename_shell.clone();
                                        let old = old.clone();
                                        let _ = rename_shell.update(app, |shell, cx| {
                                            shell.open_rename_torrent_file(
                                                job,
                                                index,
                                                leaf_depth,
                                                &old,
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )));
                            }
                            this.open_context_menu(event.position, rows, cx);
                        }),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(
                                format!("panel-file-toggle-{row}-{index}").into(),
                            ))
                            .role(Role::Button)
                            .aria_label(path.clone())
                            .w(px(18.))
                            .h(px(18.))
                            .flex_shrink_0()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(chosen, |this| {
                                this.bg(t.accent).child(
                                    Icon::new(IconName::Check)
                                        .with_size(px(12.))
                                        .text_color(t.accent_fg),
                                )
                            })
                            .when(!chosen, |this| {
                                this.border_1().border_color(t.border_strong)
                            })
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _window, cx| {
                                    this.toggle_panel_file(row, index, cx);
                                },
                            )),
                    )
                    .child(img(icon).w(px(32.)).h(px(32.)).flex_shrink_0())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(t.text_primary)
                                    .truncate()
                                    .child(path),
                            )
                            .child(
                                div()
                                    .text_size(rems(0.75))
                                    .text_color(t.text_secondary)
                                    .truncate()
                                    .child(sub),
                            ),
                    )
                    .child({
                        let open = panel_pill(
                            gpui_kit::SharedString::from(format!(
                                "panel-open-{row}-{index}"
                            )),
                            tr("Open").to_owned(),
                            can_open,
                            t,
                        );
                        if can_open {
                            open.on_click(move |_, _, _| {
                                open_with(&full_path, false);
                            })
                            .into_any_element()
                        } else {
                            open.into_any_element()
                        }
                    }),
            );
        }
        list.into_any_element()
    }

    /// Tick or untick one file from the panel's 文件列表 tab; unlike the old
    /// checkbox, unticking the last file is allowed (全选 toggles to 全不选).
    fn toggle_panel_file(&mut self, row: u64, index: usize, cx: &mut Context<Self>) {
        let files = &self.torrent_details.swarm.files;
        let Some(file) = files.iter().find(|file| file.index == index) else {
            return;
        };
        let chosen = file.chosen;
        let mut next: Vec<usize> = files
            .iter()
            .filter(|file| file.chosen)
            .map(|file| file.index)
            .collect();
        if chosen {
            next.retain(|each| *each != index);
        } else if !next.contains(&index) {
            next.push(index);
        }
        self.torrent_details.picked = vec![index];
        self.torrent_details.anchor = Some(index);
        self.apply_files_choice(row, next, cx);
    }

    /// The failed downloads whose wait to start again by themselves is over
    /// start (#2694); the others keep counting down in their status.
    pub(crate) fn retry_due(&mut self, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let due: Vec<u64> = self
            .tasks
            .iter()
            .filter(|task| task.retry.is_some_and(|retry| retry.at <= now))
            .map(|task| task.id)
            .collect();
        if due.is_empty() {
            if self.tasks.iter().any(|task| task.retry.is_some()) {
                // The status counts its seconds down.
                cx.notify();
            }
            return;
        }
        for id in due {
            let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
                continue;
            };
            if let Some(task) = self.tasks.get_mut(at) {
                task.retry = None;
            }
            self.start_at(at, cx);
        }
        self.persist();
        cx.notify();
    }

    /// Count only the time a download was really moving bytes, as upstream's
    /// Download duration column does. Paused and queued time is not counted.
    pub(crate) fn tick_durations(&mut self) {
        let now = std::time::Instant::now();
        let mut finished = false;
        for task in &mut self.tasks {
            if task.status.is_active() {
                if let Some(since) = self.active_since.get(&task.id) {
                    task.active_ms += u64::try_from(since.elapsed().as_millis()).unwrap_or(0);
                }
                // A download begun before the time was kept (#2433), resumed
                // now, had data and no time: it stays untimed rather than
                // show this run's time over all its bytes.
                if task.done == 0 || task.active_ms > 0 {
                    self.active_since.insert(task.id, now);
                } else {
                    self.active_since.remove(&task.id);
                }
            } else if self.active_since.remove(&task.id).is_some() {
                finished = true;
            }
        }
        if finished {
            self.persist();
        }
    }

    /// Takes each running download's state and puts it in its row.
    pub(crate) fn poll_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.jobs().is_empty() {
            return;
        }
        let updates: Vec<Task> = self.jobs().iter_mut().map(|job| job.poll()).collect();
        let mut changed = false;
        // A status is worth a write to disk; a byte count is not — that is 8
        // times a second while a download runs.
        let mut settled = false;
        let mut failed_later = false;
        let mut done_later = false;
        let mut done_ids: Vec<u64> = Vec::new();
        let mut failed_ids: Vec<u64> = Vec::new();
        let mut to_extract: Vec<(u64, std::path::PathBuf)> = Vec::new();
        for update in updates {
            match self.tasks.iter_mut().find(|task| task.id == update.id) {
                Some(slot) => {
                    if slot.done != update.done
                        || slot.status != update.status
                        || slot.size != update.size
                    {
                        changed = true;
                    }
                    // A fresh snapshot replaces the row, but the cap the user
                    // set on this one belongs to the row, not to the engine.
                    let own_limit = slot.speed_limit;
                    let own_checksum = slot.checksum.clone();
                    let own_extract = slot.extract.clone();
                    let own_priority = slot.priority;
                    let own_active_ms = slot.active_ms;
                    let was = slot.status;
                    let own_replace_file = slot.replace_file.clone();
                    let own_retry = slot.retry;
                    let own_retried = slot.retried;
                    // What the snapshot doesn't carry: the browser's request
                    // context, its own settings and the fresh-address wait.
                    let own_cookies = slot.cookies.clone();
                    let own_referer = slot.referer.clone();
                    let own_final_url = slot.final_url.clone();
                    let own_post = slot.post.clone();
                    let own_private = slot.private;
                    let own_proxy = slot.proxy.clone();
                    let own_proxy_pac = slot.proxy_pac.clone();
                    let own_user_agent = slot.user_agent.clone();
                    let own_headers = slot.headers.clone();
                    let own_connections = slot.own_connections;
                    let own = slot.own.clone();
                    let own_waits = slot.waits_for_address;
                    let own_added = slot.added;
                    let own_speed_limit = own_limit;
                    *slot = update;
                    slot.speed_limit = own_speed_limit;
                    slot.checksum = own_checksum;
                    slot.extract = own_extract;
                    slot.priority = own_priority;
                    slot.active_ms = own_active_ms;
                    slot.retry = own_retry;
                    slot.retried = own_retried;
                    slot.cookies = own_cookies;
                    slot.referer = own_referer;
                    slot.final_url = own_final_url;
                    slot.post = own_post;
                    slot.private = own_private;
                    slot.proxy = own_proxy;
                    slot.proxy_pac = own_proxy_pac;
                    slot.user_agent = own_user_agent;
                    slot.headers = own_headers;
                    slot.own_connections = own_connections;
                    slot.own = own;
                    slot.added = own_added;
                    // The file a Redownload replaces stays remembered until it
                    // completes (or the engine saved the new copy beside it).
                    slot.replace_file = if slot.status == Status::Done {
                        None
                    } else {
                        own_replace_file
                    };
                    // A dead address of a site whose links expire waits for a
                    // fresh one on its own (#1744); a running row no longer
                    // waits.
                    let failed_now = slot.status == Status::Failed && was != Status::Failed;
                    let expiring = url::Url::parse(&slot.source)
                        .ok()
                        .is_some_and(|u| mdm_core::freshlink::expiring_site(&u));
                    if slot.status.is_active() || slot.status == Status::Done {
                        slot.waits_for_address = false;
                    } else if failed_now {
                        slot.waits_for_address = slot.waits_for_address && !own_private && expiring;
                    } else {
                        slot.waits_for_address = own_waits;
                    }
                    // A download that just failed for a reason that may pass
                    // starts again by itself, as often as Options → Connection
                    // allows (#2694).
                    if slot.status == Status::Failed && was != Status::Failed {
                        slot.retry = mdm_core::task::plan_retry(
                            self.settings.retry_failed,
                            slot.retried,
                            slot.transient,
                            slot.retry_after,
                            std::time::Instant::now(),
                        );
                        match slot.retry {
                            Some(retry) => slot.retried = retry.try_no,
                            None => slot.retried = 0,
                        }
                    } else if slot.status == Status::Done {
                        slot.retried = 0;
                    }
                    if slot.status != was {
                        settled = true;
                        // A failure that is tried again says nothing yet; the
                        // sound is for one that failed for good.
                        if slot.status == Status::Failed && slot.retry.is_none() {
                            failed_later = true;
                            failed_ids.push(slot.id);
                        }
                        if slot.status == Status::Done {
                            done_later = true;
                            done_ids.push(slot.id);
                            if self.settings.auto_extract
                                && mdm_core::extract::kind(&slot.path()).is_some()
                            {
                                to_extract.push((slot.id, slot.path()));
                            }
                        }
                    }
                }
                None => {
                    self.tasks.insert(0, update);
                    // Its first look already failed: it may still be tried
                    // again by itself (#2694).
                    if let Some(slot) = self.tasks.first_mut()
                        && slot.status == Status::Failed
                    {
                        slot.retry = mdm_core::task::plan_retry(
                            self.settings.retry_failed,
                            0,
                            slot.transient,
                            slot.retry_after,
                            std::time::Instant::now(),
                        );
                        slot.retried = slot.retry.map_or(0, |retry| retry.try_no);
                    }
                    changed = true;
                }
            }
        }
        self.record_stats(&done_ids, &failed_ids);
        // Sounds play once the rows are no longer borrowed.
        if failed_later {
            self.play_event_sound(mdm_core::settings::SoundEvent::Failed);
        }
        if done_later {
            self.all_done_pending = true;
            self.play_event_sound(mdm_core::settings::SoundEvent::Done);
            self.notify_done(&done_ids, window, cx);
        }
        // A job that is over gives its slot to whatever waits behind it.
        let finished = self.jobs().iter().any(|job| job.is_over());
        if finished {
            self.jobs().retain(|job| !job.is_over());
        }
        if settled {
            self.persist();
        }
        if changed {
            cx.notify();
        }
        if finished {
            self.pump(cx);
        }

        if !to_extract.is_empty() {
            // Options → Downloads → "Exit MDM when all downloads finish" waits
            // while an archive is still being unpacked or tested (#2487).
            self.extracts_running += to_extract.len();
            let keep = self.settings.keep_archive;
            let options = mdm_core::extract::Options {
                into: mdm_core::extract::Into::from_setting(self.settings.extract_subfolder),
                tool: {
                    let chosen = self.settings.seven_zip_path.trim();
                    (!chosen.is_empty()).then(|| std::path::PathBuf::from(chosen))
                },
                passwords: self
                    .settings
                    .archive_passwords
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect(),
            };
            // Options → Archives asks for the archive to be read back once it
            // was unpacked, up to the size given there.
            let test = self.settings.test_archives;
            let limit = u64::from(self.settings.test_archives_gb) * 1_000_000_000;
            cx.spawn(async move |this, cx| {
                for (id, path) in to_extract {
                    let to_unpack = path.clone();
                    let options = options.clone();
                    let outcome = cx
                        .background_executor()
                        .spawn(async move {
                            let dir = mdm_core::extract::unpack(&to_unpack, &options)?;
                            let size = std::fs::metadata(&to_unpack).map(|m| m.len()).unwrap_or(0);
                            let fault = if test && size <= limit {
                                mdm_core::extract::verify(&to_unpack, options.tool.as_deref()).err()
                            } else {
                                None
                            };
                            // Options → Archives → "Keep the archive file":
                            // with it off the archive goes to the Trash once
                            // it is unpacked (#2946), never deleted for good.
                            if !keep {
                                let _ = trash(&to_unpack);
                            }
                            Ok::<_, String>((dir, fault))
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        shell.extracts_running = shell.extracts_running.saturating_sub(1);
                        if let Some(task) = shell.tasks.iter_mut().find(|task| task.id == id) {
                            match outcome {
                                Ok((dir, fault)) => {
                                    task.extract = Some(match fault {
                                        Some(why) => fmt(
                                            tr("Couldn't test {name}: {why}"),
                                            &[("name", &data(&task.name)), ("why", &data(why))],
                                        ),
                                        None => fmt(
                                            tr("Extracted to {folder}"),
                                            &[("folder", &data(dir.display()))],
                                        ),
                                    });
                                }
                                Err(why) => {
                                    task.extract = Some(fmt(
                                        tr("Couldn't extract {name}: {why}"),
                                        &[
                                            ("name", &i18n::isolate(&path.to_string_lossy())),
                                            ("why", &data(why)),
                                        ],
                                    ));
                                }
                            }
                            shell.persist();
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
    }
    /// 全部开始: start every stopped or failed download the current view shows.
    pub(crate) fn start_all_visible(&mut self, cx: &mut Context<Self>) {
        for ix in self.visible() {
            if let Some(task) = self.tasks.get(ix)
                && (matches!(task.status, Status::Paused | Status::Failed)
                    || (task.status == Status::Queued && task.manual_queue))
            {
                self.start_at(ix, cx);
            }
        }
        self.persist();
        cx.notify();
    }
    /// 全部暂停: stop every running or queued download the current view shows.
    pub(crate) fn pause_all_visible(&mut self, cx: &mut Context<Self>) {
        for ix in self.visible() {
            if let Some(task) = self.tasks.get(ix)
                && (task.status.is_active() || task.status == Status::Queued)
            {
                self.stop_at(ix, cx);
            }
        }
        self.persist();
        cx.notify();
    }
    /// The Thunder-style downloads page: top tabs (正在下载 / 已完成 / 回收站),
    /// the action bar, the three column labels, the 66px rows and the status line.
    pub(crate) fn downloads(
        &self,
        t: &Tokens,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let visible = self.visible();
        let tabs = self.download_tabs(t, cx);
        let bounds = window.bounds().size;
        let toolbar = self.download_toolbar(t, cx);
        let sort_menu = if self.sort_menu_open
            && !matches!(view, View::Done)
            && !self.visible().is_empty()
        {
            Some(self.sort_menu(t, window, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let plus_menu = if self.plus_menu_open {
            Some(self.plus_menu_view(t, window, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let has_done = self
            .tasks
            .iter()
            .any(|task| !task.trashed && task.status == Status::Done);
        let filter_menu = if self.done_filter_open && matches!(view, View::Done) && has_done {
            Some(self.done_filter_menu(t, window, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let hover_tip = self
            .hover_tip
            .as_ref()
            .map(|tip| gpui_kit_modern::components::tooltip::tooltip_overlay(tip, t, bounds.width));
        let row_menu = if self.row_menu.is_some() {
            Some(self.row_menu_view(t, window, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let status_header = if matches!(view, View::Trash) {
            tr("Time")
        } else {
            tr("Status")
        };
        let (size_col_w, status_col_w) = list::column_widths(&view);
        let panel = if self.panel_task().is_some() {
            Some(self.torrent_panel_overlay(t, cx))
        } else {
            None
        };
        let tools = self.bottom_tools(t, cx);
        let speed_menu = if self.speed_menu_open {
            Some(self.speed_menu(t, window, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let schedule_popover = if self.schedule_popover_open {
            Some(self.schedule_popover(t, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let on_key = cx.listener(Self::on_key);
        let list = list::element(
            cx.entity(),
            visible,
            *t,
            view,
            self.dark,
            self.list_scroll.clone(),
        );
        let marquee = list::marquee_canvas(cx.entity(), self.list_bounds.clone());
        v_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas)
            .child(tabs)
            .child(toolbar)
            .child(
                // The toolbar row's bottom border (全部开始 / 全部暂停 / 排序);
                // like the header rule it stops short of the window edges.
                div()
                    .w_full()
                    .flex_shrink_0()
                    .pl(layout::LIST_INSET_L)
                    .pr(layout::LIST_INSET_R)
                    .child(div().w_full().h(px(1.)).bg(t.border)),
            )
            .child(
                // Column labels: 名称 sits over the icon column, 大小 and 状态 line
                // up with the row lanes because both flex over the same span.
                div()
                    .w_full()
                    .flex_shrink_0()
                    .pl(layout::LIST_INSET_L)
                    .pr(layout::LIST_INSET_R)
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(42.))
                            .items_center()
                            .pl(layout::LIST_PAD_L)
                            .border_b_1()
                            .border_color(t.border)
                            .text_size(rems(0.8125))
                            .text_color(t.text_tertiary)
                            .child(div().flex_1().child(tr("Name")))
                            .child(
                                div()
                                    .w(size_col_w)
                                    .flex_shrink_0()
                                    .child(tr("Size")),
                            )
                            .child(
                                div()
                                    .w(status_col_w)
                                    .flex_shrink_0()
                                    .child(status_header),
                            ),
                    ),
            )
            .child({
                let blank_shell = cx.entity();
                v_flex()
                    .id("download-list-area")
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .w_full()
                    .track_focus(&self.focus)
                    .on_key_down(on_key)
                    .on_mouse_down(
                        MouseButton::Right,
                        move |event: &MouseDownEvent, window, cx| {
                            let position = event.position;
                            blank_shell
                                .update(cx, |shell, cx| shell.open_list_menu(position, window, cx));
                        },
                    )
                    .child(list)
                    .child(div().absolute().inset_0().child(marquee))
            })
            .child(tools)
            .when_some(sort_menu, |this, menu| this.child(menu))
            .when_some(plus_menu, |this, menu| this.child(menu))
            .when_some(filter_menu, |this, menu| this.child(menu))
            .when_some(hover_tip, |this, tip| this.child(tip))
            .when_some(speed_menu, |this, menu| this.child(menu))
            .when_some(schedule_popover, |this, popover| this.child(popover))
            .when_some(row_menu, |this, menu| this.child(menu))
            .when_some(panel, |this, panel| this.child(panel))
    }
    /// The tab strip: 正在下载 / 已完成 / 回收站 with their counts, then the
    /// search toggle and the blue "+" button, as Thunder's main window has them.
    /// 正在下载 holds everything not yet finished, errors included.
    fn download_tabs(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.view() {
            View::Done => 1,
            View::Trash => 2,
            View::Unfinished | View::All | View::Failed | View::Category(_) | View::Custom(_) => 0,
        };
        let views = [
            (View::Unfinished, tr("Downloading")),
            (View::Done, tr("Finished")),
            (View::Trash, tr("Recycle bin")),
        ];
        let entity = cx.entity();
        let tabs = views
            .into_iter()
            .enumerate()
            .map(move |(ix, (view, label))| {
                let count = match &view {
                    View::Unfinished => self.count(|s| s != Status::Done),
                    View::Done => self.count(|s| s == Status::Done),
                    View::Trash => self.trash_count().to_string(),
                    View::Failed => self.count(|s| s == Status::Failed),
                    View::All => self.tasks.len().to_string(),
                    View::Category(_) | View::Custom(_) => String::new(),
                };
                let active = ix == current;
                let target = entity.clone();
                let route = Route::Downloads(view.clone());
                h_flex()
                    .id(gpui_kit::SharedString::from(format!(
                        "download-tab-{}",
                        view.key()
                    )))
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(rems(1.25))
                    .when(active, |this| this.font_semibold())
                    .text_color(if active {
                        t.text_primary
                    } else {
                        t.text_tertiary
                    })
                    .hover(move |s| s.text_color(t.text_primary))
                    .on_click(move |_, _, cx| {
                        let route = route.clone();
                        target.update(cx, |shell, cx| shell.go(route, cx));
                    })
                    .child(label)
                    .when(count != "0" && !count.is_empty(), |this| {
                        this.child(
                            div()
                                .h(px(18.))
                                .px(px(6.))
                                .flex()
                                .items_center()
                                .rounded(px(4.))
                                .bg(t.badge_bg)
                                .text_size(rems(0.6875))
                                .text_color(t.text_secondary)
                                .child(count),
                        )
                    })
            });
        let search_shell = cx.entity();
        let plus_shell = cx.entity();
        let plus_bounds = self.plus_button_bounds.clone();
        h_flex()
            .w_full()
            .pt(px(46.))
            .pb(px(16.))
            .pl(layout::CONTENT_PAD_X)
            .pr(layout::CONTENT_PAD_R)
            .items_center()
            .child(h_flex().items_center().gap(px(36.)).children(tabs))
            .child(div().flex_1())
            .child(
                div()
                    .id("thunder-search")
                    .w(px(40.))
                    .h(px(40.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.menu_hover))
                    .on_click(move |_, window, cx| {
                        search_shell.update(cx, |shell, cx| shell.open_search(window, cx));
                    })
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(20.))
                            .text_color(t.text_label),
                    ),
            )
            .child(
                anchored_trigger(
                    plus_bounds,
                    div()
                        .id("thunder-new-task")
                        .w(px(40.))
                        .h(px(40.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(t.accent)
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.accent_hover))
                        .on_click(move |_, _window, cx| {
                            plus_shell.update(cx, |shell, cx| {
                                shell.plus_menu_open = !shell.plus_menu_open;
                                shell.sort_menu_open = false;
                                shell.done_filter_open = false;
                                shell.row_menu = None;
                                cx.notify();
                            });
                        })
                        .child(
                            Icon::new(IconName::Plus)
                                .with_size(px(22.))
                                .text_color(t.accent_fg),
                        ),
                )
                .ml(px(6.)),
            )
            .into_any_element()
    }
    /// The group heading (total speed while downloading, 已暂停 when nothing is
    /// moving) and the action pills above the column labels. Each tab has its
    /// own set, as Thunder does: 正在下载 has 全部开始 / 全部暂停 / 按时间排序;

    /// 已完成 has 全部 (funnel filter) / 清除失效任务; 回收站 has 清空回收站 /
    /// 按时间排序.
    fn download_toolbar(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let view = self.view();
        let is_unfinished = matches!(view, View::Unfinished);
        let is_done = matches!(view, View::Done);
        let is_trash = matches!(view, View::Trash);
        let show_pills = !is_done && !is_trash;
        let visible = self.visible();
        let has_rows = !visible.is_empty();
        let has_idle = visible.iter().any(|ix| {
            self.tasks.get(*ix).is_some_and(|task| {
                !task.trashed
                    && (matches!(task.status, Status::Paused | Status::Failed)
                        || (task.status == Status::Queued && task.manual_queue))
            })
        });
        let has_active = visible.iter().any(|ix| {
            self.tasks.get(*ix).is_some_and(|task| {
                !task.trashed
                    && (task.status.is_active()
                        || (task.status == Status::Queued && !task.manual_queue))
            })
        });
        // 已完成 keeps its filter usable even when a filter shows nothing, as
        // long as the tab has completed rows to filter; 清除失效任务 needs at
        // least one finished row whose file is gone; 回收站 needs rows to clear.
        let has_done = self
            .tasks
            .iter()
            .any(|task| !task.trashed && task.status == Status::Done);
        let has_invalid = !self.missing_rows().is_empty();
        let has_trash = self.trash_count() > 0;
        let heading: Option<AnyElement> = if is_unfinished {
            unfinished_heading(
                self.total_rate(),
                self.tasks
                    .iter()
                    .any(|task| !task.trashed && task.status != Status::Done),
            )
            .map(|text| {
                div()
                    // Thunder's 已暂停 / transfer-rate heading is the same
                    // size as the 正在下载 tab label (17px glyphs at 2x).
                    .text_size(rems(1.25))
                    .font_semibold()
                    .text_color(t.text_label)
                    .child(text)
                    .into_any_element()
            })
        } else if !is_done && !is_trash {
            Some(
                div()
                    .text_size(rems(1.25))
                    .font_semibold()
                    .text_color(t.text_label)
                    .child(view.label())
                    .into_any_element(),
            )
        } else {
            None
        };
        let sort_label = match self.sort {
            SortKey::Status => tr("Sort by status"),
            SortKey::Name => tr("Sort by name"),
            SortKey::Size => tr("Sort by size"),
            _ => tr("Sort by time"),
        };
        let start_shell = cx.entity();
        let pause_shell = cx.entity();
        let sort_shell = cx.entity();
        let sort_bounds_pills = self.sort_button_bounds.clone();
        let sort_bounds_trash = self.sort_button_bounds.clone();
        let done_filter_bounds = self.done_filter_button_bounds.clone();
        let filter_shell = cx.entity();
        let clear_shell = cx.entity();
        let empty_shell = cx.entity();
        let trash_sort_shell = cx.entity();
        h_flex()
            .w_full()
            .h(px(46.))
            .pl(layout::CONTENT_PAD_X)
            .pr(layout::CONTENT_PAD_R)
            .items_center()
            .when_some(heading, |this, heading| this.child(heading))
            .child(div().flex_1())
            .when(show_pills, |this| {
                this.child(
                    pill_button(
                        "download-start-all",
                        IconName::Play,
                        tr("Start all"),
                        has_idle,
                        t,
                    )
                    .when(has_idle, move |this| {
                        this.on_click(move |_, _, cx| {
                            start_shell.update(cx, |shell, cx| shell.start_all_visible(cx));
                        })
                    }),
                )
                .child(
                    pill_button(
                        "download-pause-all",
                        IconName::Pause,
                        tr("Pause all"),
                        has_active,
                        t,
                    )
                    .when(has_active, move |this| {
                        this.on_click(move |_, _, cx| {
                            pause_shell.update(cx, |shell, cx| shell.pause_all_visible(cx));
                        })
                    }),
                )
                .child(
                    anchored_trigger(
                        sort_bounds_pills,
                        pill_button("download-sort", IconName::ArrowUpDown, sort_label, has_rows, t)
                            .ml(px(0.))
                            .when(has_rows, move |this| {
                                this.on_click(move |_, _, cx| {
                                    sort_shell.update(cx, |shell, cx| {
                                        shell.sort_menu_open = !shell.sort_menu_open;
                                        cx.notify();
                                    });
                                })
                            }),
                    )
                    .ml(px(8.)),
                )
            })
            .when(is_done, |this| {
                this.child(
                    anchored_trigger(
                        done_filter_bounds,
                        pill_button(
                            "done-filter",
                            IconName::Funnel,
                            self.done_filter.label(),
                            has_done,
                            t,
                        )
                            .ml(px(0.))
                            .when(has_done, move |this| {
                                this.on_click(move |_, _, cx| {
                                    filter_shell.update(cx, |shell, cx| {
                                        shell.done_filter_open = !shell.done_filter_open;
                                        cx.notify();
                                    });
                                })
                            }),
                    )
                    .ml(px(8.)),
                )
                .child(
                    pill_button(
                        "done-clear-invalid",
                        IconName::BrushCleaning,
                        tr("Clear invalid tasks"),
                        has_invalid,
                        t,
                    )
                    .when(has_invalid, move |this| {
                        this.on_click(move |_, window, cx| {
                            clear_shell.update(cx, |shell, cx| {
                                shell.ask_delete_missing(window, cx)
                            });
                        })
                    }),
                )
            })
            .when(is_trash, |this| {
                this.child(
                    pill_danger_button(
                        "trash-empty",
                        IconName::Trash,
                        tr("Empty recycle bin"),
                        has_trash,
                        t,
                    )
                    .when(has_trash, move |this| {
                        this.on_click(move |_, window, cx| {
                            let opened = empty_shell.update(cx, |shell, cx| {
                                shell.confirm_empty_trash(window, cx)
                            });
                            if !opened {
                                empty_shell.update(cx, |shell, cx| {
                                    shell.show_toast(
                                        tr("The recycle bin is empty"),
                                        ToastKind::Failure,
                                        cx,
                                    )
                                });
                            }
                        })
                    }),
                )
                .child(
                    anchored_trigger(
                        sort_bounds_trash,
                        pill_button("trash-sort", IconName::ArrowUpDown, sort_label, has_rows, t)
                            .ml(px(0.))
                            .when(has_rows, move |this| {
                                this.on_click(move |_, _, cx| {
                                    trash_sort_shell.update(cx, |shell, cx| {
                                        shell.sort_menu_open = !shell.sort_menu_open;
                                        cx.notify();
                                    });
                                })
                            }),
                    )
                    .ml(px(8.)),
                )
            })
            .into_any_element()
    }
    /// Thunder's + dropdown: 添加链接 / 添加 BT / 批量添加任务, right-aligned
    /// to the + button, 6px under it (146px card, 32px rows, 24px icons).
    fn plus_menu_view(
        &self,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let t = *t;
        let items = [
            ("plus-add-link", IconName::Link, tr("Add link"), 0u8),
            ("plus-add-bt", IconName::Magnet, tr("Add BT"), 1u8),
            ("plus-add-batch", IconName::ListPlus, tr("Batch add tasks"), 2u8),
        ];
        let max_text_w = gpui_kit_modern::text::max_text_width(
            window,
            items.iter().map(|(_, _, label, _)| *label),
            px(14.),
            FontWeight::NORMAL,
        );
        // icon_menu_item: px(10)*2 + icon 16 + gap 8 = 44px row chrome.
        let min_w = gpui_kit_modern::components::menu::menu_panel_width(
            max_text_w,
            px(44.),
            px(6.),
            px(146.),
            window_w - px(16.),
        );
        let (width, x, y) = dropdown_box(
            self.plus_button_bounds.get(),
            min_w,
            window_w - layout::CONTENT_PAD_R - min_w,
            px(112.),
            min_w,
            true,
            window_w,
        );
        let shell = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (id, icon, label, action) in items {
            let item_shell = shell.clone();
            let row = icon_menu_item(
                gpui_kit::SharedString::from(id),
                icon.path(),
                label,
                &t,
            )
            .on_click(move |_, window, cx| {
                item_shell.update(cx, |shell, cx| {
                    shell.plus_menu_open = false;
                    match action {
                        0 => shell.open_add(window, cx),
                        1 => shell.open_add_torrent(window, cx),
                        _ => {
                            let text = crate::shell::read_clipboard();
                            shell.open_clipboard_import(text, window, cx);
                        }
                    }
                    cx.notify();
                });
            });
            rows.push(row.into_any_element());
        }
        let panel = menu_panel(&t, self.dark, width, px(6.), rows);
        dismissible_menu(shell, window_w, window_h, x, y, panel, |shell: &mut Shell| {
            shell.plus_menu_open = false;
        })
    }
    /// Thunder's sort dropdown, open 6px below the 按时间排序 pill at the
    /// pill's width: 按时间 / 按状态 / 按名称 / 按大小, a divider, then 升序 / 降序.
    fn sort_menu(
        &self,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let t = *t;
        let max_text_w = gpui_kit_modern::text::max_text_width(
            window,
            [
                tr("By time"),
                tr("By status"),
                tr("By name"),
                tr("By size"),
                tr("Ascending"),
                tr("Descending"),
            ],
            px(14.),
            FontWeight::NORMAL,
        );
        // check_menu_item: px(16)*2 + check 18 + gap 8 = 58px row chrome.
        let min_w = gpui_kit_modern::components::menu::menu_panel_width(
            max_text_w,
            px(58.),
            px(6.),
            px(0.),
            window_w - px(16.),
        );
        let (width, x, y) = dropdown_box(
            self.sort_button_bounds.get(),
            min_w.max(px(156.)),
            window_w - layout::CONTENT_PAD_R - px(156.),
            px(148.),
            min_w,
            false,
            window_w,
        );
        let shell = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (key, label) in [
            (SortKey::Added, tr("By time")),
            (SortKey::Status, tr("By status")),
            (SortKey::Name, tr("By name")),
            (SortKey::Size, tr("By size")),
        ] {
            let row_shell = shell.clone();
            let row = check_menu_item(
                gpui_kit::SharedString::from(format!("sort-item-{key:?}-true")),
                label,
                self.sort == key,
                &t,
            )
            .on_click(move |_, _, cx| {
                row_shell.update(cx, |shell, cx| {
                    shell.sort = key;
                    shell.descending = false;
                    shell.sort_menu_open = false;
                    cx.notify();
                });
            });
            rows.push(row.into_any_element());
        }
        let mut last_key = SortKey::Added;
        for key in [SortKey::Added, SortKey::Status, SortKey::Name, SortKey::Size] {
            if self.sort == key {
                last_key = key;
            }
        }
        rows.push(menu_divider(&t, px(12.)));
        for (ascending, label) in [
            (true, tr("Ascending")),
            (false, tr("Descending")),
        ] {
            let row_shell = shell.clone();
            let row = check_menu_item(
                gpui_kit::SharedString::from(format!("sort-item-{last_key:?}-{ascending}")),
                label,
                self.descending != ascending,
                &t,
            )
            .on_click(move |_, _, cx| {
                row_shell.update(cx, |shell, cx| {
                    shell.sort = last_key;
                    shell.descending = !ascending;
                    shell.sort_menu_open = false;
                    cx.notify();
                });
            });
            rows.push(row.into_any_element());
        }
        let panel = menu_panel(&t, self.dark, width, px(6.), rows);
        dismissible_menu(shell, window_w, window_h, x, y, panel, |shell: &mut Shell| {
            shell.sort_menu_open = false;
        })
    }
    /// The 已完成 tab's 全部 dropdown, anchored 6px below the funnel pill:
    /// 全部 / 视频 / 软件 / 种子 / 音乐 / 文档 / 压缩包 with a blue check.
    fn done_filter_menu(
        &self,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let t = *t;
        let shell = cx.entity();
        let max_text_w = gpui_kit_modern::text::max_text_width(
            window,
            DoneFilter::ALL.into_iter().map(|f| f.label()),
            px(14.),
            FontWeight::NORMAL,
        );
        let min_width = gpui_kit_modern::components::menu::menu_panel_width(
            max_text_w,
            px(58.),
            px(6.),
            px(112.),
            window_w - px(16.),
        );
        let (width, x, y) = dropdown_box(
            self.done_filter_button_bounds.get(),
            min_width,
            window_w - layout::CONTENT_PAD_R - min_width,
            px(148.),
            min_width,
            true,
            window_w,
        );
        let rows: Vec<AnyElement> = DoneFilter::ALL
            .into_iter()
            .map(|filter| {
                let row_shell = shell.clone();
                let row = check_menu_item(
                    gpui_kit::SharedString::from(format!("done-filter-{filter:?}")),
                    filter.label(),
                    self.done_filter == filter,
                    &t,
                )
                .on_click(move |_, _, cx| {
                    row_shell.update(cx, |shell, cx| {
                        shell.done_filter = filter;
                        shell.done_filter_open = false;
                        shell.sync_selection();
                        cx.notify();
                    });
                });
                row.into_any_element()
            })
            .collect();
        let panel = menu_panel(&t, self.dark, width, px(6.), rows);
        dismissible_menu(shell, window_w, window_h, x, y, panel, |shell: &mut Shell| {
            shell.done_filter_open = false;
        })
    }
    /// The little dark bubble naming the row action button under the pointer.
    /// The right-click menu in Thunder's compact style: 160–200px white card,
    /// 30px rows, 14px text, a rounded grey hover pill inset 6px on every
    /// side, 8px gaps with an inset hairline, and greyed-out unavailable items.
    fn row_menu_view(
        &self,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let Some(menu) = self.row_menu.as_ref() else {
            return div().into_any_element();
        };
        let t = *t;
        let item_count = menu.entries.iter().filter(|entry| entry.is_some()).count();
        let sep_count = menu.entries.iter().filter(|entry| entry.is_none()).count();
        let est_h = px(12. + item_count as f32 * 30. + sep_count as f32 * 8.);
        let max_text_w = gpui_kit_modern::text::max_text_width(
            window,
            menu
                .entries
                .iter()
                .flatten()
                .map(|entry| entry.label.as_str()),
            px(14.),
            FontWeight::NORMAL,
        );
        let width = gpui_kit_modern::components::menu::menu_panel_width(
            max_text_w,
            px(22.),
            px(6.),
            px(200.),
            window_w - px(16.),
        );
        let x = (menu.position.x)
            .min(window_w - width - px(8.))
            .max(px(8.));
        let y = (menu.position.y - px(5.))
            .min(window_h - est_h - px(8.))
            .max(px(8.));
        let shell = cx.entity();
        let mut children: Vec<AnyElement> = Vec::with_capacity(menu.entries.len());
        for (ix, entry) in menu.entries.iter().enumerate() {
            match entry {
                None => children.push(
                    div()
                        .w_full()
                        .h(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w_full()
                                .mx(px(20.))
                                .h(px(1.))
                                .bg(t.border),
                        )
                        .into_any_element(),
                ),
                Some(entry) => {
                    let label = entry.label.clone();
                    let enabled = entry.enabled;
                    let action = entry.action;
                    let item_shell = shell.clone();
                    let targets = menu.targets.clone();
                    let item = h_flex()
                        .id(gpui_kit::SharedString::from(format!("row-menu-item-{ix}")))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .relative()
                        .w_full()
                        .h(px(30.))
                        .px(px(7.))
                        .rounded(px(6.))
                        .items_center()
                        .text_size(rems(0.875))
                        .when(enabled, move |this| {
                            this.cursor_pointer()
                                .text_color(t.text_primary)
                                .hover(move |s| s.bg(t.menu_hover))
                                .on_click(move |_, window, cx| {
                                    let targets = targets.clone();
                                    item_shell.update(cx, |shell, cx| {
                                        shell.row_menu = None;
                                        shell.menu_do(action, targets, window, cx);
                                    });
                                })
                        })
                        .when(!enabled, |this| this.text_color(t.menu_disabled))
                        .child(div().whitespace_nowrap().child(label));
                    children.push(item.into_any_element());
                }
            }
        }
        let panel = v_flex()
            .w(width)
            .p(px(6.))
            .rounded(px(8.))
            .bg(t.surface)
            .border_1()
            .border_color(t.menu_border)
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(0.),
                    px(6.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.45 } else { 0.14 }),
                )
                .blur_radius(px(20.))
                .spread_radius(px(0.)),
            ])
            .occlude()
            .children(children)
            .into_any_element();
        dismissible_menu(shell, window_w, window_h, x, y, panel, |shell: &mut Shell| {
            shell.row_menu = None;
        })
    }

    /// Runs a row menu's action on every download it was opened for. A menu
    /// opened inside a multi-selection acts on all of it; single-download
    /// commands stay on the right-click's subject when there is only one.
    pub(crate) fn menu_do(
        &mut self,
        action: MenuAction,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // List-wide commands come from a right-click on empty list space and
        // carry no task ids.
        match action {
            MenuAction::CopyAllAddresses => {
                let text = mdm_core::transfer::export_text(&self.tasks);
                if !text.is_empty()
                    && let Ok(mut clipboard) = arboard::Clipboard::new()
                    && clipboard.set_text(text).is_ok()
                {
                    self.show_toast(tr("Copied to the clipboard."), ToastKind::Success, cx);
                }
                cx.notify();
                return;
            }
            MenuAction::ImportClipboard => {
                self.open_clipboard_import(crate::shell::read_clipboard(), window, cx);
                cx.notify();
                return;
            }
            MenuAction::ExportListBackup => {
                self.export_list_backup(window, cx);
                cx.notify();
                return;
            }
            MenuAction::ImportListBackup => {
                self.import_list_backup(window, cx);
                cx.notify();
                return;
            }
            MenuAction::ImportUnfinished => {
                self.import_unfinished(window, cx);
                cx.notify();
                return;
            }
            _ => {}
        }
        let tasks: Vec<Task> = ids
            .iter()
            .filter_map(|id| self.tasks.iter().find(|task| task.id == *id).cloned())
            .collect();
        let Some(first) = tasks.first() else {
            cx.notify();
            return;
        };
        match action {
            MenuAction::Start => {
                for id in ids {
                    if let Some(at) = self.tasks.iter().position(|task| task.id == id)
                        && !self.tasks[at].status.is_active()
                    {
                        self.start_at(at, cx);
                    }
                }
            }
            MenuAction::Pause => {
                for id in ids {
                    if let Some(at) = self.tasks.iter().position(|task| task.id == id)
                        && self.tasks[at].status.is_active()
                    {
                        self.stop_at(at, cx);
                    }
                }
            }
            MenuAction::Restore => {
                let trashed: Vec<u64> = ids
                    .iter()
                    .copied()
                    .filter(|id| self.tasks.iter().any(|task| task.id == *id && task.trashed))
                    .collect();
                if !trashed.is_empty() {
                    self.restore_rows(&trashed, cx);
                }
            }
            MenuAction::DeleteForever => {
                let trashed: Vec<u64> = ids
                    .iter()
                    .copied()
                    .filter(|id| self.tasks.iter().any(|task| task.id == *id && task.trashed))
                    .collect();
                if !trashed.is_empty() {
                    self.confirm_trash_delete(trashed, window, cx);
                }
            }
            MenuAction::Open => {
                for task in tasks.iter().filter(|task| task.status == Status::Done) {
                    if task.is_video_group() {
                        open_with(&task.dir, true);
                    } else {
                        open_with(&task.path(), false);
                    }
                }
            }
            MenuAction::Preview => {
                for task in tasks.iter().filter(|task| {
                    task.video_id.is_some() && !matches!(task.status, Status::Done | Status::Failed)
                }) {
                    self.preview_video(task, window, cx);
                }
            }
            MenuAction::Reveal => {
                for task in tasks
                    .iter()
                    .filter(|task| task.status == Status::Done || task.is_folder_download())
                {
                    let target = task.reveal_target();
                    let target = if target.exists() {
                        target
                    } else {
                        task.dir.clone()
                    };
                    open_with(&target, true);
                }
            }
            MenuAction::CopyLink => {
                let links: Vec<String> = tasks
                    .iter()
                    .map(|task| task.source.clone())
                    .filter(|source| !source.is_empty())
                    .collect();
                if let Ok(mut clipboard) = arboard::Clipboard::new()
                    && !links.is_empty()
                {
                    let _ = clipboard.set_text(links.join("\n"));
                }
            }
            MenuAction::Redownload => {
                if let Some(task) = tasks.iter().find(|task| task.can_redownload()) {
                    self.ask_redownload(task.id, window, cx);
                }
            }
            MenuAction::VerifyChecksum => {
                let row = self
                    .tasks
                    .iter()
                    .position(|task| task.id == first.id)
                    .unwrap_or(0);
                let input = cx.new(|cx| InputState::new(window, cx));
                if !first.checksum.is_empty() {
                    let known = first.checksum.clone();
                    input.update(cx, |state, cx| state.set_value(known, window, cx));
                }
                let focus = input.read(cx).focus_handle(cx);
                focus.focus(window, cx);
                self.surfaces.checksum_dialog = Some(ChecksumDialog {
                    row,
                    focus,
                    input,
                    result: String::new(),
                    result_ok: None,
                    result_for: String::new(),
                });
            }
            MenuAction::Connections => {
                self.open_connections(&first, window, cx);
            }
            MenuAction::RequestSettings => {
                self.open_request_settings(&first, window, cx);
            }
            MenuAction::RefreshAddress => {
                self.open_refresh_address(first.id, window, cx);
            }
            MenuAction::ExportUnfinished => {
                self.open_unfinished_export(first.id, window, cx);
            }
            MenuAction::SaveTorrent => {
                self.save_torrent_file(&first, window, cx);
            }
            MenuAction::ShareLimits => {
                self.open_share_limits(first.id, window, cx);
            }
            MenuAction::DeleteMissing => self.ask_delete_missing(window, cx),
            MenuAction::Trash => {
                let live: Vec<u64> = ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.tasks
                            .iter()
                            .any(|task| task.id == *id && !task.trashed && !task.status.is_active())
                    })
                    .collect();
                if !live.is_empty() {
                    self.ask_delete(live, true, window, cx);
                }
            }
            MenuAction::Remove => {
                let trashed: Vec<u64> = ids
                    .iter()
                    .copied()
                    .filter(|id| self.tasks.iter().any(|task| task.id == *id && task.trashed))
                    .collect();
                if !trashed.is_empty() {
                    self.remove_rows(&trashed, cx);
                }
                let live: Vec<u64> = ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.tasks
                            .iter()
                            .any(|task| task.id == *id && !task.trashed && !task.status.is_active())
                    })
                    .collect();
                if !live.is_empty() {
                    self.move_to_trash(&live, cx);
                }
            }
            MenuAction::TaskDetails => {
                if let Some(id) = ids.first().copied() {
                    self.open_task_details(id, cx);
                }
            }
            // Handled above before the per-row match: they carry no row ids.
            MenuAction::CopyAllAddresses
            | MenuAction::ImportClipboard
            | MenuAction::ExportListBackup
            | MenuAction::ImportListBackup
            | MenuAction::ImportUnfinished => {}
        }
        cx.notify();
    }
    /// Preview a running video from a page (#2541, #3124): its stream in
    /// pieces (HLS, DASH), joined so far from its start, is opened under a
    /// second name in `<folder>/.mdm-preview/` with the system's player. When
    /// it can't be played yet its reason is said in the shared upstream words.
    fn preview_video(&mut self, task: &Task, window: &mut Window, cx: &mut Context<Self>) {
        let Some(video_id) = task.video_id else {
            return;
        };
        let Some(hub) = self.video.clone() else {
            return;
        };
        let growing = match hub.preview(video_id) {
            Ok(growing) => growing,
            Err(why) => {
                self.notify_cannot_preview(&task.name, &why, window, cx);
                return;
            }
        };
        let ext = growing.container.map_or("ts", |container| container.ext());
        let file = task.path().with_extension(ext);
        let name = i18n::isolate(&task.name);
        let title = tr("Preview");
        if !file
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(mdm_core::Category::playable)
        {
            return;
        }
        if !growing.part.exists() {
            self.show_notification(
                Notification::error(fmt(
                    tr("{file} isn't there: nothing of it is on the disk yet."),
                    &[("file", &name)],
                ))
                .title(title),
                cx,
            );
            return;
        }
        match super::files::preview_link(&growing.part, &file) {
            Ok(link) => {
                if !self
                    .previews
                    .iter()
                    .any(|(id, shown)| *id == task.id && *shown == file)
                {
                    self.previews.push((task.id, file));
                }
                if let Err(error) = super::files::open_file(&link) {
                    self.show_notification(
                        Notification::error(fmt(
                            tr("{file} could not be opened: {error}"),
                            &[("file", &name), ("error", &data(&error))],
                        ))
                        .title(title),
                        cx,
                    );
                }
            }
            Err(_) => {
                self.show_notification(
                    Notification::error(fmt(
                        tr("{file} can't be previewed on this drive."),
                        &[("file", &name)],
                    ))
                    .title(title),
                    cx,
                );
            }
        }
    }

    /// Say why Preview can't play a running video, in the shared upstream
    /// words (#2541, #3124).
    fn notify_cannot_preview(
        &mut self,
        file_name: &str,
        why: &mdm_core::video::NoPreview,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use mdm_core::video::{NoPreview, StreamHelper};
        let name = i18n::isolate(file_name);
        let reason = match why {
            NoPreview::NotYet => fmt(
                tr("{file} isn't there: nothing of it is on the disk yet."),
                &[("file", &name)],
            ),
            NoPreview::Helper(StreamHelper::Live) => fmt(
                tr(
                    "{file} is a live stream being recorded: it can be played once the recording ends.",
                ),
                &[("file", &name)],
            ),
            NoPreview::Helper(_) => fmt(
                tr(
                    "{file} is downloaded by the video tool itself: it can be played once it is done.",
                ),
                &[("file", &name)],
            ),
            NoPreview::OneFile => fmt(
                tr(
                    "{file} can't be played while it downloads: only a video that comes in pieces (HLS or DASH) is put together from its start as it comes.",
                ),
                &[("file", &name)],
            ),
            NoPreview::Unknown => fmt(
                tr(
                    "{file} can't be played while it downloads: its pieces are of a kind players don't open before they are made into a file.",
                ),
                &[("file", &name)],
            ),
            NoPreview::Finishing => fmt(
                tr("{file} is being finished: it can be played once it is done."),
                &[("file", &name)],
            ),
        };
        self.show_notification(Notification::error(reason).title(tr("Preview")), cx);
    }

    /// Torrent → Save .torrent file as... (#2813): the `.torrent` MDM keeps for
    /// the torrent, written where the system's save dialog says, named after the
    /// torrent. Upstream keeps the bytes whole in hand, so choosing MDM's own
    /// kept file rewrites it rather than emptying it.
    fn save_torrent_file(&mut self, task: &Task, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(hash) = task.torrent_hash.clone() else {
            return;
        };
        let suggested = mdm_core::torrent::torrent_file_name(&task.name);
        let Some(to) = super::files::pick_save_path(&tr("Save .torrent file"), &suggested) else {
            return;
        };
        // Upstream says nothing when the copy is written: only a failure is a
        // message.
        if let Err(why) = mdm_core::torrent::export_torrent(&hash, std::path::Path::new(&to)) {
            let text = fmt(
                tr("The .torrent file could not be saved: {error}"),
                &[("error", &data(&why))],
            );
            self.show_notification(
                Notification::error(text).title(tr("Save .torrent file")),
                cx,
            );
        }
    }
    /// Delete Missing (#2586): finished downloads whose file is gone leave the
    /// list, after the question; nothing on disk is deleted. A list with
    /// nothing missing says so instead of asking.
    fn ask_delete_missing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let missing = self.missing_rows();
        if missing.is_empty() {
            self.show_toast(tr("No missing downloads found."), ToastKind::Success, cx);
            return;
        }
        let count = missing.len() as u64;
        let text = fmt(
            &tn(
                count,
                "Remove {n} missing download from the list? Only the list entry will be \
                 removed; no files on disk will be deleted.",
                "Remove {n} missing downloads from the list? Only the list entries will be \
                 removed; no files on disk will be deleted.",
            ),
            &[("n", &data(count))],
        );
        let mut ids: Vec<u64> = missing.iter().map(|task| task.id).collect();
        ids.sort_unstable();
        self.confirm_delete_kind(
            text,
            ids,
            count,
            false,
            count,
            ConfirmKind::DeleteMissing,
            window,
            cx,
        );
    }
    /// Finished rows whose file is gone (#2586), in list order.
    pub(crate) fn missing_rows(&self) -> Vec<&Task> {
        self.tasks
            .iter()
            .filter(|task| !task.trashed && task.status == Status::Done)
            .filter(|task| !task.path().exists())
            .collect()
    }
    /// One or more files' priority levels (#2738): only the saved levels and
    /// the engine's priorities, not which files are chosen.
    fn set_files_levels(
        &mut self,
        row: u64,
        indexes: &[usize],
        priority: mdm_core::torrent::FilePriority,
    ) {
        let Some(task) = self.tasks.iter_mut().find(|task| task.id == row) else {
            return;
        };
        let levels =
            mdm_core::torrent::levels_with_many(&task.torrent_priorities, indexes, priority);
        task.torrent_priorities = levels.clone();
        let job = task.torrent_id;
        if let (Some(job), Some(hub)) = (job, &self.torrent) {
            hub.set_priorities(job, levels);
        }
    }

    /// Apply the ticked files from the Files tab (#2738, #2800): save the
    /// choice on the row and job, tell the session, and when a finished
    /// torrent gains a file make it wait paused for Resume (upstream #2800).
    /// Returns whether it was reopened that way.
    pub(crate) fn apply_files_choice(
        &mut self,
        row: u64,
        next: Vec<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(at) = self.tasks.iter().position(|task| task.id == row) else {
            return false;
        };
        let all = {
            let files = &self.torrent_details.swarm.files;
            !files.is_empty() && files.iter().all(|file| next.contains(&file.index))
        };
        let before = self.tasks[at].torrent_files.clone();
        let gains = match &before {
            None => false,
            Some(had) => next.iter().any(|index| !had.contains(index)),
        };
        let task = &self.tasks[at];
        let live = task.status.is_active();
        let complete = task.status == Status::Done || task.seeding;
        let reopen = complete && gains && !live;
        let (chosen_size, chosen_done) = {
            let files = &self.torrent_details.swarm.files;
            (
                files
                    .iter()
                    .filter(|file| next.contains(&file.index))
                    .map(|file| file.size)
                    .sum::<u64>(),
                files
                    .iter()
                    .filter(|file| next.contains(&file.index))
                    .map(|file| file.done)
                    .sum::<u64>(),
            )
        };
        self.tasks[at].torrent_files = if all { None } else { Some(next.clone()) };
        if let (Some(job), Some(hub)) = (self.tasks[at].torrent_id, &self.torrent) {
            hub.choose_files(job, next.clone(), all, reopen, reopen);
        }
        if reopen {
            // A finished torrent given more files isn't finished any more:
            // paused, its existing files kept; Resume downloads the new ones.
            let task = &mut self.tasks[at];
            task.status = Status::Paused;
            task.seeding = false;
            task.rate = 0;
            task.error = None;
            task.sharing = mdm_core::torrent::ShareNow::Off;
            if chosen_size > 0 {
                task.size = Some(chosen_size);
                task.done = chosen_done;
            }
        }
        for file in &mut self.torrent_details.swarm.files {
            file.chosen = next.contains(&file.index);
        }
        self.persist();
        cx.notify();
        reopen
    }

    /// The priority of several files at once (#2908, #3133): picked rows or
    /// every file of a folder. Skip is the unticked box; any other priority
    /// ticks them.
    pub(crate) fn set_files_priority(
        &mut self,
        row: u64,
        _job: u64,
        indexes: &[usize],
        priority: mdm_core::torrent::FilePriority,
        cx: &mut Context<Self>,
    ) {
        use mdm_core::torrent::FilePriority;
        if indexes.is_empty() {
            return;
        }
        let mut chosen: Vec<usize> = self
            .torrent_details
            .swarm
            .files
            .iter()
            .filter(|file| file.chosen)
            .map(|file| file.index)
            .collect();
        if priority == FilePriority::Skip {
            chosen.retain(|each| !indexes.contains(each));
        } else {
            for index in indexes {
                if !chosen.contains(index) {
                    chosen.push(*index);
                }
            }
        }
        self.set_files_levels(row, indexes, priority);
        self.apply_files_choice(row, chosen, cx);
    }

    /// Space in the Files tab (#3133): tick or untick every picked file at
    /// once; a folder's row picks all its files first.
    pub(crate) fn toggle_picked_files(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.shown().map(|task| task.id) else {
            return;
        };
        let picked = self.torrent_details.picked.clone();
        if picked.is_empty() {
            return;
        }
        let files = &self.torrent_details.swarm.files;
        let on = !picked.iter().all(|index| {
            files
                .iter()
                .find(|file| file.index == *index)
                .is_some_and(|file| file.chosen)
        });
        let mut chosen: Vec<usize> = files
            .iter()
            .filter(|file| file.chosen)
            .map(|file| file.index)
            .collect();
        if on {
            for index in &picked {
                if !chosen.contains(index) {
                    chosen.push(*index);
                }
            }
        } else {
            chosen.retain(|each| !picked.contains(each));
        }
        self.apply_files_choice(row, chosen, cx);
    }

    /// ⌘A in the Files tab (#3133): every file picked, once a row is picked.
    pub(crate) fn pick_all_files(&mut self, cx: &mut Context<Self>) {
        let files = &self.torrent_details.swarm.files;
        let all: Vec<usize> = files.iter().map(|file| file.index).collect();
        if !all.is_empty() {
            self.torrent_details.picked = all;
            cx.notify();
        }
    }

    /// F2 in the Files tab (#3069): the one picked file or folder asks for a
    /// new name.
    pub(crate) fn rename_picked_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.shown().and_then(|task| task.torrent_id) else {
            return;
        };
        if self.torrent_details.picked.len() != 1 {
            return;
        }
        if self.torrent_details.swarm.files.len() < 2 {
            return;
        }
        let index = self.torrent_details.picked[0];
        let Some(file) = self
            .torrent_details
            .swarm
            .files
            .iter()
            .find(|file| file.index == index)
        else {
            return;
        };
        let path = file.path.replace('\\', "/");
        let depth = path.split('/').count().saturating_sub(1);
        let old = path.rsplit('/').next().unwrap_or(&path).to_owned();
        self.open_rename_torrent_file(job, index, depth, &old, window, cx);
    }

}

/// A property-sheet label with the language's colon: 资源大小： / Resource size:.
fn panel_label(t: &Tokens, text: &str) -> Div {
    let colon = if mdm_core::i18n::cjk() { "：" } else { ": " };
    div()
        .flex_shrink_0()
        .text_size(rems(0.875))
        .font_semibold()
        .text_color(t.text_primary)
        .child(format!("{text}{colon}"))
}

/// A smaller caption inside the properties sheet (进度 / resource bars).
fn panel_caption(t: &Tokens, text: &str) -> Div {
    let colon = if mdm_core::i18n::cjk() { "：" } else { ": " };
    div()
        .flex_shrink_0()
        .text_size(rems(0.8125))
        .font_semibold()
        .text_color(t.text_primary)
        .child(format!("{text}{colon}"))
}

/// One label + value line of 属性详情.
fn panel_row(t: &Tokens, label: &str, value: impl IntoElement) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(30.))
        .items_center()
        .gap(px(8.))
        .child(panel_label(t, label))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(rems(0.875))
                .text_color(t.text_primary)
                .child(value),
        )
        .into_any_element()
}

/// Thunder's blue-outlined pill button in the properties sheet (复制 / 查看 /
/// 打开). Disabled pills keep the outline but turn pale and ignore the pointer.
fn panel_pill(
    id: gpui_kit::SharedString,
    label: String,
    enabled: bool,
    t: &Tokens,
) -> gpui_kit::Stateful<Div> {
    let t = *t;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(28.))
        .px(px(14.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(14.))
        .border_1()
        .border_color(t.accent)
        .text_size(rems(0.8125))
        .text_color(t.accent)
        .when(enabled, |this| this.hover(move |s| s.bg(t.accent_soft)))
        .when(!enabled, |this| this.opacity(0.45))
        .child(label)
}

/// 属性详情 / 文件列表 top tab.
fn panel_tab_button(
    t: &Tokens,
    shell: Entity<Shell>,
    id: String,
    label: String,
    active: bool,
    target: PanelTab,
) -> AnyElement {
    let t = *t;
    let underline_color = t.text_primary;
    div()
        .id(gpui_kit::SharedString::from(id))
        .role(Role::Button)
        .aria_label(label.clone())
        .relative()
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(rems(0.9375))
        .when(active, |this| {
            this.font_semibold().text_color(t.text_primary)
        })
        .when(!active, |this| {
            this.text_color(t.text_tertiary)
                .hover(move |s| s.text_color(t.text_secondary))
        })
        .child(label)
        .when(active, move |this| {
            this.child(
                div()
                    .absolute()
                    .bottom(px(0.))
                    .w(px(28.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(underline_color),
            )
        })
        .on_click(move |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.torrent_details.panel_tab = target;
                cx.notify();
            });
        })
        .into_any_element()
}

/// Secondary tab inside 属性详情 (节点 / Tracker / 分块).
fn info_tab_button(
    t: &Tokens,
    shell: Entity<Shell>,
    id: String,
    label: String,
    active: bool,
    target: InfoTab,
) -> AnyElement {
    let t = *t;
    div()
        .id(gpui_kit::SharedString::from(id))
        .role(Role::Button)
        .aria_label(label.clone())
        .relative()
        .pb(px(5.))
        .cursor_pointer()
        .text_size(rems(0.8125))
        .when(active, |this| {
            this.font_semibold().text_color(t.text_primary)
        })
        .when(!active, |this| {
            this.text_color(t.text_secondary)
                .hover(move |s| s.text_color(t.text_primary))
        })
        .child(label)
        .when(active, move |this| {
            this.child(
                div()
                    .absolute()
                    .bottom(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(t.text_primary),
            )
        })
        .on_click(move |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.torrent_details.info_tab = target;
                cx.notify();
            });
        })
        .into_any_element()
}

/// A unix timestamp as Thunder writes 创建时间: 2026-12-19 17:56:59 (local).
fn absolute_time(seconds: u64) -> String {
    use chrono::TimeZone as _;
    chrono::Local
        .timestamp_opt(seconds as i64, 0)
        .single()
        .map(|at| at.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "—".to_owned())
}

/// The torrent-only rows of 属性详情: the old General tab's facts, minus the
/// rows already shown above (download / upload speed, save location).
fn torrent_general_rows(
    task: &Task,
    detail: &TorrentDetails,
    settings: &mdm_core::Settings,
) -> Vec<(String, String)> {
    let swarm = &detail.swarm;
    let have = swarm.pieces.iter().filter(|on| **on).count();
    let ratio = if swarm.done > 0 {
        format!("{:.2}", swarm.uploaded as f64 / swarm.done as f64)
    } else {
        "—".to_owned()
    };
    vec![
        (
            tr("Info hash").to_owned(),
            task.torrent_hash.clone().unwrap_or_else(|| "—".to_owned()),
        ),
        (
            tr("Pieces").to_owned(),
            fmt(
                tr("{have} of {total} ({size} each)"),
                &[
                    ("have", &data(have)),
                    ("total", &data(swarm.pieces.len())),
                    ("size", &bytes(u64::from(detail.piece_length))),
                ],
            ),
        ),
        (
            tr("Peers").to_owned(),
            fmt(
                tr("{live} connected, {known} known"),
                &[
                    ("live", &data(swarm.peers.len())),
                    ("known", &data(swarm.peers_seen)),
                ],
            ),
        ),
        (tr("Sent").to_owned(), bytes(swarm.uploaded)),
        (tr("Share ratio").to_owned(), ratio),
        (
            tr("Shared for").to_owned(),
            duration(swarm.shared_secs.saturating_mul(1_000)),
        ),
        (
            tr("Sharing").to_owned(),
            mdm_core::torrent::sharing_row(
                task.sharing,
                task.size.is_some_and(|size| size > 0 && task.done >= size),
                settings.shares_finished(),
                settings.torrent_share_asked,
                task.torrent_share.map_or(
                    mdm_core::torrent::SharingLimits::of(settings).ratio,
                    |share| share.limits().ratio,
                ),
            ),
        ),
    ]
}

impl Shell {
    /// The peers librqbit is connected to, compact enough for the 440px
    /// panel: address + client on one line, received / sent on the second,
    /// with Ban this peer on a row's menu and Add peers... over the list.
    fn torrent_peers(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(task) = self.shown() else {
            return div().into_any_element();
        };
        let id = task.torrent_id.unwrap_or(0);
        let name = task.name.clone();
        let shell = cx.entity();
        let header = h_flex()
            .justify_between()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(rems(0.8125))
                    .font_semibold()
                    .text_color(t.text_primary)
                    .child(tr("Peers")),
            )
            .child(
                Button::new(("add-peers", id))
                    .label(tr("Add peers"))
                    .small()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_add_peers(id, &name, window, cx);
                    })),
            );
        let swarm = &self.torrent_details.swarm;
        if swarm.peers.is_empty() {
            return v_flex()
                .w_full()
                .gap(px(6.))
                .child(header)
                .child(
                    div()
                        .text_size(rems(0.8125))
                        .text_color(t.text_tertiary)
                        .child(tr("No peers yet")),
                )
                .into_any_element();
        }
        let mut rows = v_flex().w_full().gap(px(2.));
        for peer in &swarm.peers {
            let addr = peer.addr.clone();
            let client = peer_client(peer);
            let fetched = bytes(peer.fetched);
            let uploaded = bytes(peer.uploaded);
            let encrypted = peer.encrypted;
            let ban_shell = shell.clone();
            let ban_addr = addr.clone();
            let mut detail = h_flex()
                .w_full()
                .gap(px(12.))
                .items_center()
                .text_size(rems(0.75))
                .text_color(t.text_tertiary)
                .child(div().child(format!("↓ {fetched}")))
                .child(div().child(format!("↑ {uploaded}")));
            if encrypted {
                detail = detail.child(div().child(tr("Encrypted")));
            }
            rows = rows.child(
                v_flex()
                    .w_full()
                    .gap(px(2.))
                    .px(px(6.))
                    .py(px(6.))
                    .rounded(layout::RADIUS_SM)
                    .cursor_context_menu()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                            let shell = ban_shell.clone();
                            let addr = ban_addr.clone();
                            let row = ContextMenuItem::new(tr("Ban this peer"), move |_, _, app| {
                                let shell = shell.clone();
                                let addr = addr.clone();
                                let _ = shell.update(app, |shell, cx| {
                                    shell.ban_peer_address(id, &addr, cx);
                                });
                            });
                            this.open_context_menu(
                                event.position,
                                vec![ContextMenuRow::Item(row)],
                                cx,
                            );
                        }),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rems(0.8125))
                                    .text_color(t.text_primary)
                                    .child(addr),
                            )
                            .child(
                                div()
                                    .max_w(px(120.))
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rems(0.75))
                                    .text_color(t.text_secondary)
                                    .child(client),
                            ),
                    )
                    .child(detail),
            );
        }
        v_flex().w_full().gap(px(6.)).child(header).child(rows).into_any_element()
    }

    /// Ban a peer by the address the Peers tab shows (#3071): its IP joins the
    /// banned list in Options → Torrents, and the sessions let it go at once.
    pub(crate) fn ban_peer_address(&mut self, _id: u64, addr: &str, cx: &mut Context<Self>) {
        let ip = addr
            .parse::<std::net::SocketAddr>()
            .map(|a| a.ip())
            .or_else(|_| addr.parse::<std::net::IpAddr>());
        let Ok(ip) = ip else {
            return;
        };
        let text = ip.to_string();
        if !self.settings.torrent_banned.contains(&text) {
            self.settings.torrent_banned.push(text);
        }
        let all = self.settings.banned_peers();
        if let Some(hub) = &self.torrent {
            hub.ban_peer(ip, all);
        }
        self.persist_settings();
        cx.notify();
    }

    /// Tracker addresses from the torrent itself, including DHT's empty case,
    /// with Edit tracker... / Remove tracker on a row's menu and Add trackers...
    /// over the list (#3073).
    fn torrent_trackers(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(task) = self.shown() else {
            return div().into_any_element();
        };
        let id = task.torrent_id.unwrap_or(0);
        let shell = cx.entity();
        let header = h_flex()
            .justify_between()
            .items_center()
            .child(
                div()
                    .text_size(rems(0.8125))
                    .font_semibold()
                    .text_color(t.text_primary)
                    .child(tr("Trackers")),
            )
            .child(
                Button::new(("add-trackers", id))
                    .label(tr("Add trackers..."))
                    .small()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_add_trackers(id, window, cx);
                    })),
            );
        let swarm = &self.torrent_details.swarm;
        if swarm.trackers.is_empty() {
            return v_flex()
                .gap_1()
                .child(header)
                .child(
                    div()
                        .text_size(rems(0.8125))
                        .text_color(t.text_tertiary)
                        .child(tr("None: peers come from the DHT and other peers")),
                )
                .into_any_element();
        }
        let mut rows = v_flex().gap_0p5();
        for tracker in &swarm.trackers {
            let tracker = tracker.clone();
            let shown_tracker = tracker.clone();
            let shell = shell.clone();
            rows = rows.child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .px(px(6.))
                    .py(px(6.))
                    .rounded(layout::RADIUS_SM)
                    .cursor_context_menu()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                            let edit_shell = shell.clone();
                            let remove_shell = shell.clone();
                            let edit_tracker = tracker.clone();
                            let remove_tracker = tracker.clone();
                            let edit = ContextMenuItem::new(tr("Edit tracker"), move |_, window, app| {
                                let shell = edit_shell.clone();
                                let tracker = edit_tracker.clone();
                                let _ = shell.update(app, |shell, cx| {
                                    shell.open_edit_tracker(id, &tracker, window, cx);
                                });
                            });
                            let remove = ContextMenuItem::new(
                                tr("Remove tracker"),
                                move |_, window, app| {
                                    let shell = remove_shell.clone();
                                    let tracker = remove_tracker.clone();
                                    let _ = shell.update(app, |shell, cx| {
                                        shell.open_remove_tracker(id, &tracker, window, cx);
                                    });
                                },
                            );
                            this.open_context_menu(
                                event.position,
                                vec![ContextMenuRow::Item(edit), ContextMenuRow::Item(remove)],
                                cx,
                            );
                        }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.8125))
                            .text_color(t.text_primary)
                            .child(shown_tracker),
                    ),
            );
        }
        v_flex()
            .w_full()
            .gap(px(6.))
            .child(header)
            .child(rows)
            .into_any_element()
    }
}

/// A compact piece map plus the same have / some / missing distinction the
/// progress window uses. The bar folds many pieces into each square, so it
/// stays readable at the 440px panel's width.
fn torrent_pieces(t: &Tokens, detail: &TorrentDetails) -> AnyElement {
    let pieces = &detail.swarm.pieces;
    let have = pieces.iter().filter(|on| **on).count();
    let summary = fmt(
        tr("{have} of {total} pieces ({size} each)"),
        &[
            ("have", &data(have)),
            ("total", &data(pieces.len())),
            ("size", &bytes(u64::from(detail.piece_length))),
        ],
    );
    // 48 columns of 6px squares with 2px gaps fit the panel's 392px content.
    const COLUMNS: usize = 48;
    const ROWS: usize = 12;
    let states = piece_columns(pieces, COLUMNS * ROWS);
    let mut grid = v_flex().gap(px(2.));
    for row in states.chunks(COLUMNS) {
        let mut line = h_flex().gap(px(2.));
        for state in row {
            let color = match *state {
                2 => t.success,
                1 => t.accent_soft,
                _ => t.track,
            };
            line = line.child(
                div()
                    .w(px(6.))
                    .h(px(6.))
                    .rounded(px(1.))
                    .bg(color),
            );
        }
        grid = grid.child(line);
    }
    let legend_item = |color, label: &'static str| {
        h_flex()
            .gap(px(4.))
            .items_center()
            .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(color))
            .child(tr(label))
    };
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            div()
                .text_size(rems(0.75))
                .text_color(t.text_secondary)
                .child(summary),
        )
        .child(grid)
        .child(
            h_flex()
                .gap(px(16.))
                .text_size(rems(0.75))
                .text_color(t.text_tertiary)
                .child(legend_item(t.success, "Have"))
                .child(legend_item(t.accent_soft, "Some"))
                .child(legend_item(t.track, "Missing")),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Shell, fetch_url, peer_client, piece_columns, unfinished_heading};
    use mdm_core::Task;
    use mdm_core::torrent::Peer;

    #[test]
    fn the_delete_question_matches_upstream() {
        let task = Task {
            status: mdm_core::Status::Done,
            ..Task::new(1, "a.bin", "/downloads")
        };
        let question = Shell::delete_question(1, &task);
        assert!(
            question.starts_with("确定要从 Mister Download Manager 下载列表中删除"),
            "{question:?}"
        );
        assert!(question.contains("a.bin"));
        let running = Task {
            status: mdm_core::Status::Running,
            ..task
        };
        assert!(Shell::delete_question(1, &running).starts_with("所选下载任务尚未完成"));
        assert!(Shell::delete_question(3, &running).contains("这 3 个下载任务"));
    }

    fn with_final(final_url: Option<&str>) -> Task {
        let mut task = Task::new(1, "a.bin", "/downloads");
        task.source = "https://site.test/a.bin".into();
        task.final_url = final_url.map(str::to_owned);
        task
    }

    #[test]
    fn an_empty_final_url_falls_back_to_the_source() {
        assert_eq!(fetch_url(&with_final(None)), "https://site.test/a.bin");
        assert_eq!(fetch_url(&with_final(Some(""))), "https://site.test/a.bin");
        assert_eq!(
            fetch_url(&with_final(Some("   "))),
            "https://site.test/a.bin"
        );
    }

    #[test]
    fn a_real_final_url_wins() {
        assert_eq!(
            fetch_url(&with_final(Some("https://cdn.test/b.bin"))),
            "https://cdn.test/b.bin"
        );
    }

    #[test]
    fn piece_runs_are_have_some_or_missing() {
        assert_eq!(piece_columns(&[], 4), vec![0, 0, 0, 0]);
        assert_eq!(piece_columns(&[true, true, false, false], 2), vec![2, 0]);
        assert_eq!(piece_columns(&[true, false, false, false], 2), vec![1, 0]);
    }

        #[test]
    fn a_peer_uses_its_client_or_its_transport() {
        let mut peer = Peer {
            addr: "127.0.0.1:6881".into(),
            client: None,
            fetched: 0,
            uploaded: 0,
            kind: Some("utp".into()),
            encrypted: false,
        };
        assert_eq!(peer_client(&peer), "utp");
        peer.client = Some("qBittorrent".into());
        assert_eq!(peer_client(&peer), "qBittorrent");
    }

    #[test]
    fn the_unfinished_heading_shows_speed_while_moving_and_paused_otherwise() {
        let moving = unfinished_heading(6_100_000, true).unwrap();
        assert!(moving.starts_with("6.1M"), "speed heading was {moving}");
        assert!(!moving.contains(' '), "Thunder writes 6.1MB/s with no gap");
        assert!(unfinished_heading(0, true).is_some(), "paused tasks show 已暂停");
        assert_eq!(unfinished_heading(0, false), None, "an empty list has no heading");
    }
}
