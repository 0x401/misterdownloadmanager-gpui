//! The shell's automation side: commands from the shared IPC channel and the
//! small amount of remote-control state the settings page draws.
//!
//! The wire types come from `mdm-ipc` and the row mapping from `mdm-core`;
//! this module only decides what a command does to the one list this window
//! owns. No second source of truth for downloads lives here.

use gpui_kit::*;
use mdm_core::i18n::{fmt, t as tr};
use mdm_ipc::api::{ActAnswer, AddAnswer, ApiAnswer, ErrorAnswer, PairAnswer, line};

use super::{Route, Section, Shell, View};

impl Shell {
    /// Drain commands handed over by the listener thread. Answers go back on
    /// the one-shot channel the IPC layer made; the UI owns the list, so this
    /// must happen on the shell's tick, not on the listener's thread.
    pub(crate) fn take_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for incoming in crate::take_commands() {
            let answer = self.handle_command(incoming.cmd, window, cx);
            if let Some(reply) = incoming.reply {
                let _ = reply.send(answer);
            }
        }
    }

    /// Commands from the process-wide menu-bar icon. They arrive on the same
    /// tick as IPC commands so the shell stays the one owner of the list.
    pub(crate) fn take_tray_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for action in crate::take_tray_actions() {
            match action {
                crate::TrayAction::AddUrl => {
                    self.go(Route::Downloads(View::All), cx);
                    self.surfaces.pending_add_url = Some(String::new());
                    self.surfaces.pending_add_context = None;
                }
                crate::TrayAction::OpenTorrent => {
                    // Several .torrent files at once (#3077): their Add
                    // torrent sheets open one after the other.
                    let prompt = tr("Open torrent file").to_string();
                    cx.spawn_in(window, async move |this, cx| {
                        let picked = cx
                            .background_executor()
                            .spawn(async move {
                                crate::shell::pick_torrent_files(&prompt)
                            })
                            .await;
                        let _ = this.update_in(cx, |shell, window, cx| {
                            for path in picked {
                                shell.open_add_url(path, window, cx);
                            }
                        });
                    })
                    .detach();
                }
                crate::TrayAction::Batch | crate::TrayAction::BatchClipboard => {
                    let added = self.queue_clipboard_links();
                    // Options → Downloads → "Show queue selection panel on
                    // closing batch download dialogs": with one queue, the
                    // panel is this build's Queues page.
                    if added && self.settings.queue_panel_batch {
                        self.go(Route::Queues, cx);
                    } else {
                        self.go(Route::Downloads(View::All), cx);
                    }
                }
                crate::TrayAction::Limiter(on) => {
                    // The saved cap stays; toggling only changes whether it is
                    // applied, so the original speed comes back with Turn on.
                    if on && self.settings.speed_limit == 0 {
                        self.settings.speed_limit = 10 * 1024;
                    }
                    if !on {
                        self.settings.speed_limit = 0;
                    }
                    self.persist_settings();
                    for task in self.tasks.clone() {
                        let limit = self.limit_for(&task);
                        for job in self.jobs().iter() {
                            if job.id() == task.id {
                                job.set_limit(limit);
                            }
                        }
                    }
                    self.publish_snapshot();
                }
                crate::TrayAction::Scheduler => self.go(Route::Scheduler, cx),
                crate::TrayAction::StartQueue => self.start_queue(cx),
                crate::TrayAction::StopQueue => self.stop_queue(cx),
                crate::TrayAction::Options => self.go(Route::Settings(Section::General), cx),
                crate::TrayAction::Exit => {
                    self.persist();
                    cx.quit();
                }
                crate::TrayAction::ShowDownload(id) => {
                    self.go(Route::Downloads(View::All), cx);
                    if id != 0 {
                        self.selection.set(id);
                    }
                }
                crate::TrayAction::Pause(id) | crate::TrayAction::Cancel(id) => {
                    if let Some(at) = self.tasks.iter().position(|task| task.id == id) {
                        self.stop_at(at, cx);
                        self.persist();
                    }
                }
                crate::TrayAction::Resume(id) => {
                    if let Some(at) = self.tasks.iter().position(|task| task.id == id) {
                        self.start_at(at, cx);
                        self.persist();
                    }
                }
            }
        }
        let _ = window;
    }

    /// The tray's batch commands add every address on the clipboard, as the
    /// original's Link grabber does when the user takes the whole list.
    fn queue_clipboard_links(&self) -> bool {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return false;
        };
        let Ok(text) = clipboard.get_text() else {
            return false;
        };
        let mut added = false;
        for line in text.lines() {
            let link = line.trim();
            let lower = link.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                crate::queue_link(link.to_owned());
                added = true;
            }
        }
        added
    }

    /// Refresh what the Remote settings page shows. The server itself lives
    /// in core; these are copies so rendering never reaches into its locks.
    pub(crate) fn poll_remote(&mut self, cx: &mut Context<Self>) {
        let status = mdm_core::remote::status();
        let urls = mdm_core::remote::urls();
        let fingerprint = mdm_core::remote::fingerprint();
        let devices = mdm_core::remote::devices();
        let (pair, paired) = mdm_core::remote::pairing();
        let changed = status != self.remote_status
            || urls != self.remote_urls
            || fingerprint != self.remote_fingerprint
            || devices != self.remote_devices
            || pair != self.pair_code;
        self.remote_status = status;
        self.remote_urls = urls;
        self.remote_fingerprint = fingerprint;
        self.remote_devices = devices;
        self.pair_code = pair;
        if let Some(name) = paired {
            let note = fmt(
                tr("{device} is paired. It can control MDM now."),
                &[("device", &name)],
            );
            if note != self.pair_note {
                self.pair_note = note;
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// Apply a settings change to the server as well as to the saved file.
    pub(crate) fn sync_remote(&self) {
        mdm_core::remote::apply(&self.settings);
    }

    fn handle_command(
        &mut self,
        cmd: mdm_ipc::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        // aria2's RPC is a server of its own: enabled only by its setting,
        // never by the automation API switch or a paired device's permission.
        if let Some(ask) = &cmd.aria2 {
            return self.aria2_answer(ask, cx);
        }
        // The browser's questions, as the original's native host asks them:
        // they must be answered before the automation API's switch is looked
        // at, since the stock host never turns it on.
        if let Some(answer) = self.browser_answer(&cmd, window, cx) {
            return answer;
        }
        // An empty command is a second launch: the window comes to the front.
        if is_bare(&cmd) {
            self.raise_window(window, cx);
            return "ok".to_owned();
        }
        if cmd.exit {
            self.persist();
            cx.quit();
            return "ok".to_owned();
        }
        if cmd.start_queue {
            self.start_queue(cx);
        }
        if cmd.url.is_some() {
            let is_add = cmd.query.is_none()
                && cmd.action.is_none()
                && cmd.api.is_none()
                && !cmd.pair
                && cmd.video_lookup.is_none();
            if is_add {
                // A fresh address for a download waiting for one (#1744): it
                // goes on from it rather than a second row starting over.
                if let Some(id) = self.take_fresh_address(&cmd, cx) {
                    return line(&AddAnswer {
                        id: Some(id),
                        pending: false,
                    });
                }
                // Options → Downloads → "Show start download dialog": a
                // download the browser hands over waits in the Add sheet, the
                // window in front, rather than joining the list and starting
                // behind the person's back. The sheet opens on the next tick,
                // when it can own the keyboard.
                if self.add_waits_for_sheet(&cmd) {
                    self.surfaces.pending_add_url = cmd.url.clone();
                    self.surfaces.pending_add_context = Some(cmd);
                    self.raise_window(window, cx);
                    return line(&AddAnswer {
                        id: None,
                        pending: true,
                    });
                }
                let id = self.add_from_command(&cmd, cx);
                return line(&AddAnswer {
                    id: Some(id),
                    pending: false,
                });
            }
        }
        if cmd.pair && !cmd.remote {
            return self.pair_answer(cx);
        }
        if !cmd.remote
            && let Some(on) = cmd.api
        {
            self.settings.automation_api = on;
            self.persist_settings();
            return line(&ApiAnswer { api: on });
        }
        if cmd.remote && !self.settings.remote_on {
            return line(&ErrorAnswer {
                error: "the remote control is off".into(),
                code: Some("remote-off".into()),
            });
        }
        if !cmd.remote && !self.settings.automation_api {
            return line(&ErrorAnswer {
                error: "the automation API is off (misterdownloadmanager-cli api on)".into(),
                code: Some(mdm_ipc::api::API_OFF.into()),
            });
        }
        if let Some(ask) = cmd.send_to.clone() {
            return self.send_to_answer(ask);
        }
        if let Some(action) = cmd.action.as_deref() {
            return self.act(action, &cmd.ids, window, cx);
        }
        match cmd.query.as_deref() {
            Some("list") => line(&mdm_core::automation::list_answer(&self.tasks, cmd.remote)),
            other => line(&ErrorAnswer {
                error: format!("unknown query {other:?}"),
                code: None,
            }),
        }
    }

    /// A link or shortcut address dropped on the window (#2684): goes the
    /// way a browser hand-off does.
    pub(crate) fn add_dropped_url(
        &mut self,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.handle_command(
            mdm_ipc::Command {
                url: Some(url),
                ..Default::default()
            },
            window,
            cx,
        );
    }

    /// Bring the window to the front, and the app with it.
    ///
    /// `Window::activate_window` only orders the window to the front inside
    /// MDM: the browser that handed the download over stays above another
    /// program's windows, so the sheet opens behind it. Activating the app
    /// itself is what raises it over them (and brings it back after the
    /// show/hide shortcut put the whole app away).
    pub(crate) fn raise_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.activate_window();
        cx.defer(|app| app.activate(true));
    }

    /// Whether an add waits in the Add sheet before it joins the list: the
    /// browser's own hand-off, with the original's "Show start download
    /// dialog" on. A script's add (`silent`), one asked for later, a paired
    /// device's, and the button's plain file (`video_direct`) all go in at
    /// once, as they always have: nobody is there to press Start.
    ///
    /// "From the browser" is the host's own mark (`browser_handoff`), or what
    /// only the extension sends: the page the download came from, and the
    /// browser's cookie jar. The command line's `--referer` and `--cookie`
    /// leave both off, so a script's add still answers with its row's id.
    fn add_waits_for_sheet(&self, cmd: &mdm_ipc::Command) -> bool {
        let from_browser =
            cmd.browser_handoff || cmd.page_url.is_some() || !cmd.cookie_jar.is_empty();
        self.settings.show_start_dialog
            && from_browser
            && !cmd.silent
            && !cmd.later
            && !cmd.remote
            && !cmd.video_direct
    }

    /// Add a plain download from a command (CLI, MCP, remote or a second
    /// launch). The list's own rules decide the folder unless the caller gave
    /// one. Returns the id the new row got.
    fn add_from_command(&mut self, cmd: &mdm_ipc::Command, cx: &mut Context<Self>) -> u64 {
        let url = cmd.url.clone().unwrap_or_default();
        let folder = cmd.dir.as_ref().map(std::path::PathBuf::from);
        self.queue_download(
            url,
            cmd.checksum.clone().unwrap_or_default(),
            folder,
            cmd.name.clone(),
            cmd.cookies.clone(),
            cmd.referer.clone().or_else(|| cmd.page_url.clone()),
            cmd.final_url.clone(),
            cmd.post.clone(),
            cmd.private,
            cmd.proxy.clone(),
            cmd.proxy_pac.clone(),
            cmd.user_agent.clone().or_else(|| self.own_user_agent()),
            cx,
        );
        let id = self.next_id;
        // Options → Downloads → "Do not start downloading, only add files to
        // the queue": a command-line or browser add with no dialog waits.
        if cmd.later || self.settings.only_add_to_queue {
            if let Some(at) = self.tasks.iter().position(|task| task.id == id) {
                self.stop_at(at, cx);
                if let Some(task) = self.tasks.get_mut(at) {
                    task.status = mdm_core::Status::Queued;
                }
                self.persist();
            }
        }
        id
    }

    /// The actions the automation API and a paired device share. The result is
    /// the same `{"done": […], "skipped": […]}` the CLI and MCP read.
    fn act(
        &mut self,
        action: &str,
        ids: &[u64],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        use mdm_ipc::api::Skipped;
        if matches!(action, "start_queue" | "stop_queue") {
            if action == "start_queue" {
                self.start_queue(cx);
            } else {
                self.stop_queue(cx);
            }
            return line(&ActAnswer::default());
        }
        let mut done = Vec::new();
        let mut skipped = Vec::new();
        for id in ids {
            let Some(at) = self.tasks.iter().position(|task| task.id == *id) else {
                skipped.push(Skipped {
                    id: *id,
                    why: "no such download".into(),
                });
                continue;
            };
            let active = self.tasks[at].status.is_active();
            match action {
                "pause" if active => {
                    self.stop_at(at, cx);
                    done.push(*id);
                }
                "pause" => skipped.push(Skipped {
                    id: *id,
                    why: "not running".into(),
                }),
                "start" | "resume" if !active => {
                    self.start_at(at, cx);
                    done.push(*id);
                }
                "start" | "resume" => skipped.push(Skipped {
                    id: *id,
                    why: "already running".into(),
                }),
                "remove" => {
                    self.remove_at(at, cx);
                    done.push(*id);
                }
                "delete" if active => skipped.push(Skipped {
                    id: *id,
                    why: "running: pause it first".into(),
                }),
                "delete" => {
                    let failures = self.trash_rows(&[*id], cx);
                    self.report_delete_failures(failures, window, cx);
                    done.push(*id);
                }
                other => {
                    return line(&ErrorAnswer {
                        error: format!("unknown action {other:?}"),
                        code: None,
                    });
                }
            }
        }
        if !done.is_empty() {
            self.persist();
        }
        line(&ActAnswer { done, skipped })
    }

    fn start_queue(&mut self, cx: &mut Context<Self>) {
        for task in &mut self.tasks {
            if !task.status.is_active() && task.status != mdm_core::Status::Done {
                task.status = mdm_core::Status::Queued;
            }
        }
        self.persist();
        self.pump(cx);
    }

    fn stop_queue(&mut self, cx: &mut Context<Self>) {
        for at in 0..self.tasks.len() {
            if self.tasks[at].status.is_active() {
                self.stop_at(at, cx);
            }
        }
        self.persist();
        cx.notify();
    }

    /// A code for a phone to enter on the remote page. The QR field is left
    /// empty: the settings page shows the code and the addresses directly.
    fn pair_answer(&mut self, cx: &mut Context<Self>) -> String {
        let Some(code) = mdm_core::remote::start_pairing() else {
            return line(&ErrorAnswer {
                error: "the remote control is off".into(),
                code: Some("remote-off".into()),
            });
        };
        self.poll_pair(cx);
        let minutes = mdm_core::remote::pairing()
            .0
            .map(|(_, left)| left.max(1))
            .unwrap_or(10);
        line(&PairAnswer {
            code,
            minutes,
            urls: mdm_core::remote::urls(),
            qr: String::new(),
        })
    }

    pub(crate) fn poll_pair(&mut self, cx: &mut Context<Self>) {
        let (pair, _) = mdm_core::remote::pairing();
        self.pair_code = pair;
        cx.notify();
    }
}

/// Whether a command asks for nothing in particular: a second launch's, which
/// only brings the running app to the front.
fn is_bare(cmd: &mdm_ipc::Command) -> bool {
    serde_json::to_value(cmd).ok() == serde_json::to_value(mdm_ipc::Command::default()).ok()
}
