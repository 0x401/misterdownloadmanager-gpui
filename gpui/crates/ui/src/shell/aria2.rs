//! Answers to the aria2-compatible RPC's questions.
//!
//! The listener is process-wide (`mdm-core::aria2`); the one list in this
//! window is the only source of truth for downloads. A question arrives over
//! the command channel, is answered on the shell's tick, and goes back as one
//! JSON line in the shape upstream's `mdm-ipc::aria2::Answer` defines.

use std::collections::VecDeque;

use gpui_kit::*;
use mdm_ipc::aria2::{Act, Acted, Add, Answer, Ask, Change, Global, Row, Snapshot, TorrentRow};

use super::Shell;

/// A magnet or `.torrent` an aria2 program added while its files were looked
/// up. Kept here rather than in the Add sheet because no window is involved.
pub(crate) struct Pending {
    pub(crate) gid: String,
    pub(crate) url: String,
    pub(crate) name: String,
    pub(crate) dir: std::path::PathBuf,
    pub(crate) probe: mdm_core::torrent::Probe,
    pub(crate) files: Option<Vec<usize>>,
    pub(crate) pause: bool,
}

/// Remember a finished row aria2's programs removed or forgot, as aria2 does
/// until `purgeDownloadResult`. Kept in memory only.
fn keep(queue: &mut VecDeque<Row>, mut row: Row) {
    row.status = "removed".into();
    row.id = None;
    row.speed = 0;
    row.up_speed = 0;
    row.connections = 0;
    queue.push_back(row);
    while queue.len() > 1000 {
        queue.pop_front();
    }
}

fn aria2_status(task: &mdm_core::Task) -> &'static str {
    match task.status {
        mdm_core::Status::Running | mdm_core::Status::Connecting => "active",
        mdm_core::Status::Queued => "waiting",
        mdm_core::Status::Paused => "paused",
        mdm_core::Status::Done => "complete",
        mdm_core::Status::Failed => "error",
    }
}

/// A name safe to use on disk, from aria2's `out` option.
fn safe_name(name: &str) -> String {
    let name = name.trim().replace(['\\', '/'], "_");
    name.chars()
        .filter(|c| !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect::<String>()
        .trim_matches('.')
        .to_owned()
}

impl Shell {
    /// The shell's answer to one aria2 RPC question.
    pub(crate) fn aria2_answer(&mut self, ask: &Ask, cx: &mut Context<Self>) -> String {
        let answer = if !self.settings.aria2_on {
            Answer::Error("the aria2 RPC is off in MDM".into())
        } else {
            match ask {
                Ask::List => Answer::Snapshot(self.aria2_snapshot()),
                Ask::Add(add) => self.aria2_add(add, cx),
                Ask::Act { act, gids } => self.aria2_act(*act, gids, cx),
                Ask::Change { gid, change } => self.aria2_change(gid.as_deref(), change, cx),
            }
        };
        serde_json::to_string(&answer).unwrap_or_default()
    }

    fn aria2_gid(task: &mdm_core::Task) -> String {
        task.aria2_gid
            .clone()
            .unwrap_or_else(|| mdm_ipc::aria2::gid_of(task.id))
    }

    fn aria2_gid_taken(&self, gid: &str) -> bool {
        self.tasks.iter().any(|t| Self::aria2_gid(t) == gid)
            || self.aria2_pending.iter().any(|p| p.gid == gid)
            || self.aria2_removed.iter().any(|r| r.gid == gid)
            || self.aria2_failed.iter().any(|r| r.gid == gid)
    }

    /// Every download as aria2's programs see it, plus the global numbers.
    fn aria2_snapshot(&self) -> Snapshot {
        let mut rows: Vec<Row> = self
            .tasks
            .iter()
            .filter(|task| !task.private && !self.aria2_hidden.contains(&task.id))
            .map(|task| Row {
                gid: Self::aria2_gid(task),
                id: Some(task.id),
                status: aria2_status(task).into(),
                uri: task.source.clone(),
                dir: task.dir.to_string_lossy().into_owned(),
                path: task.path().to_string_lossy().into_owned(),
                name: task.name.clone(),
                total: task.size.unwrap_or(0),
                done: task.done,
                speed: if task.status.is_active() { task.rate } else { 0 },
                up_speed: 0,
                uploaded: 0,
                connections: task.connections.into(),
                error: task.error.clone(),
                error_code: task
                    .error
                    .as_deref()
                    .map(|why| {
                        let w = why.to_ascii_lowercase();
                        if w.contains("404") || w.contains("not found") || w.contains("410") {
                            3
                        } else if w.contains("401") || w.contains("403") {
                            24
                        } else if w.contains("disk") && (w.contains("full") || w.contains("space")) {
                            9
                        } else if w.contains("resolve") || w.contains("dns") {
                            19
                        } else if w.contains("timeout") || w.contains("timed out") {
                            2
                        } else if w.contains("connect") || w.contains("network") {
                            6
                        } else {
                            1
                        }
                    })
                    .unwrap_or(0),
                limit: (task.speed_limit > 0).then_some(task.speed_limit),
                connections_set: task
                    .own
                    .connections
                    .or(task.own_connections)
                    .unwrap_or(self.settings.max_connections),
                torrent: task.torrent_hash.as_ref().map(|hash| TorrentRow {
                    hash: hash.clone(),
                    name: task.name.clone(),
                    files: Vec::new(),
                    seeder: task.status == mdm_core::Status::Done,
                    metadata: false,
                }),
            })
            .collect();
        rows.extend(self.aria2_pending.iter().map(|p| Row {
            gid: p.gid.clone(),
            status: "active".into(),
            uri: p.url.clone(),
            dir: p.dir.to_string_lossy().into_owned(),
            name: p.name.clone(),
            torrent: Some(TorrentRow {
                name: p.name.clone(),
                metadata: true,
                ..Default::default()
            }),
            ..Default::default()
        }));
        rows.extend(self.aria2_failed.iter().cloned());
        rows.extend(self.aria2_removed.iter().cloned());
        let speed = self
            .tasks
            .iter()
            .filter(|t| t.status.is_active())
            .map(|t| t.rate)
            .sum();
        Snapshot {
            rows,
            global: Global {
                speed,
                up_speed: 0,
                dir: self.settings.save_to.to_string_lossy().into_owned(),
                max_concurrent: self.settings.active() as u32,
                limit: self.settings.speed_limit,
                connections: self.settings.max_connections,
                max_connections: self.settings.max_connections,
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
        }
    }

    /// `aria2.addUri` / `aria2.addTorrent`: the same download the Add sheet
    /// would make, with the options aria2 sent applied to it.
    fn aria2_add(&mut self, a: &Add, cx: &mut Context<Self>) -> Answer {
        let fail = |why: String| Answer::Error(why);
        if self.aria2_gid_taken(&a.gid) {
            return fail("this GID is in use".into());
        }
        if let Some(dir) = &a.dir
            && !a.local
        {
            let mut roots = std::iter::once(&self.settings.save_to).chain(
                self.settings
                    .rules
                    .iter()
                    .map(|rule| &rule.dir),
            );
            if !roots.any(|root| dir.starts_with(root)) {
                return fail(
                    "dir: from a web page or the local network it must be one of MDM's download folders".into(),
                );
            }
        }

        // A magnet or a .torrent file starts a torrent session; its files are
        // looked up off the UI thread and the row is added when they arrive.
        let source = a
            .torrent
            .clone()
            .map(mdm_torrent::Source::File)
            .or_else(|| a.uri.as_deref().and_then(mdm_torrent::Source::magnet));
        if let Some(source) = source {
            let Some(hub) = &self.torrent else {
                return fail("the torrent session could not start".into());
            };
            let name = a
                .out
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "torrent".to_owned());
            let dir = a.dir.clone().unwrap_or_else(|| self.settings.save_to.clone());
            let Some(probe) = hub.probe(source) else {
                return fail("the torrent could not be looked up".into());
            };
            self.aria2_pending.push(Pending {
                gid: a.gid.clone(),
                url: a.uri.clone().unwrap_or_default(),
                name,
                dir,
                probe,
                files: a.select.clone(),
                pause: a.pause,
            });
            return Answer::Gid(a.gid.clone());
        }

        let Some(uri) = a.uri.as_deref() else {
            return fail("not an address MDM downloads".into());
        };
        let Ok(parsed) = mdm_core::address::parse_address(uri) else {
            return fail("not an address MDM downloads".into());
        };
        if !mdm_engine::supported(&parsed) {
            return fail("not an address MDM downloads".into());
        }
        let name = a.out.as_deref().map(safe_name).filter(|s| !s.is_empty());
        let manual = !a.pause && self.settings.only_add_to_queue;
        self.queue_download(
            parsed.to_string(),
            a.checksum.clone().unwrap_or_default(),
            a.dir.clone(),
            name,
            None,
            a.referer.clone().or_else(|| {
                a.headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("referer"))
                    .map(|(_, v)| v.clone())
            }),
            None,
            None,
            false,
            a.proxy.clone(),
            None,
            None,
            manual,
            cx,
        );
        let id = self.next_id;
        if let Some(row) = self.tasks.iter_mut().find(|t| t.id == id) {
            row.aria2_gid = Some(a.gid.clone());
            row.user_agent = a.user_agent.clone().or_else(|| {
                a.headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
                    .map(|(_, v)| v.clone())
            });
            row.headers = a
                .headers
                .iter()
                .filter(|(k, _)| {
                    !k.eq_ignore_ascii_case("referer") && !k.eq_ignore_ascii_case("user-agent")
                })
                .cloned()
                .collect();
            row.own.connections = a.connections;
            row.own_connections = a.connections;
            row.speed_limit = a.limit.unwrap_or(0);
        }
        if a.pause
            && let Some(at) = self.tasks.iter().position(|t| t.id == id)
        {
            self.stop_at(at, cx);
        }
        Answer::Gid(a.gid.clone())
    }

    fn aria2_find_id(&self, gid: &str) -> Option<u64> {
        self.tasks
            .iter()
            .find(|t| Self::aria2_gid(t) == gid)
            .map(|t| t.id)
    }

    fn aria2_act(&mut self, act: Act, gids: &[String], cx: &mut Context<Self>) -> Answer {
        match act {
            Act::PauseAll => {
                for at in (0..self.tasks.len()).rev() {
                    if self.tasks[at].status == mdm_core::Status::Queued
                        || self.tasks[at].status.is_active()
                    {
                        self.stop_at(at, cx);
                    }
                }
                self.persist();
                return Answer::Ok;
            }
            Act::UnpauseAll => {
                for id in self
                    .tasks
                    .iter()
                    .filter(|t| t.status == mdm_core::Status::Paused)
                    .map(|t| t.id)
                    .collect::<Vec<_>>()
                {
                    if let Some(at) = self.tasks.iter().position(|t| t.id == id) {
                        self.start_at(at, cx);
                    }
                }
                self.persist();
                return Answer::Ok;
            }
            Act::Purge => {
                self.aria2_hidden = self
                    .tasks
                    .iter()
                    .filter(|t| !t.status.is_active() && t.status != mdm_core::Status::Queued)
                    .map(|t| t.id)
                    .collect();
                self.aria2_removed.clear();
                self.aria2_failed.clear();
                self.persist();
                return Answer::Ok;
            }
            _ => {}
        }
        let snap = self.aria2_snapshot();
        let mut acted = Acted::default();
        for gid in gids {
            let Some(row) = snap.rows.iter().find(|r| &r.gid == gid) else {
                acted.skipped.push((gid.clone(), "no such download".into()));
                continue;
            };
            match self.aria2_act_one(act, row, cx) {
                Ok(()) => acted.done.push(gid.clone()),
                Err(why) => acted.skipped.push((gid.clone(), why.into())),
            }
        }
        self.persist();
        Answer::Acted(acted)
    }

    fn aria2_act_one(&mut self, act: Act, row: &Row, cx: &mut Context<Self>) -> Result<(), &'static str> {
        let Some(id) = row.id else {
            return match (act, row.status.as_str()) {
                (Act::Remove, "active") => {
                    self.aria2_pending.retain(|p| p.gid != row.gid);
                    keep(&mut self.aria2_removed, row.clone());
                    Ok(())
                }
                (Act::Forget, "error" | "removed") => {
                    self.aria2_failed.retain(|r| r.gid != row.gid);
                    self.aria2_removed.retain(|r| r.gid != row.gid);
                    Ok(())
                }
                _ => Err("not now: its files are being looked up"),
            };
        };
        let Some(at) = self.tasks.iter().position(|t| t.id == id) else {
            return Err("no such download");
        };
        match (act, row.status.as_str()) {
            (Act::Pause, "active" | "waiting") => {
                self.stop_at(at, cx);
                Ok(())
            }
            (Act::Pause, "paused") => Ok(()),
            (Act::Unpause, "paused" | "waiting") => {
                self.start_at(at, cx);
                Ok(())
            }
            (Act::Remove, "complete" | "error") => {
                Err("it is finished: use aria2.removeDownloadResult")
            }
            (Act::Remove, _) => {
                keep(&mut self.aria2_removed, row.clone());
                self.remove_at(at, cx);
                Ok(())
            }
            (Act::Forget, "complete" | "error") => {
                self.aria2_hidden.insert(id);
                Ok(())
            }
            (Act::Forget, _) => Err("it isn't finished"),
            _ => Err("not an action on one download"),
        }
    }

    fn aria2_change(&mut self, gid: Option<&str>, c: &Change, cx: &mut Context<Self>) -> Answer {
        let Some(gid) = gid else {
            if let Some(limit) = c.limit {
                self.settings.speed_limit = if limit == 0 { 0 } else { limit.div_ceil(1024).max(1) };
                for task in self.tasks.clone() {
                    let limit = self.limit_for(&task);
                    for job in self.jobs().iter() {
                        if job.id() == task.id {
                            job.set_limit(limit);
                        }
                    }
                }
            }
            if let Some(n) = c.max_concurrent {
                self.settings.max_active = n.max(1);
            }
            self.persist_settings();
            cx.notify();
            return Answer::Ok;
        };
        let Some(id) = self.aria2_find_id(gid) else {
            return Answer::Error("no such download".into());
        };
        if let Some(limit) = c.limit {
            if let Some(at) = self.tasks.iter().position(|t| t.id == id) {
                self.tasks[at].speed_limit = limit;
            }
            let cap = self.limit_for(&self.tasks[self.tasks.iter().position(|t| t.id == id).unwrap()]);
            for job in self.jobs().iter() {
                if job.id() == id {
                    job.set_limit(cap);
                }
            }
        }
        if let Some(n) = c.connections {
            if let Some(at) = self.tasks.iter().position(|t| t.id == id) {
                let n = n.clamp(1, self.settings.max_connections);
                self.tasks[at].own.connections = Some(n);
                self.tasks[at].own_connections = Some(n);
            }
        }
        self.persist();
        cx.notify();
        Answer::Ok
    }

    /// Follow up on magnet / `.torrent` look-ups that came from aria2
    /// programs, as the Add sheet does for the ones the user started.
    pub(crate) fn poll_aria2(&mut self, cx: &mut Context<Self>) {
        if self.aria2_pending.is_empty() {
            return;
        }
        let ready: Vec<(usize, Result<mdm_core::torrent::Meta, String>)> = self
            .aria2_pending
            .iter()
            .enumerate()
            .filter_map(|(ix, pending)| {
                pending.probe.take().map(|result| (ix, result.map_err(|e| e.to_string())))
            })
            .collect();
        for (ix, result) in ready.into_iter().rev() {
            let pending = self.aria2_pending.remove(ix);
            match result {
                Ok(meta) => {
                    let url = pending.url.clone();
                    let dir = pending.dir.clone();
                    let name = pending.name.clone();
                    let pause = pending.pause;
                    let files = pending.files.clone();
                    self.start_torrent_meta(meta, url, dir, name, false, files, Vec::new(), pause, cx);
                    let id = self.next_id;
                    if let Some(row) = self.tasks.iter_mut().find(|t| t.id == id) {
                        row.aria2_gid = Some(pending.gid.clone());
                    }
                }
                Err(why) => {
                    let mut row = Row {
                        gid: pending.gid.clone(),
                        status: "error".into(),
                        uri: pending.url.clone(),
                        dir: pending.dir.to_string_lossy().into_owned(),
                        name: pending.name.clone(),
                        error_code: 1,
                        error: Some(why),
                        ..Default::default()
                    };
                    row.torrent = Some(TorrentRow {
                        name: pending.name.clone(),
                        ..Default::default()
                    });
                    self.aria2_failed.push_back(row);
                }
            }
        }
    }
}
