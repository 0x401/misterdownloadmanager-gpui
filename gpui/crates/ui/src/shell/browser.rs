//! The browser extension's side: whether its native host is registered, the
//! quality menu it asks for, and the links it hands over.

use mdm_core::i18n::t as tr;

use super::*;

/// Whether a browser's manifest points at our helper. Read the files
/// directly: this runs on the settings page's polling loop, and spawning our
/// own binary every two seconds would be far too heavy.
pub(crate) fn query_host_status() -> bool {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let Some(home) = home else {
        return false;
    };
    let built = std::env::current_exe().ok().and_then(|exe| {
        std::fs::canonicalize(&exe)
            .ok()
            .or(Some(exe))
            .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
    });
    let mut ours: Vec<String> = Vec::new();
    if let Some(dir) = built {
        ours.push(
            dir.join(format!(
                "misterdownloadmanager-nmhost{}",
                std::env::consts::EXE_SUFFIX
            ))
            .to_string_lossy()
            .to_string(),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        ours.push(
            std::path::PathBuf::from(home)
                .join(".local/bin")
                .join(format!(
                    "misterdownloadmanager-nmhost{}",
                    std::env::consts::EXE_SUFFIX
                ))
                .to_string_lossy()
                .to_string(),
        );
    }
    let support = home.join("Library/Application Support");
    for folder in [
        "Google/Chrome",
        "Vivaldi",
        "Mozilla",
        "Chromium",
        "Microsoft Edge",
    ] {
        let manifest = support
            .join(folder)
            .join("NativeMessagingHosts/com.misterdownloadmanager.gpui.host.json");
        let Ok(text) = std::fs::read_to_string(manifest) else {
            continue;
        };
        if ours
            .iter()
            .any(|candidate| text.contains(&format!("\"path\": \"{candidate}\"")))
        {
            return true;
        }
    }
    false
}

/// A playlist being listed for the Add sheet. Entries arrive as yt-dlp reads
/// them, so the sheet can show them long before the whole list is done.
pub(crate) struct PlaylistState {
    pub(crate) title: String,
    pub(crate) total: Option<u64>,
    pub(crate) entries: Vec<mdm_core::video::PlaylistEntry>,
    pub(crate) checked: Vec<bool>,
    pub(crate) done: bool,
    pub(crate) error: Option<String>,
    /// The page the list was found at, for the downloads started from it.
    pub(crate) url: String,
    pub(crate) context: mdm_core::video::VideoContext,
}

/// A quality-menu look-up the browser's extension asked for. One at a time:
/// the menu can only show one page's choices, and a new request replaces the
/// old one. Kept for a few minutes so a slow menu can still pick a choice.
pub(crate) struct BrowserLookup {
    pub(crate) token: String,
    pub(crate) created: std::time::Instant,
    pub(crate) state: String,
    pub(crate) title: Option<String>,
    pub(crate) choices: Vec<mdm_core::browser_reply::VideoChoice>,
    pub(crate) reason: Option<String>,
    pub(crate) message: Option<String>,
    /// What the look-up lacked, e.g. YouTube without a JavaScript runtime.
    pub(crate) notice: Option<mdm_core::browser_reply::VideoNotice>,
    pub(crate) lookup: Option<mdm_core::video::Lookup>,
    /// Firefox's cookie store, so a choice is only taken from the store the
    /// look-up ran in.
    pub(crate) store_id: Option<String>,
}

impl BrowserLookup {
    fn new(token: String, store_id: Option<String>) -> Self {
        Self {
            token,
            created: std::time::Instant::now(),
            state: mdm_core::browser_reply::lookup::PENDING.into(),
            title: None,
            choices: Vec::new(),
            reason: None,
            message: None,
            notice: None,
            lookup: None,
            store_id,
        }
    }

    fn expired(&self) -> bool {
        self.created.elapsed() > std::time::Duration::from_secs(600)
    }

    fn answer(&self) -> mdm_core::browser_reply::VideoLookupAnswer {
        mdm_core::browser_reply::VideoLookupAnswer {
            state: self.state.clone(),
            token: Some(self.token.clone()),
            title: self.title.clone(),
            choices: self.choices.clone(),
            reason: self.reason.clone(),
            message: self.message.clone(),
            notice: self.notice.clone(),
        }
    }
}

impl Shell {
    /// Own our extension's endpoint only while the host is registered.
    /// Dropping the listener removes our `browser-port.json` too.
    pub(crate) fn sync_browser_ipc(&mut self) {
        if std::env::var_os("MDM_NO_BROWSER_IPC").is_some() {
            self.browser_ipc = None;
            return;
        }
        if self.host_registered && self.browser_ipc.is_none() {
            self.browser_ipc = mdm_core::browser_ipc::BrowserIpc::start();
        } else if !self.host_registered && self.browser_ipc.is_some() {
            // Drop clears our endpoint (only if it still names this process).
            self.browser_ipc = None;
        }
    }
    /// Receive the video engine's answers on the UI thread.
    pub(crate) fn take_video_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = &self.video else {
            return;
        };
        let events = hub.take_events();
        if events.is_empty() {
            return;
        }
        // A list was found: start listing its videos after the borrow of the
        // event queue is over.
        let mut list_page: Option<String> = None;
        for event in events {
            match event {
                mdm_core::video::Event::ListPage { title, total } => {
                    let url = self
                        .surfaces
                        .add
                        .as_ref()
                        .map(|s| s.url.clone())
                        .unwrap_or_default();
                    self.video_list = Some(PlaylistState {
                        title,
                        total,
                        entries: Vec::new(),
                        checked: Vec::new(),
                        done: false,
                        error: None,
                        url,
                        context: mdm_core::video::VideoContext::default(),
                    });
                    self.video_lookup = None;
                    self.video_state = fmt(tr("Listing the videos: {n}"), &[("n", &data(0))]).into();
                    list_page = Some(
                        self.video_list
                            .as_ref()
                            .map(|l| l.url.clone())
                            .unwrap_or_default(),
                    );
                }
                mdm_core::video::Event::List { title, total, entries, done, error } => {
                    if let Some(list) = &mut self.video_list {
                        if !title.is_empty() {
                            list.title = title;
                        }
                        if total.is_some() {
                            list.total = total;
                        }
                        for entry in entries {
                            list.checked.push(!entry.unavailable);
                            list.entries.push(entry);
                        }
                        list.done = done;
                        list.error = error;
                    }
                    cx.notify();
                }
                mdm_core::video::Event::LookupTagged { token, result } => {
                    let Some(slot) = self.browser_lookup.as_mut() else {
                        continue;
                    };
                    if slot.token != token {
                        continue;
                    }
                    use mdm_core::browser_reply::lookup::{ERROR, FAILED, NO_CHOICES, READY};
                    match result {
                        Ok(lookup) if lookup.qualities.is_empty() => {
                            slot.state = FAILED.into();
                            slot.reason = Some(NO_CHOICES.into());
                            slot.notice = lookup
                                .needs_js_runtime
                                .then(mdm_core::browser_reply::VideoNotice::js_runtime);
                            slot.lookup = Some(lookup);
                        }
                        Ok(lookup) => {
                            slot.notice = lookup
                                .needs_js_runtime
                                .then(mdm_core::browser_reply::VideoNotice::js_runtime);
                            slot.choices = lookup
                                .qualities
                                .iter()
                                .map(|q| mdm_core::browser_reply::VideoChoice {
                                    label: q.text(),
                                    ext: q.ext.clone(),
                                    size: q.size,
                                    audio: q.height.is_none(),
                                    height: q.height,
                                    fps: q.fps,
                                    codec: q.codec.clone(),
                                    approx: q.approx,
                                })
                                .collect();
                            slot.title = Some(lookup.title.clone());
                            slot.state = READY.into();
                            slot.lookup = Some(lookup);
                        }
                        Err(why) => {
                            slot.state = FAILED.into();
                            slot.reason = Some(ERROR.into());
                            slot.message = Some(why);
                        }
                    }
                }
                mdm_core::video::Event::Lookup(Ok(lookup)) => {
                    self.video_runtime_missing = lookup.needs_js_runtime;
                    if lookup.qualities.is_empty() {
                        self.video_state = tr("No video this can download on that page").into();
                    } else {
                        // The best match comes first. Name the file after the
                        // page title with that format's extension, and select
                        // it so the single Download button knows what to get.
                        let best = lookup.qualities.first();
                        let suggested = best
                            .map(|q| suggested_filename(&lookup.title, &q.ext))
                            .unwrap_or_else(|| suggested_filename(&lookup.title, "mp4"));
                        if let Some(sheet) = &mut self.surfaces.add {
                            sheet.quality_index = Some(0);
                            sheet.filename = suggested.clone();
                            let input = sheet.filename_input.clone();
                            input.update(cx, |state, cx| state.set_value(suggested, window, cx));
                        }
                        self.video_state.clear();
                        self.video_lookup = Some(lookup);
                    }
                }
                mdm_core::video::Event::Lookup(Err(why)) => {
                    self.video_state = why;
                    self.video_lookup = None;
                }
                mdm_core::video::Event::NeedInstall => {
                    self.video_state = tr("yt-dlp is not installed (Tasks → Download video from a page installs it)").into();
                    self.video_install = true;
                    // A browser quality-menu look-up cannot finish without the
                    // tool either; fail it instead of leaving the menu pending.
                    if let Some(slot) = self.browser_lookup.as_mut()
                        && slot.state == mdm_core::browser_reply::lookup::PENDING
                    {
                        slot.state = mdm_core::browser_reply::lookup::FAILED.into();
                        slot.reason = Some(mdm_core::browser_reply::lookup::NO_YTDLP.into());
                    }
                }
                mdm_core::video::Event::Installed { kind, result } => {
                    let name = kind.label();
                    self.helper_busy = None;
                    match result {
                        Ok(version) => {
                            self.helper_status = Some(super::HelperNote {
                                kind,
                                text: fmt(
                                    tr("{name} {version} is installed"),
                                    &[("name", tr(name)), ("version", &data(&version))],
                                ),
                                failed: false,
                            });
                            self.video_state = fmt(
                                tr("{name} {version} is installed: choose the quality again"),
                                &[("name", tr(name)), ("version", &data(&version))],
                            );
                            self.video_install = false;
                            if kind == mdm_core::helpers::HelperKind::JsRuntime {
                                self.video_runtime_missing = false;
                            }
                        }
                        Err(why) => {
                            // Said on the helper's own card too: there the person
                            // asked for it, and the Add sheet may be closed.
                            let text = fmt(
                                tr("{what} could not be installed: {error}"),
                                &[("what", tr(name)), ("error", &data(why))],
                            );
                            self.helper_status = Some(super::HelperNote {
                                kind,
                                text: text.clone(),
                                failed: true,
                            });
                            self.video_state = text;
                            self.video_install = false;
                        }
                    }
                }
                mdm_core::video::Event::Started { .. } => {
                    // The row was already created in `start_video` from the
                    // synchronous return value.
                }
                mdm_core::video::Event::Failed { id, why } => {
                    if let Some(task) = self.tasks.iter_mut().find(|t| t.video_id == Some(id)) {
                        task.status = Status::Failed;
                        task.error = Some(why.clone());
                        self.persist();
                    }
                    self.video_state = why;
                }
            }
        }
        if let Some(url) = list_page
            && let Some(hub) = &self.video
            && let Err(why) = hub.list(url, mdm_core::video::VideoContext::default())
        {
            self.video_state = why;
        }
        cx.notify();
    }
    /// Requests handed over by the browser extension: plain downloads, the
    /// popup's list and its buttons, and the quality menu's questions.
    pub(crate) fn take_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ipc) = &self.browser_ipc else {
            return;
        };
        let mut requests = Vec::new();
        while let Some(request) = ipc.take() {
            requests.push(request);
        }
        for request in requests {
            match request {
                mdm_core::browser_ipc::Request::Capture(capture) => {
                    // Options → File types: a whole address listed there stays
                    // in the browser, as the sites listed beside it do.
                    if self.settings.excluded_addresses.iter().any(|pattern| {
                        let pattern = pattern.trim();
                        !pattern.is_empty() && mdm_core::siterules::matches(&capture.url, pattern)
                    }) {
                        continue;
                    }
                    let dir = capture
                        .dir
                        .map(std::path::PathBuf::from)
                        .filter(|dir| dir.is_absolute());
                    self.queue_download(
                        capture.url,
                        capture.checksum.unwrap_or_default(),
                        dir,
                        capture.name,
                        capture.cookies,
                        capture.referer,
                        capture.final_url,
                        capture.post,
                        capture.private,
                        capture.proxy,
                        capture.proxy_pac,
                        cx,
                    );
                }
                mdm_core::browser_ipc::Request::Recent { ask, reply } => {
                    use mdm_core::browser_reply::RecentReply;
                    let speed = self.total_rate();
                    let answer = mdm_core::browser_reply::RecentAnswer::of(
                        &self.tasks,
                        &ask.filter,
                        &ask.search,
                        ask.limit,
                        speed,
                    );
                    let _ = reply.send(json_line(&RecentReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::RecentAct { act, reply } => {
                    use mdm_core::browser_reply::RecentActReply;
                    let answer = self.recent_act(&act, window, cx);
                    let _ = reply.send(json_line(&RecentActReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::VideoLookup { lookup, context, reply } => {
                    use mdm_core::browser_reply::VideoReply;
                    let answer = self.browser_lookup(&lookup, context);
                    let _ = reply.send(json_line(&VideoReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::VideoPoll { token, reply } => {
                    use mdm_core::browser_reply::VideoReply;
                    let answer = self.browser_poll(&token);
                    let _ = reply.send(json_line(&VideoReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::VideoPick { pick, reply } => {
                    use mdm_core::browser_reply::VideoReply;
                    let answer = self.browser_pick(&pick, cx);
                    let _ = reply.send(json_line(&VideoReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::UiControl { kind, value, reply } => {
                    let hidden = self.ui_control(&kind, value.as_deref(), cx);
                    let _ = reply.send(json_line(&serde_json::json!({ "ok": !hidden })));
                }
                mdm_core::browser_ipc::Request::Links {
                    urls, part, reply, ..
                } => {
                    let answer = self.take_link_batch(urls, part, cx);
                    let _ = reply.send(json_line(&answer));
                }
            }
        }
    }
    /// Start a quality-menu look-up for the browser, or report the one in
    /// flight. A new request replaces an expired one; a fresh one is `busy`.
    pub(crate) fn browser_lookup(
        &mut self,
        req: &mdm_core::browser_ipc::VideoLookup,
        context: mdm_core::video::VideoContext,
    ) -> mdm_core::browser_reply::VideoLookupAnswer {
        use mdm_core::browser_reply::lookup::{BUSY, PENDING};

        let active = self
            .browser_lookup
            .as_ref()
            .is_some_and(|l| !l.expired() && l.state == PENDING);
        if active {
            return mdm_core::browser_reply::VideoLookupAnswer {
                state: BUSY.into(),
                ..Default::default()
            };
        }
        let token = format!(
            "{:x}{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
            self.next_id
        );
        let mut slot = BrowserLookup::new(token.clone(), req.store_id.clone());
        slot.title = req.title.clone();
        let answer = slot.answer();
        self.browser_lookup = Some(slot);
        if let Some(hub) = &self.video {
            hub.lookup_for_browser(req.target().to_owned(), token, context);
        }
        answer
    }
    /// Where a quality-menu look-up has got to.
    pub(crate) fn browser_poll(
        &mut self,
        token: &str,
    ) -> mdm_core::browser_reply::VideoLookupAnswer {
        use mdm_core::browser_reply::lookup::GONE;
        let expired = self
            .browser_lookup
            .as_ref()
            .is_some_and(BrowserLookup::expired);
        if expired {
            self.browser_lookup = None;
        }
        match self.browser_lookup.as_ref() {
            Some(slot) if slot.token == token => slot.answer(),
            _ => mdm_core::browser_reply::VideoLookupAnswer {
                state: GONE.into(),
                ..Default::default()
            },
        }
    }
    /// Start the quality the browser menu picked.
    pub(crate) fn browser_pick(
        &mut self,
        pick: &mdm_core::browser_ipc::VideoPick,
        cx: &mut Context<Self>,
    ) -> mdm_core::browser_reply::VideoLookupAnswer {
        use mdm_core::browser_reply::lookup::{GONE, STARTED};
        let ready = self.browser_lookup.as_ref().is_some_and(|l| {
            !l.expired()
                && l.token == pick.token
                && mdm_core::video::same_store(
                    l.store_id.as_deref(),
                    pick.store_id.as_deref(),
                )
                && l.state == mdm_core::browser_reply::lookup::READY
        });
        if !ready {
            return mdm_core::browser_reply::VideoLookupAnswer {
                state: GONE.into(),
                ..Default::default()
            };
        }
        let lookup = self.browser_lookup.as_ref().and_then(|l| l.lookup.clone());
        let Some(lookup) = lookup else {
            return mdm_core::browser_reply::VideoLookupAnswer {
                state: "cant".into(),
                ..Default::default()
            };
        };
        let Some(quality) = lookup.qualities.get(pick.choice) else {
            return mdm_core::browser_reply::VideoLookupAnswer {
                state: "cant".into(),
                ..Default::default()
            };
        };
        let dir = self.settings.save_to.clone();
        let name = suggested_filename(&lookup.title, &quality.ext);
        self.start_video(
            lookup.url.clone(),
            quality.selector.clone(),
            dir,
            name,
            lookup.context.clone(),
            lookup.info.clone(),
            mdm_core::video::LookupSubs::default(),
            cx,
        );
        mdm_core::browser_reply::VideoLookupAnswer {
            state: STARTED.into(),
            ..Default::default()
        }
    }
    /// Collect the parts of links the extension sent and queue them once the
    /// whole list is in. A single message has no part and goes straight in.
    pub(crate) fn take_link_batch(
        &mut self,
        urls: Vec<String>,
        part: Option<mdm_core::browser_ipc::LinksPart>,
        cx: &mut Context<Self>,
    ) -> serde_json::Value {
        let ready: Vec<String> = match part {
            None => urls,
            Some(part) if !part.valid() => {
                return serde_json::json!({ "ok": false, "why": "bad-part" });
            }
            Some(part) => {
                let entry = self.link_batches.entry(part.batch.clone()).or_insert((
                    part.count,
                    0,
                    Vec::new(),
                ));
                entry.1 += 1;
                entry.2.extend(urls);
                if entry.1 >= entry.0 {
                    let (_, _, links) = self.link_batches.remove(&part.batch).unwrap();
                    links
                } else {
                    // Every part must be acknowledged before the next is sent.
                    return serde_json::json!({ "ok": true, "sent": 0 });
                }
            }
        };
        let mut sent = 0;
        for url in ready {
            if url.starts_with("http://") || url.starts_with("https://") {
                self.queue_download(
                    url,
                    String::new(),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    false,
                    None,
                    None,
                    cx,
                );
                sent += 1;
            }
        }
        serde_json::json!({ "ok": true, "sent": sent })
    }
    /// Buttons in the extension that ask the app to show itself or a row.
    /// The ones about the video button's panel have no setting of ours yet;
    /// answering `ok` lets the extension use its own defaults.
    /// Returns whether the button should be hidden for this site.
    pub(crate) fn ui_control(
        &mut self,
        kind: &str,
        value: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        match kind {
            "open" => cx.notify(),
            "open-options" => self.go(Route::Settings(Section::General), cx),
            "show-download" => {
                if let Some(addr) = value {
                    let found = self
                        .tasks
                        .iter()
                        .find(|task| task.source == addr || task.final_url.as_deref() == Some(addr))
                        .map(|task| task.id);
                    if let Some(id) = found {
                        self.selection.set(id);
                        self.go(Route::Downloads(View::All), cx);
                    }
                }
            }
            "exclude-site" => {
                if let Some(host) = value
                    && self.settings.exclude_site(host)
                {
                    self.persist_settings();
                }
            }
            "include-site" => {
                if let Some(host) = value
                    && self.settings.include_site(host)
                {
                    self.persist_settings();
                }
            }
            "panel" => {
                // An excluded site keeps its downloads in the browser: hide
                // the video button there too.
                let url = value.unwrap_or_default();
                return self
                    .settings
                    .excluded_sites
                    .split_whitespace()
                    .any(|pattern| mdm_core::siterules::matches(url, pattern));
            }
            "show-site" | "hide-site" => {}
            _ => {}
        }
        false
    }
    /// Act on one download on behalf of the browser popup's buttons.
    pub(crate) fn recent_act(
        &mut self,
        act: &mdm_core::browser_ipc::RecentAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> mdm_core::browser_reply::RecentActAnswer {
        use mdm_core::browser_reply::recent_why;
        type Answer = mdm_core::browser_reply::RecentActAnswer;

        let at = self.tasks.iter().position(|task| task.id == act.id);
        match act.act.as_str() {
            "clear-done" => {
                self.tasks.retain(|task| task.status != Status::Done);
                self.persist();
                cx.notify();
                return Answer::done();
            }
            "open" | "folder" | "copy-file" | "share" => {
                let Some(at) = at else {
                    return Answer::not(recent_why::GONE);
                };
                let path = self.tasks[at].path();
                if !path.exists() {
                    return Answer::not(recent_why::MISSING);
                }
                match act.act.as_str() {
                    "open" => open_with(&path, false),
                    "folder" | "share" => open_with(&path, true),
                    "copy-file" => {
                        if let Ok(mut clipboard) = arboard::Clipboard::new()
                            && clipboard
                                .set_text(path.to_string_lossy().into_owned())
                                .is_ok()
                        {
                            return Answer::done();
                        }
                        return Answer::not(recent_why::FAILED);
                    }
                    _ => unreachable!(),
                }
                return Answer::done();
            }
            "pause" => {
                let Some(at) = at else {
                    return Answer::not(recent_why::GONE);
                };
                if !self.tasks[at].status.is_active() {
                    return Answer::not(recent_why::CANT);
                }
                self.stop_at(at, cx);
                return Answer::done();
            }
            "remove" => {
                let Some(at) = at else {
                    return Answer::not(recent_why::GONE);
                };
                self.remove_at(at, cx);
                return Answer::done();
            }
            "delete" => {
                let Some(at) = at else {
                    return Answer::not(recent_why::GONE);
                };
                let failure = self.trash_row(at, cx);
                self.report_delete_failures(failure.into_iter().collect(), window, cx);
                return Answer::done();
            }
            // Resume and redownload need the engine to restart a stopped job
            // from its saved state; that wiring isn't in the gpui port yet, so
            // say so rather than pretending.
            "resume" | "redownload" => {
                if at.is_none() {
                    return Answer::not(recent_why::GONE);
                }
                Answer::not(recent_why::UNSUPPORTED)
            }
            _ => Answer::not(recent_why::UNKNOWN),
        }
    }
}
