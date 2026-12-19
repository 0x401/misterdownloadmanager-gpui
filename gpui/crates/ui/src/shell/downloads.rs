//! The download list and what keeps it true: the queue pump, the engine
//! polling, selection, the keyboard, and the properties strip.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use mdm_core::i18n::{self, fmt, t as tr, tn};
use mdm_core::{Pick, Status, Task, ago, bytes, duration, eta, rate};

use crate::assets::icon as paths;
use crate::theme::{Tokens, layout};

use super::overlays::{ChecksumDialog, ConfirmKind};
use super::*;

mod list;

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

/// One grey pill action in the downloads toolbar (全部开始 / 全部暂停 / 按时间排序).
fn pill_button(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    div()
        .id(id)
        .h(px(34.))
        .px(px(14.))
        .ml(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(8.))
        .bg(t.neutral_soft)
        .text_size(rems(0.8125))
        .text_color(t.text_label)
        .when(enabled, |this| {
            this.cursor_pointer().hover(move |s| s.bg(t.track))
        })
        .when(!enabled, |this| this.opacity(0.45))
        .child(img(icon).w(px(18.)).h(px(18.)))
        .child(label)
}

/// A destructive pill action (清空回收站): Thunder writes it in orange-red
/// while keeping the same grey pill.
fn pill_danger_button(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    div()
        .id(id)
        .h(px(34.))
        .px(px(14.))
        .ml(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(8.))
        .bg(t.neutral_soft)
        .text_size(rems(0.8125))
        .text_color(t.danger_action)
        .cursor_pointer()
        .hover(move |s| s.bg(t.track))
        .child(img(icon).w(px(18.)).h(px(18.)))
        .child(label)
}

/// One row of the 已完成 tab's 全部 filter dropdown.
fn done_filter_item(
    shell: Entity<Shell>,
    filter: DoneFilter,
    checked: bool,
    t: Tokens,
) -> AnyElement {
    let mut row = h_flex()
        .id(gpui_kit::SharedString::from(format!("done-filter-{filter:?}")))
        .h(px(40.))
        .px(px(16.))
        .gap(px(8.))
        .items_center()
        .cursor_pointer()
        .rounded(px(6.))
        .mx(px(6.))
        .w_full()
        .hover(move |s| s.bg(t.neutral_soft))
        .child(
            div()
                .w(px(18.))
                .flex()
                .justify_center()
                .flex_shrink_0()
                .when(checked, |this| {
                    this.child(
                        Icon::new(IconName::Check)
                            .with_size(gpui_kit::component::Size::Size(px(16.)))
                            .text_color(t.accent),
                    )
                }),
        )
        .child(
            div()
                .text_size(rems(0.875))
                .text_color(t.text_primary)
                .child(filter.label()),
        )
        .on_click(move |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.done_filter = filter;
                shell.done_filter_open = false;
                shell.sync_selection();
                cx.notify();
            });
        });
    row = row.w_full();
    row.into_any_element()
}

/// One row of the sort dropdown: a blue check on the current choice, then
/// Thunder's label.
fn sort_menu_item(
    shell: Entity<Shell>,
    key: SortKey,
    ascending: bool,
    label: &'static str,
    checked: bool,
    t: Tokens,
) -> AnyElement {
    let mut row = h_flex()
        .id(gpui_kit::SharedString::from(format!(
            "sort-item-{key:?}-{ascending}"
        )))
        .h(px(40.))
        .px(px(16.))
        .gap(px(8.))
        .items_center()
        .cursor_pointer()
        .rounded(px(6.))
        .mx(px(6.))
        .hover(move |s| s.bg(t.neutral_soft))
        .child(div().w(px(18.)).flex().justify_center().flex_shrink_0().when(checked, |this| {
            this.child(
                Icon::new(IconName::Check)
                    .with_size(gpui_kit::component::Size::Size(px(16.)))
                    .text_color(t.accent),
            )
        }))
        .child(
            div()
                .text_size(rems(0.875))
                .text_color(t.text_primary)
                .child(label),
        )
        .on_click(move |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.sort = key;
                shell.descending = !ascending;
                shell.sort_menu_open = false;
                cx.notify();
            });
        });
    row = row.w_full();
    row.into_any_element()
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

/// The peers / trackers / pieces tabs under a torrent's properties.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TorrentTab {
    #[default]
    Files,
    Peers,
    Trackers,
    Pieces,
    General,
}

/// The inspector's retained state. The snapshot comes from the session's own
/// watch thread; this struct only holds what the current frame draws.
#[derive(Default)]
pub(crate) struct TorrentDetails {
    pub(crate) tab: TorrentTab,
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

/// The narrow numeric lanes of the torrent Files tab: file name takes the
/// rest (Size, Done, Priority).
const TORRENT_FILE_SIZE_W: f32 = 4.5;
const TORRENT_FILE_DONE_W: f32 = 3.5;
const TORRENT_FILE_PRIORITY_W: f32 = 4.0;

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
            count: 1,
            files: false,
            finished: 0,
            for_good: false,
            dont_show: false,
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
            }
            slot.retried = 0;
            slot.rate = 0;
            slot.upload_rate = 0;
            slot.connections = 0;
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
        // Started by hand: it no longer waits to start again by itself (#2694),
        // nor for a new address: this try tells if the old one still fails (#1744).
        if let Some(slot) = self.tasks.get_mut(at) {
            slot.retry = None;
            slot.waits_for_address = false;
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
        if task.status.is_active() || task.status == Status::Queued {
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
            open_with(&task.path(), reveal);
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
    /// Delete / Shift+Delete: only settled rows go, and a delete with files
    /// always asks — upstream never moves a file off the disk unasked (#1563).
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
        if files || self.settings.confirm_delete {
            let text = Self::delete_question(count, first);
            let finished = gone
                .iter()
                .filter(|task| task.status == Status::Done)
                .count() as u64;
            self.confirm_delete(text, ids, count, files, finished, window, cx);
        } else {
            self.remove_rows(&ids, cx);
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
        &self,
        failures: Vec<DeleteFailure>,
        window: &mut Window,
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
        window.push_notification(Notification::error(text).title(tr("Delete")), cx);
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
        self.persist();
        cx.notify();
    }
    /// Close the one thing floating over the list, topmost first: the checksum
    /// dialog, the confirm box, then the Add sheet. False when nothing is open.
    pub(crate) fn close_topmost(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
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

        if key == "escape" && self.torrent_panel.is_some() {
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

        // While the Add sheet is open it owns the keys.
        if self.surfaces.add.is_some() {
            match key {
                "escape" => self.close_add(window, cx),
                "enter" => self.confirm_add(window, cx),
                _ => {}
            }
            return;
        }

        // With files picked in the Files tab, Space ticks or unticks them all,
        // F2 renames the one picked file or folder, ⌘A picks them all (#3133,
        // #3069). A pick comes first (a click on a row), so the list's keys
        // keep working when nothing in the tab is picked.
        let files_tab = self.torrent_details.tab == TorrentTab::Files
            && self
                .shown()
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
            ("delete", _) | ("backspace", _) => self.delete_selected(shift, window, cx),
            _ => {}
        }
    }
    pub(crate) fn count(&self, keep: impl Fn(Status) -> bool) -> String {
        self.tasks
            .iter()
            .filter(|t| keep(t.status))
            .count()
            .to_string()
    }
    /// Adds a download to the list. It runs when a slot is free: the list may
    /// hold more downloads than the settings let run at once.
    pub(crate) fn start_download(&mut self, url: String, checksum: String, cx: &mut Context<Self>) {
        // A link from a second launch is one the person added by hand.
        let agent = self.own_user_agent();
        self.queue_download(
            url, checksum, None, None, None, None, None, None, false, None, None, agent, cx,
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
        self.selection.set(id);
        self.tasks.insert(0, row);
        self.persist();
        self.pump(cx);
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
    /// Start a gallery through gallery-dl. Its files land in `folder`; the row
    /// joins the same list and is polled like a video row.
    pub(crate) fn start_gallery(
        &mut self,
        url: String,
        folder: std::path::PathBuf,
        name: String,
        context: mdm_core::gallery::GalleryContext,
        cx: &mut Context<Self>,
    ) {
        let started = self
            .gallery
            .as_ref()
            .and_then(|hub| hub.start(url.clone(), folder.clone(), context, &self.settings));
        let Some(gallery_id) = started else {
            self.video_state =
                tr("gallery-dl is not installed (Add URL with a gallery's address installs it)")
                    .into();
            cx.notify();
            return;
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
                window.push_notification(Notification::error(text).title(tr("Watched folder")), cx);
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
        window: &mut Window,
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
                    window.push_notification(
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
        window.push_notification(Notification::error(text).title(tr("Watched folder")), cx);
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
            .filter(|task| task.status.is_active())
            .count();
        if active >= limit {
            return;
        }

        // High priority first, oldest first within a priority. The list's
        // display sort is separate from the order downloads actually start.
        let mut waiting: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| task.status == Status::Queued && !task.source.is_empty())
            .filter(|(_, task)| !self.jobs().iter().any(|job| job.id() == task.id))
            .map(|(ix, _)| ix)
            .collect();
        waiting.sort_by_key(|ix| {
            let task = &self.tasks[*ix];
            (std::cmp::Reverse(task.priority), task.added, task.id)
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
                ),
            };
            match start_result {
                Ok(job) => {
                    job.set_limit(limit);
                    self.jobs().push(job);
                    self.tasks[ix].status = Status::Connecting;
                    self.tasks[ix].waits_for_address = false;
                    active += 1;
                    started = true;
                }
                Err(why) => {
                    eprintln!("download did not start: {why}");
                    self.tasks[ix].status = Status::Failed;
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
                text.push('\n');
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
                window.push_notification(
                    Notification::info(text).title(tr("Mister Download Manager")),
                    cx,
                );
            }
        }
    }

    /// Show the pop-ups the full-screen window held, once it is back.
    pub(crate) fn flush_held_popups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.held_popups.is_empty() || (self.settings.hold_popups && window.is_fullscreen()) {
            return;
        }
        for text in std::mem::take(&mut self.held_popups) {
            window.push_notification(
                Notification::info(text).title(tr("Mister Download Manager")),
                cx,
            );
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
        if updates.is_empty() {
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
        self.record_stats(&completed_ids, &failed_ids);
        if failed {
            self.play_event_sound(mdm_core::settings::SoundEvent::Failed);
        }
        let finished_now = !completed.is_empty();
        for (id, path) in completed {
            let slot = self.tasks.iter_mut().find(|t| t.id == id);
            if let Some(slot) = slot {
                // The engine reports the saved file; keep the row's name honest.
                if let Some(name) = std::path::Path::new(&path).file_name() {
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
            let _ = this.update_in(cx, |shell, window, cx| {
                let title = tr("Export download list");
                let saved = shell
                    .tasks
                    .iter()
                    .filter(|task| shell.settings.keep_private_downloads || !task.private)
                    .count();
                let text = mdm_core::listbackup::export(&shell.tasks, &shell.settings);
                match std::fs::write(&path, text) {
                    Ok(()) => window.push_notification(
                        Notification::info(mdm_core::listbackup::saved_text(
                            std::path::Path::new(&path),
                            saved,
                        ))
                        .title(title),
                        cx,
                    ),
                    Err(e) => window.push_notification(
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
                    Err(why) => window.push_notification(Notification::error(why).title(title), cx),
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
            window.push_notification(Notification::error(notice).title(tr("Rename")), cx);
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
            .torrent_panel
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

    /// Open the right-hand properties panel on a torrent's Files tab, as
    /// clicking Thunder's "(共 N 个文件)" link does.
    pub(crate) fn open_torrent_panel(
        &mut self,
        task_id: u64,
        job: u64,
        cx: &mut Context<Self>,
    ) {
        self.selection.set(task_id);
        self.torrent_panel = Some(task_id);
        self.torrent_details.tab = TorrentTab::Files;
        self.torrent_details.task_id = Some(task_id);
        self.torrent_details.picked.clear();
        self.torrent_details.anchor = None;
        if job != 0
            && let Some(hub) = &self.torrent
        {
            self.torrent_details.swarm = hub.swarm(job).unwrap_or_default();
        }
        cx.notify();
    }

    /// Close the properties panel and clear the row it selected.
    pub(crate) fn close_torrent_panel(&mut self, cx: &mut Context<Self>) {
        self.torrent_panel = None;
        self.selection.retain(&[]);
        self.torrent_details.task_id = None;
        self.torrent_details.swarm = mdm_core::torrent::Swarm::default();
        self.torrent_details.picked.clear();
        self.torrent_details.anchor = None;
        cx.notify();
    }

    /// The right-hand slide-out properties panel (Files tab), with the dim
    /// veil Thunder lays over the list while it is open.
    fn torrent_panel_overlay(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(task) = self
            .torrent_panel
            .and_then(|id| self.tasks.iter().find(|task| task.id == id))
        else {
            return div().into_any_element();
        };
        let files = &self.torrent_details.swarm.files;
        let count = files.len();
        let close_shell = cx.entity();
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
            .gap(px(12.))
            .items_center()
            .child(
                img(list::icon_for(task))
                    .w(px(42.))
                    .h(px(42.))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rems(0.9375))
                    .font_semibold()
                    .text_color(t.text_primary)
                    .truncate()
                    .child(task.name.clone()),
            );
        let count_text = mdm_core::i18n::integer(count as u64);
        let tab_title = fmt(tr("File list ({n})"), &[("n", &count_text)]);
        let tabs = h_flex()
            .relative()
            .w_full()
            .h(px(44.))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .text_size(rems(0.9375))
                    .font_semibold()
                    .text_color(t.text_primary)
                    .child(tab_title),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(0.))
                    .w(px(28.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(t.text_primary),
            );
        let mut rows: Vec<AnyElement> = Vec::with_capacity(files.len());
        for file in files {
            let pct = if file.size > 0 {
                file.done as f64 / file.size as f64 * 100.0
            } else {
                0.0
            };
            let icon = list::icon_for_name(&file.path).unwrap_or(paths::FIC_UNKNOWN);
            let sub = format!(
                "{}/{} - {} {:.2}%",
                bytes(file.done),
                bytes(file.size),
                tr("Downloaded"),
                pct
            );
            let full_path = task.dir.join(&file.path);
            rows.push(
                h_flex()
                    .w_full()
                    .h(px(62.))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .w(px(18.))
                            .h(px(18.))
                            .flex_shrink_0()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(file.chosen, |this| {
                                this.bg(t.accent).child(
                                    Icon::new(IconName::Check)
                                        .with_size(gpui_kit::component::Size::Size(px(12.)))
                                        .text_color(t.accent_fg),
                                )
                            })
                            .when(!file.chosen, |this| {
                                this.border_1().border_color(t.border_strong)
                            }),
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
                                    .child(file.path.clone()),
                            )
                            .child(
                                div()
                                    .text_size(rems(0.75))
                                    .text_color(t.text_secondary)
                                    .truncate()
                                    .child(sub),
                            ),
                    )
                    .child(
                        div()
                            .id(gpui_kit::SharedString::from(format!(
                                "panel-open-{}",
                                file.index
                            )))
                            .role(Role::Button)
                            .aria_label(tr("Open"))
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
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.neutral_soft))
                            .child(tr("Open"))
                            .on_click(move |_, _, _| {
                                open_with(&full_path, false);
                            }),
                    )
                    .into_any_element(),
            );
        }
        let body = v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .when(files.is_empty(), |this| {
                this.items_center()
                    .justify_center()
                    .child(div().text_color(t.text_tertiary).child(tr("No files")))
            })
            .when(!files.is_empty(), |this| {
                this.child(v_flex().w_full().px(px(20.)).py(px(8.)).children(rows))
            });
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
            .with_animation(
                ("torrent-panel-slide", self.torrent_panel.unwrap_or(0)),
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
                && matches!(task.status, Status::Paused | Status::Failed)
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
        let searching = !self.query.trim().is_empty();
        let query = self.query.trim().to_owned();
        let tabs = self.download_tabs(t, cx);
        let bounds = window.bounds().size;
        let toolbar = self.download_toolbar(t, cx);
        let sort_menu = if self.sort_menu_open && !matches!(view, View::Done) {
            Some(self.sort_menu(t, cx, bounds.width, bounds.height))
        } else {
            None
        };
        let filter_menu = if self.done_filter_open && matches!(view, View::Done) {
            Some(self.done_filter_menu(t, cx, bounds.width))
        } else {
            None
        };
        let hover_tip = self
            .hover_tip
            .as_ref()
            .map(|(text, at)| self.hover_tip_view(t, text, *at));
        let status_header = if matches!(view, View::Trash) {
            tr("Time")
        } else {
            tr("Status")
        };
        let detail = if self.torrent_panel.is_none()
            && self.shown().is_some()
            && self.selection.ids().len() == 1
        {
            Some(self.detail(t, cx))
        } else {
            None
        };
        let panel = if self.torrent_panel.is_some() {
            Some(self.torrent_panel_overlay(t, cx))
        } else {
            None
        };
        let on_key = cx.listener(Self::on_key);
        let list = list::element(
            cx.entity(),
            visible,
            *t,
            searching,
            query,
            view,
            self.dark,
        );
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
                                    .w(layout::SIZE_COL_W)
                                    .flex_shrink_0()
                                    .child(tr("Size")),
                            )
                            .child(
                                div()
                                    .w(layout::STATUS_COL_W)
                                    .flex_shrink_0()
                                    .child(status_header),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .w_full()
                    .track_focus(&self.focus)
                    .on_key_down(on_key)
                    .child(list)
                    .when_some(detail, |this, detail| this.child(detail)),
            )
            .when_some(sort_menu, |this, menu| this.child(menu))
            .when_some(filter_menu, |this, menu| this.child(menu))
            .when_some(hover_tip, |this, tip| this.child(tip))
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
                    View::Trash => String::new(),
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
        let search_icon = if self.dark {
            paths::TOOLBAR_SEARCH_LIGHT
        } else {
            paths::TOOLBAR_SEARCH
        };
        h_flex()
            .w_full()
            .pt(px(46.))
            .pb(px(16.))
            .pl(layout::CONTENT_PAD_X)
            .pr(layout::CONTENT_PAD_R)
            .items_center()
            .child(h_flex().items_center().gap(px(36.)).children(tabs))
            .child(div().flex_1())
            .when(self.search_open, |this| {
                this.child(
                    h_flex()
                        .w(px(190.))
                        .mr(px(10.))
                        .child(Input::new(&self.search).w_full().small()),
                )
            })
            .child(
                div()
                    .id("thunder-search")
                    .w(px(40.))
                    .h(px(40.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        let open = !search_shell.read(cx).search_open;
                        search_shell.update(cx, |shell, cx| {
                            shell.search_open = open;
                            if open {
                                let focus = shell.search.read(cx).focus_handle(cx);
                                window.focus(&focus, cx);
                            } else {
                                shell.query.clear();
                                shell.search.update(cx, |state, cx| {
                                    state.set_value("", window, cx);
                                });
                            }
                            cx.notify();
                        });
                    })
                    .child(img(search_icon).w(px(40.)).h(px(40.))),
            )
            .child(
                div()
                    .id("thunder-new-task")
                    .ml(px(6.))
                    .w(px(40.))
                    .h(px(40.))
                    .flex_shrink_0()
                    .rounded_full()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        plus_shell.update(cx, |shell, cx| shell.open_add(window, cx));
                    })
                    .child(img(paths::TOOLBAR_NEWTASK).w(px(40.)).h(px(40.))),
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
        let has_idle = self
            .tasks
            .iter()
            .any(|task| matches!(task.status, Status::Paused | Status::Failed));
        let has_active = self
            .tasks
            .iter()
            .any(|task| task.status.is_active() || task.status == Status::Queued);
        let heading: Option<AnyElement> = if is_unfinished {
            unfinished_heading(
                self.total_rate(),
                self.tasks.iter().any(|task| task.status != Status::Done),
            )
            .map(|text| {
                div()
                    .text_size(rems(1.75))
                    .font_semibold()
                    .text_color(t.text_label)
                    .child(text)
                    .into_any_element()
            })
        } else if !is_done && !is_trash {
            Some(
                div()
                    .text_size(rems(1.75))
                    .font_semibold()
                    .text_color(t.text_label)
                    .child(view.label())
                    .into_any_element(),
            )
        } else {
            None
        };
        let (start_icon, pause_icon, sort_icon) = if self.dark {
            (
                paths::TOOLBAR_DOWNLOAD_START_LIGHT,
                paths::TOOLBAR_DOWNLOAD_PAUSE_LIGHT,
                paths::TOOLBAR_DOWNLOAD_SORT_LIGHT,
            )
        } else {
            (
                paths::TOOLBAR_DOWNLOAD_START,
                paths::TOOLBAR_DOWNLOAD_PAUSE,
                paths::TOOLBAR_DOWNLOAD_SORT,
            )
        };
        let (filter_icon, clear_icon) = if self.dark {
            (paths::TOOLBAR_FILTER_LIGHT, paths::TOOLBAR_CLEAR_LIGHT)
        } else {
            (paths::TOOLBAR_FILTER, paths::TOOLBAR_CLEAR)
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
                        start_icon,
                        tr("Start all"),
                        has_idle,
                        t,
                    )
                    .on_click(move |_, _, cx| {
                        start_shell.update(cx, |shell, cx| shell.start_all_visible(cx));
                    }),
                )
                .child(
                    pill_button(
                        "download-pause-all",
                        pause_icon,
                        tr("Pause all"),
                        has_active,
                        t,
                    )
                    .on_click(move |_, _, cx| {
                        pause_shell.update(cx, |shell, cx| shell.pause_all_visible(cx));
                    }),
                )
                .child(
                    pill_button("download-sort", sort_icon, sort_label, true, t).on_click(
                        move |_, _, cx| {
                            sort_shell.update(cx, |shell, cx| {
                                shell.sort_menu_open = !shell.sort_menu_open;
                                cx.notify();
                            });
                        },
                    ),
                )
            })
            .when(is_done, |this| {
                this.child(
                    pill_button("done-filter", filter_icon, self.done_filter.label(), true, t).on_click(
                        move |_, _, cx| {
                            filter_shell.update(cx, |shell, cx| {
                                shell.done_filter_open = !shell.done_filter_open;
                                cx.notify();
                            });
                        },
                    ),
                )
                .child(
                    pill_button(
                        "done-clear-invalid",
                        clear_icon,
                        tr("Clear invalid tasks"),
                        true,
                        t,
                    )
                    .on_click(move |_, window, cx| {
                        clear_shell.update(cx, |shell, cx| shell.ask_delete_missing(window, cx));
                    }),
                )
            })
            .when(is_trash, |this| {
                this.child(
                    pill_danger_button(
                        "trash-empty",
                        paths::TOOLBAR_DOWNLOAD_TRASH,
                        tr("Empty recycle bin"),
                        t,
                    )
                    .on_click(move |_, window, cx| {
                        empty_shell.update(cx, |_shell, _cx| {});
                        window.push_notification(
                            Notification::info(tr("The recycle bin is empty")),
                            cx,
                        );
                    }),
                )
                .child(
                    pill_button("trash-sort", sort_icon, sort_label, true, t).on_click(
                        move |_, _, cx| {
                            trash_sort_shell.update(cx, |shell, cx| {
                                shell.sort_menu_open = !shell.sort_menu_open;
                                cx.notify();
                            });
                        },
                    ),
                )
            })
            .into_any_element()
    }
    /// Thunder's sort dropdown, open below the 按时间排序 pill: 按时间 / 按状态 /
    /// 按名称 / 按大小, a divider, then 升序 / 降序 with a blue check on the
    /// current choice.
    fn sort_menu(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let t = *t;
        let entity = cx.entity();
        let width = px(208.);
        let x = window_w - layout::CONTENT_PAD_R - width;
        let y = px(142.);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (key, label) in [
            (SortKey::Added, tr("By time")),
            (SortKey::Status, tr("By status")),
            (SortKey::Name, tr("By name")),
            (SortKey::Size, tr("By size")),
        ] {
            rows.push(sort_menu_item(
                entity.clone(),
                key,
                true,
                label,
                self.sort == key,
                t,
            ));
        }
        let mut last_key = SortKey::Added;
        for key in [SortKey::Added, SortKey::Status, SortKey::Name, SortKey::Size] {
            if self.sort == key {
                last_key = key;
            }
        }
        rows.push(
            div()
                .h(px(1.))
                .mx(px(12.))
                .my(px(6.))
                .bg(t.border)
                .into_any_element(),
        );
        for (ascending, label) in [
            (true, tr("Ascending")),
            (false, tr("Descending")),
        ] {
            rows.push(sort_menu_item(
                entity.clone(),
                last_key,
                ascending,
                label,
                self.descending != ascending,
                t,
            ));
        }
        let panel = v_flex()
            .w(width)
            .py(px(10.))
            .rounded(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(t.border)
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(0.),
                    px(8.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.45 } else { 0.12 }),
                )
                .blur_radius(px(24.))
                .spread_radius(px(0.)),
            ])
            .occlude()
            .children(rows);
        let close_shell = cx.entity();
        deferred(
            anchored().child(
                div()
                    .w(window_w)
                    .h(window_h)
                    .child(
                        div()
                            .size_full()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                close_shell.update(cx, |shell, cx| {
                                    shell.sort_menu_open = false;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        anchored()
                            .position(point(x, y))
                            .anchor(Anchor::TopLeft)
                            .child(panel),
                    ),
            ),
        )
        .into_any_element()
    }
    /// The 已完成 tab's 全部 dropdown, open under the funnel pill: 全部 / 视频 /
    /// 软件 / 种子 / 音乐 / 文档 / 压缩包 with a blue check on the choice.
    fn done_filter_menu(&self, t: &Tokens, cx: &mut Context<Self>, window_w: Pixels) -> AnyElement {
        let t = *t;
        let entity = cx.entity();
        let width = px(180.);
        let extra = ((self.done_filter.label().chars().count() as f32) - 2.0).max(0.0) * 13.0;
        let x = window_w - layout::CONTENT_PAD_R - px(216. + extra);
        let y = px(142.);
        let rows: Vec<AnyElement> = DoneFilter::ALL
            .into_iter()
            .map(|filter| {
                done_filter_item(
                    entity.clone(),
                    filter,
                    self.done_filter == filter,
                    t,
                )
            })
            .collect();
        let panel = v_flex()
            .w(width)
            .py(px(10.))
            .rounded(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(t.border)
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(0.),
                    px(8.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.45 } else { 0.12 }),
                )
                .blur_radius(px(24.))
                .spread_radius(px(0.)),
            ])
            .occlude()
            .children(rows);
        let close_shell = cx.entity();
        deferred(
            anchored().child(
                div()
                    .w(window_w)
                    .child(
                        div()
                            .size_full()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                close_shell.update(cx, |shell, cx| {
                                    shell.done_filter_open = false;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        anchored()
                            .position(point(x, y))
                            .anchor(Anchor::TopLeft)
                            .child(panel),
                    ),
            ),
        )
        .into_any_element()
    }
    /// The little dark bubble naming the row action button under the pointer.
    fn hover_tip_view(&self, t: &Tokens, text: &str, at: Point<Pixels>) -> AnyElement {
        let approx = text
            .chars()
            .map(|c| if c.is_ascii() { 6.5 } else { 13.0 })
            .sum::<f32>()
            + 18.0;
        let x = (at.x - px(approx / 2.0)).max(px(8.));
        let y = (at.y - px(42.)).max(px(8.));
        deferred(
            anchored()
                .position(point(x, y))
                .anchor(Anchor::TopLeft)
                .child(
                    div()
                        .h(px(24.))
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .bg(t.tooltip_bg)
                        .text_size(rems(0.75))
                        .text_color(t.accent_fg)
                        .child(text.to_owned()),
                ),
        )
        .into_any_element()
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
        let tasks: Vec<Task> = ids
            .iter()
            .filter_map(|id| self.tasks.iter().find(|task| task.id == *id).cloned())
            .collect();
        let Some(first) = tasks.first() else {
            cx.notify();
            return;
        };
        match action {
            MenuAction::Open => {
                for task in tasks.iter().filter(|task| task.status == Status::Done) {
                    open_with(&task.path(), false);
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
                    .filter(|task| task.status == Status::Done || task.torrent_id.is_some())
                {
                    open_with(&task.path(), true);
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
            MenuAction::CopyAllAddresses => {
                let text = mdm_core::transfer::export_text(&self.tasks);
                if !text.is_empty()
                    && let Ok(mut clipboard) = arboard::Clipboard::new()
                    && clipboard.set_text(text).is_ok()
                {
                    window
                        .push_notification(Notification::info(tr("Copied to the clipboard.")), cx);
                }
            }
            MenuAction::ImportClipboard => {
                self.open_clipboard_import(crate::shell::read_clipboard(), window, cx);
            }
            MenuAction::ExportListBackup => {
                self.export_list_backup(window, cx);
            }
            MenuAction::ImportListBackup => {
                self.import_list_backup(window, cx);
            }
            MenuAction::ExportUnfinished => {
                self.open_unfinished_export(first.id, window, cx);
            }
            MenuAction::ImportUnfinished => {
                self.import_unfinished(window, cx);
            }
            MenuAction::SaveTorrent => {
                self.save_torrent_file(&first, window, cx);
            }
            MenuAction::ShareLimits => {
                self.open_share_limits(first.id, window, cx);
            }
            MenuAction::DeleteMissing => self.ask_delete_missing(window, cx),
            MenuAction::Trash => self.ask_delete(ids, true, window, cx),
            MenuAction::Remove => self.ask_delete(ids, false, window, cx),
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
            window.push_notification(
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
                    window.push_notification(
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
                window.push_notification(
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
        &self,
        file_name: &str,
        why: &mdm_core::video::NoPreview,
        window: &mut Window,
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
        window.push_notification(Notification::error(reason).title(tr("Preview")), cx);
    }

    /// Torrent → Save .torrent file as... (#2813): the `.torrent` MDM keeps for
    /// the torrent, written where the system's save dialog says, named after the
    /// torrent. Upstream keeps the bytes whole in hand, so choosing MDM's own
    /// kept file rewrites it rather than emptying it.
    fn save_torrent_file(&mut self, task: &Task, window: &mut Window, cx: &mut Context<Self>) {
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
            window.push_notification(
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
            window.push_notification(
                Notification::info(tr("No missing downloads found.")).title(tr("Delete Missing")),
                cx,
            );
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
            .filter(|task| task.status == Status::Done)
            .filter(|task| !task.path().exists())
            .collect()
    }
    /// The selected download's properties, as a strip along the bottom of the
    /// list: what it is and how its segments stand on the left, its numbers in
    /// columns on the right.
    pub(crate) fn detail(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let body = self.shown().map(|task| self.detail_body(t, task, cx));
        v_flex()
            .w_full()
            .flex_shrink_0()
            // One fixed height for every selected row and every details tab:
            // changing tab or window width never resizes the list above it.
            .h(rems(21.0))
            .overflow_hidden()
            .border_t_1()
            .border_color(t.border)
            .bg(t.surface)
            .px_4()
            .py_3()
            .gap_2()
            .when_some(body, |this, body| this.child(body))
            .into_any_element()
    }
    /// The torrent's own tabs, in the same properties area as its size and
    /// speed. `TabBar` owns selection, keyboard navigation and focus; the body
    /// only reads the snapshot the shell refreshed on this tick.
    fn torrent_detail_view(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.torrent_details.tab;
        let tabs = TabBar::new("torrent-detail-tabs")
            .outline()
            .small()
            .child(Tab::new().small().label(tr("Files")))
            .child(Tab::new().small().label(tr("Peers")))
            .child(Tab::new().small().label(tr("Trackers")))
            .child(Tab::new().small().label(tr("Pieces")))
            .child(Tab::new().small().label(tr("General")))
            .selected_index(match tab {
                TorrentTab::Files => 0,
                TorrentTab::Peers => 1,
                TorrentTab::Trackers => 2,
                TorrentTab::Pieces => 3,
                TorrentTab::General => 4,
            })
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.torrent_details.tab = match *ix {
                    1 => TorrentTab::Peers,
                    2 => TorrentTab::Trackers,
                    3 => TorrentTab::Pieces,
                    4 => TorrentTab::General,
                    _ => TorrentTab::Files,
                };
                cx.notify();
            }));
        let body = match tab {
            TorrentTab::Files => self.torrent_files(t, cx),
            TorrentTab::Peers => self.torrent_peers(t, cx),
            TorrentTab::Trackers => self.torrent_trackers(t, cx),
            TorrentTab::Pieces => self::torrent_pieces(t, &self.torrent_details),
            TorrentTab::General => match self.shown() {
                Some(task) => torrent_general(t, task, &self.torrent_details, &self.settings),
                None => div().into_any_element(),
            },
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .overflow_hidden()
            .border_t_1()
            .border_color(t.border)
            .pt_2()
            .child(tabs)
            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(body))
            .into_any_element()
    }

    /// The torrent's files, as upstream's Files tab lists them: a tick to
    /// download one, its size, how much of it is there (or `Skipped`), and its
    /// priority (#2738). A folder row sets every file in it at once; rows
    /// pick several files (#3133) — a click, ⌘-click, Shift-click, ⌘A — and
    /// Space ticks or unticks them all; the right-click menu sets their
    /// priority and renames a file or folder also on disk (#3069).
    fn torrent_files(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(task) = self.shown() else {
            return div().into_any_element();
        };
        let job = task.torrent_id.unwrap_or(0);
        let row = task.id;
        let levels = task.torrent_priorities.clone();
        let files = &self.torrent_details.swarm.files;
        if files.is_empty() {
            return div().into_any_element();
        }
        let picked: Vec<usize> = self.torrent_details.picked.clone();
        let multiple = files.len() > 1;
        // The displayed order of the files, for a Shift-click's range.
        let mut folders: Vec<String> = Vec::new();
        for file in files {
            let path = file.path.replace('\\', "/");
            let parts: Vec<&str> = path.split('/').collect();
            for depth in 1..parts.len() {
                let folder = parts[..depth].join("/");
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
        }
        let mut order: Vec<usize> = files
            .iter()
            .filter(|file| !file.path.contains(['/', '\\']))
            .map(|file| file.index)
            .collect();
        for folder in &folders {
            let prefix = format!("{folder}/");
            for file in files {
                let path = file.path.replace('\\', "/");
                if let Some(parent) = path.rsplit_once('/').map(|(parent, _)| parent) {
                    let _ = &prefix;
                    if parent == folder {
                        order.push(file.index);
                    }
                }
            }
        }
        let head = h_flex()
            .gap_3()
            .px_2()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(div().flex_1().child(tr("File")))
            .child(
                div()
                    .w(rems(TORRENT_FILE_SIZE_W))
                    .text_right()
                    .child(tr("Size")),
            )
            .child(
                div()
                    .w(rems(TORRENT_FILE_DONE_W))
                    .text_right()
                    .child(tr("Done")),
            )
            .child(
                div()
                    .w(rems(TORRENT_FILE_PRIORITY_W))
                    .text_right()
                    .child(tr("Priority")),
            );
        let mut rows = v_flex().gap_0p5();
        // Files under no folder first (a single file, or loose files).
        for index in &order {
            if let Some(file) = files
                .iter()
                .find(|file| file.index == *index && !file.path.contains(['/', '\\']))
            {
                let entry = self.file_row(
                    t, cx, row, job, file, index, &levels, &picked, &order, multiple,
                );
                rows = rows.child(entry);
            }
        }
        for folder in &folders {
            rows = rows.child(self.folder_row(t, cx, row, job, folder, &levels, &picked, multiple));
            let prefix = format!("{folder}/");
            for file in files {
                let path = file.path.replace('\\', "/");
                let parent = path
                    .rsplit_once('/')
                    .map(|(parent, _)| parent)
                    .unwrap_or("");
                if parent == folder {
                    let entry = self.file_row(
                        t,
                        cx,
                        row,
                        job,
                        file,
                        &file.index,
                        &levels,
                        &picked,
                        &order,
                        multiple,
                    );
                    rows = rows.child(entry);
                }
            }
            let _ = prefix;
        }
        v_flex().gap_1().child(head).child(rows).into_any_element()
    }

    /// A folder row in the Files tab (#2908, #3069): a click picks every file
    /// in it, the menu sets all their priorities or renames the folder on disk.
    #[allow(clippy::too_many_arguments)]
    fn folder_row(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
        row: u64,
        job: u64,
        folder: &str,
        levels: &[u8],
        picked: &[usize],
        multiple: bool,
    ) -> AnyElement {
        use mdm_core::torrent::FilePriority;
        let files = &self.torrent_details.swarm.files;
        let names: Vec<(usize, String)> = files
            .iter()
            .map(|file| (file.index, file.path.replace('\\', "/")))
            .collect();
        let members = mdm_core::torrent::files_in_folder(&names, folder);
        let all_picked = !members.is_empty() && members.iter().all(|index| picked.contains(index));
        let members_for_click = members.clone();
        let members_for_right = members.clone();
        let first = members.first().copied();
        let depth = folder.split('/').count().saturating_sub(1);
        let old = folder.rsplit('/').next().unwrap_or(folder).to_owned();
        let files_for_menu: Vec<mdm_core::torrent::SwarmFile> = files.clone();
        let levels_owned = levels.to_vec();
        let menu_targets = members.clone();
        let shell = cx.entity();
        let folder_owned = folder.to_owned();
        h_flex()
            .id(ElementId::Name(
                format!("torrent-folder-{row}-{folder_owned}").into(),
            ))
            .gap_3()
            .px_2()
            .py_1()
            .rounded(layout::RADIUS_SM)
            .when(all_picked, |el| el.bg(t.accent_soft))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, _window, cx| {
                    if !members_for_right
                        .iter()
                        .all(|index| this.torrent_details.picked.contains(index))
                    {
                        this.torrent_details.picked = members_for_right.clone();
                        this.torrent_details.anchor = members_for_right.first().copied();
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                let toggle = modifiers.platform || modifiers.control;
                if toggle {
                    for index in &members_for_click {
                        if let Some(at) = this
                            .torrent_details
                            .picked
                            .iter()
                            .position(|each| each == index)
                        {
                            this.torrent_details.picked.remove(at);
                        } else {
                            this.torrent_details.picked.push(*index);
                        }
                    }
                } else {
                    this.torrent_details.picked = members_for_click.clone();
                }
                this.torrent_details.anchor = members_for_click.first().copied();
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .cursor_context_menu()
            .context_menu(move |menu, _window, _app| {
                let mut menu = menu;
                for each in FilePriority::ALL {
                    let all_same = menu_targets.iter().all(|index| {
                        let chosen = files_for_menu
                            .iter()
                            .find(|file| file.index == *index)
                            .is_some_and(|file| file.chosen);
                        if each == FilePriority::Skip {
                            !chosen
                        } else {
                            chosen && mdm_core::torrent::level_at(&levels_owned, *index) == each
                        }
                    });
                    let shell = shell.clone();
                    let targets = menu_targets.clone();
                    menu = menu.item(
                        PopupMenuItem::new(priority_label(each))
                            .checked(all_same)
                            .on_click(move |_, _, app| {
                                let shell = shell.clone();
                                let targets = targets.clone();
                                app.update_entity(&shell, |shell, cx| {
                                    shell.set_files_priority(row, job, &targets, each, cx)
                                });
                            }),
                    );
                }
                if multiple && let Some(index) = first {
                    let shell = shell.clone();
                    let old = old.clone();
                    menu = menu
                        .separator()
                        .item(PopupMenuItem::new(tr("Rename...")).on_click(
                            move |_, window, app| {
                                let shell = shell.clone();
                                let old = old.clone();
                                shell.update(app, |shell, cx| {
                                    shell.open_rename_torrent_file(
                                        job, index, depth, &old, window, cx,
                                    );
                                });
                            },
                        ));
                }
                menu
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .child(format!("{folder}/")),
            )
            .child(div().text_xs().text_color(t.text_tertiary).child(tn(
                members.len() as u64,
                "{n} file",
                "{n} files",
            )))
            .into_any_element()
    }

    /// One file's row in the Files tab (#3133): click picks it (⌘ toggles,
    /// Shift takes the run), right-click sets the picked files' priority or
    /// renames the file.
    #[allow(clippy::too_many_arguments)]
    fn file_row(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
        row: u64,
        job: u64,
        file: &mdm_core::torrent::SwarmFile,
        index: &usize,
        levels: &[u8],
        picked: &[usize],
        order: &[usize],
        multiple: bool,
    ) -> AnyElement {
        use mdm_core::torrent::FilePriority;
        let index = *index;
        let chosen = file.chosen;
        let priority = mdm_core::torrent::level_at(levels, index);
        let is_picked = picked.contains(&index);
        let done = if !chosen {
            tr("Skipped").to_owned()
        } else if file.size == 0 {
            i18n::percent(1.0, 0)
        } else {
            i18n::percent(file.done as f64 / file.size as f64, 0)
        };
        let label = if chosen {
            priority_label(priority)
        } else {
            tr("Skip").to_owned()
        };
        let others: Vec<usize> = self
            .torrent_details
            .swarm
            .files
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != index && file.chosen)
            .map(|(_, f)| f.index)
            .collect();
        let _ = others;
        let files = &self.torrent_details.swarm.files;
        let path = file.path.replace('\\', "/");
        let leaf_depth = path.split('/').count().saturating_sub(1);
        let old = path.rsplit('/').next().unwrap_or(&path).to_owned();
        let shell = cx.entity();
        let files_for_menu = files.clone();
        let levels_owned = levels.to_vec();
        let order_owned = order.to_vec();
        let picked_owned = picked.to_vec();
        let current_chosen = chosen;
        h_flex()
            .id(ElementId::Name(
                format!("torrent-file-row-{row}-{index}").into(),
            ))
            .gap_3()
            .px_2()
            .py_1()
            .rounded(layout::RADIUS_SM)
            .when(is_picked, |el| el.bg(t.accent_soft))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, _window, cx| {
                    if !this.torrent_details.picked.contains(&index) {
                        this.torrent_details.picked = vec![index];
                        this.torrent_details.anchor = Some(index);
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                let shift = modifiers.shift;
                let toggle = modifiers.platform || modifiers.control;
                let Some(at) = order_owned.iter().position(|each| *each == index) else {
                    return;
                };
                if shift {
                    let anchor = this
                        .torrent_details
                        .anchor
                        .and_then(|anchor| order_owned.iter().position(|each| *each == anchor))
                        .unwrap_or(at);
                    let (lo, hi) = (anchor.min(at), anchor.max(at));
                    let picked = &mut this.torrent_details.picked;
                    for each in &order_owned[lo..=hi] {
                        if !picked.contains(each) {
                            picked.push(*each);
                        }
                    }
                } else if toggle {
                    let picked = &mut this.torrent_details.picked;
                    if let Some(pos) = picked.iter().position(|each| *each == index) {
                        picked.remove(pos);
                    } else {
                        picked.push(index);
                    }
                } else {
                    this.torrent_details.picked = vec![index];
                }
                this.torrent_details.anchor.get_or_insert(index);
                if !shift {
                    this.torrent_details.anchor = Some(index);
                }
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .cursor_context_menu()
            .context_menu(move |menu, _window, _app| {
                let mut menu = menu;
                let menu_targets = if picked_owned.contains(&index) {
                    picked_owned.clone()
                } else {
                    vec![index]
                };
                for each in FilePriority::ALL {
                    let all_same = menu_targets.iter().all(|target| {
                        let chosen = files_for_menu
                            .iter()
                            .find(|file| file.index == *target)
                            .is_some_and(|file| file.chosen);
                        if each == FilePriority::Skip {
                            !chosen
                        } else {
                            chosen && mdm_core::torrent::level_at(&levels_owned, *target) == each
                        }
                    });
                    let shell = shell.clone();
                    let targets = menu_targets.clone();
                    menu = menu.item(
                        PopupMenuItem::new(priority_label(each))
                            .checked(all_same)
                            .on_click(move |_, _, app| {
                                let shell = shell.clone();
                                let targets = targets.clone();
                                app.update_entity(&shell, |shell, cx| {
                                    shell.set_files_priority(row, job, &targets, each, cx)
                                });
                            }),
                    );
                }
                let can_rename = multiple && menu_targets.len() == 1;
                if can_rename {
                    let shell = shell.clone();
                    let old = old.clone();
                    menu = menu
                        .separator()
                        .item(PopupMenuItem::new(tr("Rename...")).on_click(
                            move |_, window, app| {
                                let shell = shell.clone();
                                let old = old.clone();
                                shell.update(app, |shell, cx| {
                                    shell.open_rename_torrent_file(
                                        job, index, leaf_depth, &old, window, cx,
                                    );
                                });
                            },
                        ));
                }
                let _ = current_chosen;
                menu
            })
            .child(
                div().flex_1().min_w_0().child(
                    Checkbox::new(ElementId::Name(
                        format!("torrent-file-{row}-{index}").into(),
                    ))
                    .w_full()
                    .tooltip(file.path.clone())
                    .child(div().w_full().min_w_0().truncate().child(file.path.clone()))
                    .checked(chosen)
                    .small()
                    .on_change(cx.listener(
                        move |this, on: &bool, window, cx| {
                            let files = &this.torrent_details.swarm.files;
                            let mut next: Vec<usize> =
                                files.iter().filter(|f| f.chosen).map(|f| f.index).collect();
                            if *on {
                                if !next.contains(&index) {
                                    next.push(index);
                                }
                            } else {
                                next.retain(|each| *each != index);
                                if next.is_empty() {
                                    // A torrent of nothing can't be downloaded:
                                    // keep the last file ticked.
                                    return;
                                }
                                this.set_files_levels(row, &[index], FilePriority::Skip);
                            }
                            let reopened = this.apply_files_choice(row, next, cx);
                            if reopened {
                                window.push_notification(
                                    Notification::info(tr(
                                        "No longer complete: Resume downloads the files ticked now",
                                    )),
                                    cx,
                                );
                            }
                        },
                    )),
                ),
            )
            .child(
                div()
                    .w(rems(TORRENT_FILE_SIZE_W))
                    .text_right()
                    .text_color(t.text_secondary)
                    .child(bytes(file.size)),
            )
            .child(div().w(rems(TORRENT_FILE_DONE_W)).text_right().child(done))
            .child(
                div()
                    .w(rems(TORRENT_FILE_PRIORITY_W))
                    .text_right()
                    .text_color(if priority == FilePriority::Normal && chosen {
                        t.text_tertiary
                    } else {
                        t.text_secondary
                    })
                    .child(label),
            )
            .into_any_element()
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
            if chosen.is_empty() {
                // A torrent of nothing can't be downloaded: keep the last
                // file ticked, as the box does.
                return;
            }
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
            if chosen.is_empty() {
                return;
            }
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

    pub(crate) fn detail_body(
        &self,
        t: &Tokens,
        task: &Task,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = task
            .size
            .map(bytes)
            .unwrap_or_else(|| tr("size unknown").into());
        let cells = 12;
        // Each cell covers one slice of the file. Fill it by how much of that
        // slice the engine's segments have actually downloaded, so a row with
        // two fast pieces and two slow ones reads as two full and two short
        // bars — not as one even block of colour.
        let fills = task.segment_fills(cells);
        let host = if task.host.is_empty() {
            "—".to_string()
        } else {
            task.host.clone()
        };
        let active = task.status.is_active();
        let is_torrent = task.torrent_id.is_some() || task.torrent_hash.is_some();
        let status = task
            .retry_text(std::time::Instant::now())
            .unwrap_or_else(|| super::widgets::status_look(t, task.status).0.to_owned());
        let left = task
            .size
            .and_then(|size| eta(size.saturating_sub(task.done), task.rate))
            .unwrap_or_else(|| "—".to_owned());

        // The left block: what the file is, and how its pieces stand.
        let identity = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .gap_1()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .child(task.name.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(format!("{size} · {host}")),
            )
            .when_some(task.error.clone(), |this, error| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(t.danger)
                        .child(error),
                )
            })
            .child(
                v_flex()
                    .gap_1()
                    .child(h_flex().gap_0p5().children((0..cells).map(move |i| {
                        div()
                            .flex_1()
                            .h(rems(0.625))
                            .rounded(layout::RADIUS_SM)
                            .bg(t.track)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fills[i]))
                                    .rounded(layout::RADIUS_SM)
                                    .bg(t.accent),
                            )
                    }))),
            )
            .when(is_torrent, |this| {
                this.child(self.torrent_detail_view(t, cx))
            });

        // The right block: the numbers, three to a row (four for a torrent,
        // whose upload speed sits beside its download speed), sharing the
        // panel's width equally with the left block.
        let connection_text = if active {
            format!("{} / {}", task.connections, task.connections_max)
        } else if let Some((now, max)) = task.connections_now(self.settings.connections()) {
            format!("{now} / {max}")
        } else {
            "—".to_string()
        };
        let mut numbers = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .gap_1()
            .overflow_y_scrollbar();
        let mut first_row = h_flex()
            .gap_6()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(field(t, tr("Connection"), connection_text)),
            )
            .child(div().flex_1().min_w_0().child(field(
                t,
                tr("Transfer rate"),
                if active {
                    rate(task.rate)
                } else {
                    "—".to_string()
                },
            )));
        if is_torrent {
            first_row = first_row.child(div().flex_1().min_w_0().child(field(
                t,
                tr("Upload speed"),
                if active && task.upload_rate > 0 {
                    rate(task.upload_rate)
                } else {
                    "—".to_string()
                },
            )));
        }
        first_row = first_row.child(div().flex_1().min_w_0().child(field(
            t,
            tr("Downloaded"),
            bytes(task.done),
        )));
        numbers = numbers.child(first_row);
        numbers = numbers.child(
            h_flex()
                .gap_6()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(field(t, tr("Status"), status.to_owned())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(field(t, tr("File size"), size.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(field(t, tr("Time left"), left)),
                ),
        );
        numbers = numbers.child(
            h_flex()
                .gap_6()
                .child(div().flex_1().min_w_0().child(field(
                    t,
                    tr("Category"),
                    task.category.label().to_string(),
                )))
                .child(div().flex_1().min_w_0().child(field(
                    t,
                    i18n::tc("column", "Added"),
                    if task.added == 0 {
                        // Written before rows carried a date.
                        "—".to_string()
                    } else {
                        ago(task.added)
                    },
                )))
                .child(div().flex_1().min_w_0().child(field(
                    t,
                    tr("Save to"),
                    task.dir.display().to_string(),
                ))),
        );
        numbers = numbers.child(field(
            t,
            tr("Address"),
            if task.source.is_empty() {
                "—".to_owned()
            } else {
                shorten(&task.source, 72)
            },
        ));
        // A finished download's time taken and average speed (#2433), when
        // they are known: the properties window's Time taken / Average speed.
        if task.status == Status::Done
            && let Some(time) = task.time_taken()
        {
            let average = task
                .average_rate()
                .map(|bps| rate(bps.round() as u64))
                .unwrap_or_else(|| "—".to_owned());
            numbers = numbers.child(
                h_flex()
                    .gap_6()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field(t, tr("Time taken"), time)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field(t, tr("Average speed"), average)),
                    ),
            );
        }
        numbers = numbers.child(field(
            t,
            tr("Resume capability"),
            if task.torrent_id.is_some() {
                tr("Yes").to_owned()
            } else {
                "—".to_owned()
            },
        ));
        numbers = numbers.child(
            v_flex()
                .gap_1()
                .child(div().text_xs().text_color(t.text_tertiary).child(fmt(
                    tr("Speed Limiter: {limit} per download"),
                    &[(
                        "limit",
                        &if task.speed_limit > 0 {
                            data(format!("{} MB/s", task.speed_limit / 1_000_000))
                        } else {
                            tr("Follow the global limit").to_owned()
                        },
                    )],
                )))
                .child(
                    h_flex().gap_1().children(
                        [0, 1_000_000, 5_000_000, 10_000_000]
                            .into_iter()
                            .map(|bytes| self.row_limit_choice(t, task.id, bytes, cx))
                            .collect::<Vec<_>>(),
                    ),
                ),
        );
        numbers = numbers.when(!task.checksum.is_empty(), |this| {
            this.child(field(t, tr("Checksum"), shorten(&task.checksum, 40)))
        });
        numbers = numbers.when_some(task.extract.clone(), |this, note| {
            let color = if note.starts_with(tr("Couldn't extract")) {
                t.danger
            } else {
                t.success
            };
            this.child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Extract")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(color)
                            .child(note),
                    ),
            )
        });
        h_flex()
            .h_full()
            .min_h_0()
            .items_start()
            .gap_6()
            .child(identity)
            .child(numbers)
            .into_any_element()
    }
}

/// The torrent's General tab: the properties upstream's window lists.
fn torrent_general(
    t: &Tokens,
    task: &Task,
    detail: &TorrentDetails,
    settings: &mdm_core::Settings,
) -> AnyElement {
    let swarm = &detail.swarm;
    let have = swarm.pieces.iter().filter(|on| **on).count();
    let ratio = if swarm.done > 0 {
        format!("{:.2}", swarm.uploaded as f64 / swarm.done as f64)
    } else {
        "—".to_owned()
    };
    let rows = vec![
        (
            tr("Info hash"),
            task.torrent_hash.clone().unwrap_or_else(|| "—".to_owned()),
        ),
        (
            tr("Pieces"),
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
            tr("Peers"),
            fmt(
                tr("{live} connected, {known} known"),
                &[
                    ("live", &data(swarm.peers.len())),
                    ("known", &data(swarm.peers_seen)),
                ],
            ),
        ),
        (
            tr("Upload speed"),
            if task.upload_rate > 0 {
                rate(task.upload_rate)
            } else {
                "—".to_owned()
            },
        ),
        (tr("Sent"), bytes(swarm.uploaded)),
        (tr("Share ratio"), ratio),
        (
            tr("Shared for"),
            duration(swarm.shared_secs.saturating_mul(1_000)),
        ),
        (tr("Saved in"), task.dir.display().to_string()),
        (
            tr("Sharing"),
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
    ];
    let mut list = v_flex().gap_1();
    for (label, value) in rows {
        list = list.child(field(t, label, value));
    }
    list.into_any_element()
}

impl Shell {
    /// The peers librqbit is connected to, as upstream's Peers tab shows them,
    /// with Ban this peer on a row's menu and Add peers... over the list (#3071).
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
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(t.text_tertiary)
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
                .gap_1()
                .child(header)
                .child(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(tr("No peers yet")),
                )
                .into_any_element();
        }
        let head = h_flex()
            .gap_3()
            .px_2()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(div().w(rems(16.0)).child(tr("Address")))
            .child(div().w(rems(12.0)).child(tr("Client")))
            // The original's narrow column: Yes, or nothing for a plain connection.
            .child(div().w(rems(5.0)).child(tr("Encrypted")))
            .child(div().flex_1().child(tr("Received")))
            .child(div().w(rems(7.0)).text_right().child(tr("Sent")));
        let mut rows = v_flex().gap_0p5();
        for peer in &swarm.peers {
            let addr = peer.addr.clone();
            let shell = shell.clone();
            rows = rows.child(
                h_flex()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .rounded(layout::RADIUS_SM)
                    .cursor_context_menu()
                    .context_menu(move |menu, _window, _app| {
                        let shell = shell.clone();
                        let addr = addr.clone();
                        menu.item(PopupMenuItem::new(tr("Ban this peer")).on_click(
                            move |_, _window, app| {
                                let shell = shell.clone();
                                let addr = addr.clone();
                                let _ = shell.update(app, |shell, cx| {
                                    shell.ban_peer_address(id, &addr, cx);
                                });
                            },
                        ))
                    })
                    .child(
                        div()
                            .w(rems(16.0))
                            .min_w_0()
                            .truncate()
                            .child(peer.addr.clone()),
                    )
                    .child(
                        div()
                            .w(rems(12.0))
                            .min_w_0()
                            .truncate()
                            .text_color(t.text_secondary)
                            .child(peer_client(peer)),
                    )
                    .child(
                        div()
                            .w(rems(5.0))
                            .text_color(t.text_secondary)
                            .child(if peer.encrypted { tr("Yes") } else { "" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(bytes(peer.fetched)),
                    )
                    .child(div().w(rems(7.0)).text_right().child(bytes(peer.uploaded))),
            );
        }
        v_flex()
            .gap_1()
            .child(header)
            .child(head)
            .child(rows)
            .into_any_element()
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
                    .px_2()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("Tracker")),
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
                        .px_2()
                        .text_xs()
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
                    .px_2()
                    .py_1()
                    .rounded(layout::RADIUS_SM)
                    .cursor_context_menu()
                    .context_menu(move |menu, _window, _app| {
                        let edit_shell = shell.clone();
                        let remove_shell = shell.clone();
                        let edit_tracker = tracker.clone();
                        let remove_tracker = tracker.clone();
                        menu.item(PopupMenuItem::new(tr("Edit tracker")).on_click(
                            move |_, window, app| {
                                let shell = edit_shell.clone();
                                let tracker = edit_tracker.clone();
                                let _ = shell.update(app, |shell, cx| {
                                    shell.open_edit_tracker(id, &tracker, window, cx);
                                });
                            },
                        ))
                        .item(
                            PopupMenuItem::new(tr("Remove tracker")).on_click(
                                move |_, _window, app| {
                                    let shell = remove_shell.clone();
                                    let tracker = remove_tracker.clone();
                                    let _ = shell.update(app, |shell, cx| {
                                        shell.open_remove_tracker(id, &tracker, cx);
                                    });
                                },
                            ),
                        )
                    })
                    .child(div().min_w_0().truncate().child(shown_tracker)),
            );
        }
        v_flex()
            .gap_1()
            .child(header)
            .child(rows)
            .into_any_element()
    }
}

/// A compact piece map plus the same have / some / missing distinction the
/// progress window uses. The bar folds many pieces into each square, so it
/// stays one readable row even for a large torrent.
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
    // Upstream's Pieces tab: a grid about 70 squares wide, filling several
    // rows before folding more pieces into each square.
    const COLUMNS: usize = 72;
    const ROWS: usize = 10;
    let states = piece_columns(pieces, COLUMNS * ROWS);
    let mut grid = v_flex().gap_0p5();
    for row in states.chunks(COLUMNS) {
        let mut line = h_flex().gap_0p5();
        for state in row {
            let color = match *state {
                2 => t.success,
                1 => t.accent_soft,
                _ => t.track,
            };
            line = line.child(
                div()
                    .w(rems(0.375))
                    .h(rems(0.375))
                    .rounded(layout::RADIUS_SM)
                    .bg(color),
            );
        }
        grid = grid.child(line);
    }
    let legend_item = |color, label: &'static str| {
        h_flex()
            .gap_1()
            .child(div().w(rems(0.5)).h(rems(0.5)).rounded_full().bg(color))
            .child(tr(label))
    };
    v_flex()
        .gap_2()
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .gap_3()
                .child(div().text_xs().text_color(t.text_secondary).child(summary))
                .child(
                    h_flex()
                        .gap_3()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(legend_item(t.success, "Have"))
                        .child(legend_item(t.accent_soft, "Some"))
                        .child(legend_item(t.track, "Missing")),
                ),
        )
        .child(grid)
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
