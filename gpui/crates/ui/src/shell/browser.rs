//! The browser extension's side: whether its native host is registered, the
//! quality menu it asks for, and the links it hands over.

use mdm_core::i18n::t as tr;

use super::*;

/// Whether a browser on this machine reads the original's host manifest, and
/// it leads to a helper that is really there. Read the files directly: this
/// runs on the settings page's polling loop, and spawning a program every two
/// seconds would be far too heavy.
pub(crate) fn query_host_status() -> bool {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return false;
    };
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    mdm_ipc::browsers::host_dirs(&home, &config, cfg!(target_os = "macos"), false, None)
        .into_iter()
        .any(|(dir, _)| {
            let manifest = dir.join(mdm_ipc::browsers::HOST_MANIFEST);
            mdm_ipc::browsers::manifest_program(&manifest).is_some_and(|program| program.is_file())
        })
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
    /// The file name template each video is named with (#2653): `{title}` at
    /// first, the last one used offered again; its box and subscription.
    pub(crate) template: String,
    pub(crate) template_input: Entity<InputState>,
    pub(crate) _template_subscription: Subscription,
    /// Whether the field chips ("Add a field") are shown under the box.
    pub(crate) show_fields: bool,
    /// The Subtitles list (#2670): the videos aren't looked up one by one, so
    /// it offers the last choice's languages, the interface's and English.
    pub(crate) subtitles: Vec<mdm_core::video::Subtitle>,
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
    /// Subtitle tracks offered by the quality menu (#3507).
    pub(crate) subtitles: Vec<mdm_core::browser_reply::VideoSubtitle>,
    /// Subtitle code shown checked in the menu, matching the saved choice.
    pub(crate) default_sub: Option<String>,
    /// The video has subtitles to save alone, so the menu may offer
    /// "Subtitles only" (#2731).
    pub(crate) subs_only: bool,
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
            subtitles: Vec::new(),
            default_sub: None,
            subs_only: false,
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
            subtitles: self.subtitles.clone(),
            default_sub: self.default_sub.clone(),
            subs_only: self.subs_only,
            ..Default::default()
        }
    }
}

/// Map the look-up's subtitle tracks for the browser's quality menu (#3507):
/// at most 32 tracks, the site's automatic captions capped at 12, and the
/// subtitle code the saved choice picks (#68) when the menu lists it.
fn menu_subtitles(
    subtitles: &[mdm_core::video::Subtitle],
    pref: &mdm_core::video::LookupSubs,
) -> (Vec<mdm_core::browser_reply::VideoSubtitle>, Option<String>) {
    if subtitles.is_empty() {
        return (Vec::new(), None);
    }
    let mut out = Vec::new();
    let mut auto_count = 0usize;
    for t in subtitles {
        if t.automatic {
            if auto_count >= 12 {
                continue;
            }
            auto_count += 1;
        }
        out.push(mdm_core::browser_reply::VideoSubtitle {
            code: t.code.clone(),
            label: t.name.clone(),
            automatic: t.automatic,
        });
        if out.len() >= 32 {
            break;
        }
    }
    let pick = mdm_core::video::pick_subtitle(subtitles, pref);
    let default_sub = pick
        .checked_sub(2)
        .and_then(|index| subtitles.get(index))
        .map(|s| s.code.clone())
        .filter(|code| out.iter().any(|s| s.code == *code));
    (out, default_sub)
}

/// What the Add sheet says when listing a playlist ended (#2731): a yt-dlp
/// failure as it came; a warning only when the list came short of the size
/// the site says, never for a whole list; and how many videos were listed
/// when some came.
fn playlist_list_error(
    count: usize,
    total: Option<u64>,
    done: bool,
    error: Option<String>,
    warning: Option<String>,
) -> Option<String> {
    if !done {
        return error;
    }
    let came_short = total.is_some_and(|total| (count as u64) < total);
    let why = error.or_else(|| warning.filter(|_| came_short));
    why.map(|e| {
        if count > 0 {
            fmt(
                tr("Listing stopped after {n} videos: {error}"),
                &[("n", &data(count)), ("error", &data(e))],
            )
        } else {
            e
        }
    })
}

impl Shell {
    /// Receive the video engine's answers on the UI thread.
    pub(crate) fn take_video_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = &self.video else {
            return;
        };
        let events = hub.take_events();
        if events.is_empty() {
            return;
        }
        let sub_pref = self.settings.video_subs.clone();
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
                    let template = if self.settings.playlist_name_template.trim().is_empty() {
                        mdm_core::settings::default_playlist_name_template()
                    } else {
                        self.settings.playlist_name_template.clone()
                    };
                    let template_input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(mdm_core::settings::default_playlist_name_template())
                            .default_value(template.clone())
                    });
                    let template_subscription = cx.subscribe_in(
                        &template_input,
                        window,
                        |this: &mut Self, state, event: &InputEvent, _window, cx| {
                            if matches!(event, InputEvent::Change) {
                                let value = state.read(cx).value().to_string();
                                if let Some(list) = &mut this.video_list {
                                    list.template = value.clone();
                                }
                                this.settings.playlist_name_template = value;
                                this.persist_settings();
                                cx.notify();
                            }
                        },
                    );
                    let subtitles = mdm_core::video::playlist_subtitles(
                        &self.settings.video_subs,
                        mdm_core::i18n::code(),
                    );
                    let pick = mdm_core::video::pick_subtitle(&subtitles, &self.settings.video_subs);
                    let embed = self.settings.video_subs.embed;
                    let shown_title = title.clone();
                    if let Some(sheet) = &mut self.surfaces.add
                        && !sheet.filename_dirty
                    {
                        sheet.filename = shown_title.clone();
                        sheet.filename_auto = shown_title.clone();
                        let input = sheet.filename_input.clone();
                        input.update(cx, |state, cx| state.set_value(shown_title, window, cx));
                    }
                    self.video_list = Some(PlaylistState {
                        title,
                        total,
                        entries: Vec::new(),
                        checked: Vec::new(),
                        done: false,
                        error: None,
                        url,
                        context: mdm_core::video::VideoContext::default(),
                        template,
                        template_input,
                        _template_subscription: template_subscription,
                        show_fields: false,
                        subtitles,
                    });
                    if let Some(sheet) = &mut self.surfaces.add {
                        sheet.subtitle_index = pick;
                        sheet.embed_subs = embed;
                    }
                    self.video_lookup = None;
                    self.video_state = fmt(tr("Listing the videos: {n}"), &[("n", &data(0))]).into();
                    list_page = Some(
                        self.video_list
                            .as_ref()
                            .map(|l| l.url.clone())
                            .unwrap_or_default(),
                    );
                }
                mdm_core::video::Event::List { title, total, entries, done, error, warning } => {
                    if let Some(list) = &mut self.video_list {
                        if !title.is_empty() {
                            list.title = title.clone();
                            if let Some(sheet) = &mut self.surfaces.add
                                && !sheet.filename_dirty
                            {
                                sheet.filename = title.clone();
                                sheet.filename_auto = title.clone();
                                let input = sheet.filename_input.clone();
                                input.update(cx, |state, cx| state.set_value(title, window, cx));
                            }
                        }
                        if total.is_some() {
                            list.total = total;
                        }
                        for entry in entries {
                            list.checked.push(!entry.unavailable);
                            list.entries.push(entry);
                        }
                        list.done = done;
                        list.error = playlist_list_error(
                            list.entries.len(),
                            list.total,
                            done,
                            error,
                            warning,
                        );
                    }
                    if let Some(sheet) = &mut self.surfaces.add {
                        sheet.parsing = false;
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
                                .then(mdm_core::browser_reply::js_runtime_notice);
                            slot.subs_only = false;
                            slot.lookup = Some(lookup);
                        }
                        Ok(lookup) => {
                            slot.notice = lookup
                                .needs_js_runtime
                                .then(mdm_core::browser_reply::js_runtime_notice);
                            let (subtitles, default_sub) =
                                menu_subtitles(&lookup.subtitles, &sub_pref);
                            slot.subs_only = !lookup.subtitles.is_empty();
                            slot.subtitles = subtitles;
                            slot.default_sub = default_sub;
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
                                    ..Default::default()
                                })
                                .collect();
                            slot.title = Some(lookup.title.clone());
                            slot.state = READY.into();
                            slot.lookup = Some(lookup);
                        }
                        Err(failure) => {
                            slot.state = FAILED.into();
                            slot.reason = Some(ERROR.into());
                            slot.message = Some(failure.message);
                            // #2973: an outdated system yt-dlp says so in the
                            // browser's quality menu, with its help link.
                            slot.notice = failure
                                .outdated_system_ytdlp
                                .then(mdm_core::browser_reply::outdated_system_ytdlp_notice);
                        }
                    }
                }
                mdm_core::video::Event::Lookup(Ok(lookup)) => {
                    self.video_runtime_missing = lookup.needs_js_runtime;
                    self.video_outdated = false;
                    if lookup.qualities.is_empty() {
                        self.video_failed(tr("No video this can download on that page").to_owned());
                        if let Some(sheet) = &mut self.surfaces.add {
                            sheet.video_checked.clear();
                        }
                    } else {
                        let quality_count = lookup.qualities.len();
                        // The best match comes first. Name the file after the
                        // page title with that format's extension, and select
                        // it so the single Download button knows what to get.
                        let best = lookup.qualities.first();
                        let suggested = best
                            .map(|q| suggested_filename(&lookup.title, &q.ext))
                            .unwrap_or_else(|| suggested_filename(&lookup.title, "mp4"));
                        // The last Subtitles choice is offered again (#68).
                        let sub_pick = mdm_core::video::pick_subtitle(
                            &lookup.subtitles,
                            &self.settings.video_subs,
                        );
                        let sub_embed = self.settings.video_subs.embed;
                        if let Some(sheet) = &mut self.surfaces.add {
                            sheet.quality_index = Some(0);
                            sheet.video_checked = vec![false; quality_count];
                            if let Some(first) = sheet.video_checked.first_mut() {
                                *first = true;
                            }
                            sheet.subtitle_index = sub_pick;
                            sheet.embed_subs = sub_embed;
                            sheet.thumb_checked = false;
                            sheet.subs_checked =
                                mdm_core::video::pref_ticked(&lookup.subtitles, &self.settings.video_subs);
                            sheet.filename = suggested.clone();
                            sheet.filename_auto = suggested.clone();
                            sheet.filename_dirty = false;
                            sheet.parsing = false;
                            let input = sheet.filename_input.clone();
                            input.update(cx, |state, cx| state.set_value(suggested, window, cx));
                        }
                        self.video_state.clear();
                        if let Some(sheet) = self.surfaces.add.as_mut() {
                            sheet.error = None;
                        }
                        self.video_lookup = Some(lookup);
                    }
                }
                mdm_core::video::Event::Lookup(Err(failure)) => {
                    self.video_failed(failure.message);
                    self.video_lookup = None;
                    if let Some(sheet) = &mut self.surfaces.add {
                        sheet.video_checked.clear();
                        sheet.thumb_checked = false;
                        sheet.subs_checked.clear();
                    }
                    self.video_runtime_missing = false;
                    self.video_outdated = failure.outdated_system_ytdlp;
                    if let Some(sheet) = &mut self.surfaces.add {
                        sheet.parsing = false;
                    }
                }
                mdm_core::video::Event::NeedInstall => {
                    self.video_failed(tr("yt-dlp is not installed (Tasks → Download video from a page installs it)").to_owned());
                    self.video_install = true;
                    if let Some(sheet) = &mut self.surfaces.add {
                        sheet.parsing = false;
                    }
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
                        // The original says nothing of a copy that arrived: the
                        // helper's row says which one is in use now, and the Add
                        // sheet goes back to what it was looking up.
                        Ok(_version) => {
                            self.helper_error = None;
                            self.video_state.clear();
                            // The Add sheet goes back to what it was looking
                            // up once the remedy it offered has arrived: a
                            // JavaScript runtime (#852), yt-dlp itself, or
                            // MDM's own copy replacing an outdated system one
                            // (#2973).
                            use mdm_core::helpers::HelperKind;
                            let redo = match kind {
                                HelperKind::JsRuntime => self.video_runtime_missing,
                                HelperKind::YtDlp => self.video_outdated || self.video_install,
                                _ => false,
                            };
                            if kind == HelperKind::JsRuntime {
                                self.video_runtime_missing = false;
                            }
                            if kind == HelperKind::YtDlp {
                                self.video_outdated = false;
                            }
                            self.video_install = false;
                            if redo {
                                let url = self
                                    .surfaces
                                    .add
                                    .as_ref()
                                    .map(|sheet| sheet.url.clone())
                                    .unwrap_or_default();
                                if !url.trim().is_empty() {
                                    self.lookup_video(&url);
                                }
                            }
                        }
                        Err(why) => {
                            // Said on the helper's own card too: there the person
                            // asked for it, and the Add sheet may be closed.
                            self.helper_error = Some((kind, why.clone()));
                            self.video_failed(fmt(
                                tr("{what} could not be installed: {error}"),
                                &[("what", tr(name)), ("error", &data(why))],
                            ));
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
            self.video_failed(why);
        }
        cx.notify();
    }
    /// The browser's questions as the original's own native host asks them
    /// over the shared command channel (`mdm-ipc`): the popup's list, its
    /// buttons, the quality menu, and the extension's controls. None: the
    /// command is not one of them.
    ///
    /// The answers are the same JSON the extension already reads from this
    /// program's own helper (`browser_reply`): one extension, one protocol, so
    /// the stock host and extension work with either interface.
    pub(crate) fn browser_answer(
        &mut self,
        cmd: &mdm_ipc::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        // The stock native host parses the line itself: no `ok`/`recent`
        // wrapper (that was this program's own, now removed, helper).

        if let Some(ask) = &cmd.recent {
            let answer =
                mdm_core::browser_reply::recent_answer(&self.tasks, ask, self.total_rate());
            return Some(json_line(&answer));
        }
        if let Some(act) = &cmd.recent_act {
            let answer = self.recent_act(act, window, cx);
            return Some(json_line(&answer));
        }
        if let Some(lookup) = &cmd.video_lookup {
            let target = mdm_core::browser_reply::lookup_target(lookup, cmd);
            let answer = self.browser_lookup(lookup, target, cmd.clone());
            return Some(json_line(&answer));
        }
        if let Some(token) = &cmd.video_poll {
            let answer = self.browser_poll(token);
            return Some(json_line(&answer));
        }
        if let Some(pick) = &cmd.video_pick {
            let answer = self.browser_pick(pick, cx);
            return Some(json_line(&answer));
        }
        if !cmd.links.is_empty() || cmd.links_part.is_some() {
            let answer = self.take_link_batch(cmd.links.clone(), cmd.links_part.clone(), cx);
            return Some(json_line(&answer));
        }
        if let Some(host) = &cmd.panel_hide_site {
            self.ui_control("hide-site", Some(host), cx);
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        if let Some(host) = &cmd.panel_show_site {
            self.ui_control("show-site", Some(host), cx);
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        if let Some(host) = &cmd.exclude_site {
            self.ui_control("exclude-site", Some(host), cx);
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        if let Some(host) = &cmd.include_site {
            self.ui_control("include-site", Some(host), cx);
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        if let Some(address) = &cmd.show_download {
            self.ui_control("show-download", Some(address), cx);
            self.raise_window(window, cx);
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        // The extension's "options" buttons, and the windows a script asks for.
        if let Some(name) = &cmd.show {
            let tab = match name.as_str() {
                "options:types" | "options:saveto" | "options:downloads" => {
                    settings::SimpleTab::Downloads
                }
                "options:connection" | "options:proxy" | "options:logins" => {
                    settings::SimpleTab::Network
                }
                "options:torrents" => settings::SimpleTab::Torrents,
                "options:helpers" | "options:remote" => settings::SimpleTab::BrowserTools,
                _ => settings::SimpleTab::General,
            };
            self.open_settings_tab(tab, cx);
            self.raise_window(window, cx);
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        // The button over a video: this build has no window of its own for it,
        // so the Add sheet opens on the page and lists its qualities.
        if let Some(page) = &cmd.video_page {
            self.surfaces.pending_add_url = Some(page.clone());
            // The page's own cookies sign it in, as for any browser download.
            self.surfaces.pending_add_context = Some(cmd.clone());
            self.raise_window(window, cx);
            // #3163: the MCP server's add_download asks whether the window opened.
            if cmd.video_page_answer && !cmd.remote {
                return Some(json_line(&mdm_ipc::api::AddAnswer::default()));
            }
            return Some(json_line(&serde_json::json!({ "ok": true })));
        }
        None
    }

    /// Start a quality-menu look-up for the browser, or report the one in
    /// flight. A new request replaces an expired one; a fresh one is `busy`.
    pub(crate) fn browser_lookup(
        &mut self,
        req: &mdm_ipc::VideoLookup,
        target: String,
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
            hub.lookup_for_browser(target, token, context);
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
        pick: &mdm_ipc::VideoPick,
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
        let sub_pref = self.settings.video_subs.clone();
        let cant = || mdm_core::browser_reply::VideoLookupAnswer {
            state: "cant".into(),
            ..Default::default()
        };
        // #2731: Subtitles only from the menu's own choice; otherwise the
        // picked quality, with the subtitle track the menu chose (#3507).
        let (selector, quality, subs) = if pick.subs_only {
            if lookup.subtitles.is_empty() {
                return cant();
            }
            let subs = match pick.sub_lang.as_deref() {
                Some(code) if !code.is_empty() => {
                    let found = lookup
                        .subtitles
                        .iter()
                        .find(|s| {
                            s.code == code
                                && pick.sub_auto.is_none_or(|a| s.automatic == a)
                        })
                        .or_else(|| lookup.subtitles.iter().find(|s| s.code == code));
                    match found {
                        Some(s) => mdm_core::video::LookupSubs {
                            langs: vec![s.code.clone()],
                            automatic: s.automatic,
                            embed: false,
                        },
                        None => mdm_core::video::subs_only_default(
                            &lookup.subtitles,
                            lookup.language.as_deref(),
                            &sub_pref,
                        ),
                    }
                }
                _ => mdm_core::video::subs_only_default(
                    &lookup.subtitles,
                    lookup.language.as_deref(),
                    &sub_pref,
                ),
            };
            (
                mdm_tools::resolve::SUBS_ONLY.to_owned(),
                mdm_core::video::subtitles_only_quality(),
                subs,
            )
        } else {
            let Some(quality) = lookup.qualities.get(pick.choice).cloned() else {
                return cant();
            };
            let audio = quality.height.is_none();
            let embed = sub_pref.embed && !audio;
            let default_pick = || {
                let index = mdm_core::video::pick_subtitle(&lookup.subtitles, &sub_pref);
                mdm_core::video::chosen_subs(&lookup.subtitles, index, embed)
            };
            let subs = match pick.sub_lang.as_deref() {
                Some("") => mdm_core::video::LookupSubs {
                    embed,
                    ..Default::default()
                },
                Some(code) => {
                    let found = lookup
                        .subtitles
                        .iter()
                        .find(|s| {
                            s.code == code
                                && pick.sub_auto.is_none_or(|a| s.automatic == a)
                        })
                        .or_else(|| lookup.subtitles.iter().find(|s| s.code == code));
                    match found {
                        Some(s) => mdm_core::video::LookupSubs {
                            langs: vec![s.code.clone()],
                            automatic: s.automatic,
                            embed,
                        },
                        None => default_pick(),
                    }
                }
                None => default_pick(),
            };
            (quality.selector.clone(), quality, subs)
        };
        let dir = self.settings.save_to.clone();
        // The file it is saved in (#2667): the one the picker remembered, an
        // MKV only for a video and only with ffmpeg.
        let ffmpeg =
            mdm_core::helpers::status(mdm_core::helpers::HelperKind::Ffmpeg).is_some();
        let container = mdm_core::video::container_for(&quality, self.settings.video_container, ffmpeg);
        let ext = mdm_core::video::saved_ext(&quality, container);
        let name = suggested_filename(&lookup.title, &ext);
        self.start_video(
            lookup.url.clone(),
            selector,
            dir,
            name,
            lookup.context.clone(),
            lookup.info.clone(),
            subs,
            container,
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
        part: Option<mdm_ipc::LinksPart>,
        cx: &mut Context<Self>,
    ) -> serde_json::Value {
        let ready: Vec<String> = match part {
            None => urls,
            Some(part) if !part.valid() => {
                return serde_json::json!({ "ok": false, "why": "bad-part" });
            }
            Some(part) => {
                let entry = self.link_batches.entry(part.batch.clone()).or_insert((
                    part.count as usize,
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
        let hold = self.settings.only_add_to_queue;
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
                    None,
                    hold,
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
            "open-options" => self.open_settings_tab(settings::SimpleTab::General, cx),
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
                    .any(|pattern| {
                        mdm_core::address::parse_address(url)
                            .is_ok_and(|url| mdm_ipc::siterules::matches(&url, pattern))
                    });
            }
            "show-site" | "hide-site" => {}
            _ => {}
        }
        false
    }
    /// Act on one download on behalf of the browser popup's buttons.
    pub(crate) fn recent_act(
        &mut self,
        act: &mdm_ipc::RecentAct,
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

#[cfg(test)]
mod tests {
    use super::{menu_subtitles, playlist_list_error, BrowserLookup};

    fn track(code: &str, automatic: bool) -> mdm_core::video::Subtitle {
        mdm_core::video::Subtitle {
            code: code.to_owned(),
            name: code.to_owned(),
            automatic,
        }
    }

    #[test]
    fn menu_subtitles_maps_and_caps_tracks() {
        let subs = vec![
            track("de", false),
            track("fr", false),
            track("en", true),
        ];
        let pref = mdm_core::video::LookupSubs {
            langs: vec!["fr".into()],
            ..Default::default()
        };
        let (menu, default) = menu_subtitles(&subs, &pref);
        assert_eq!(menu.len(), 3);
        assert_eq!(default.as_deref(), Some("fr"));
        assert_eq!(menu[2].label, "en");
        assert!(menu[2].automatic);

        let mut many: Vec<_> = (0..20).map(|i| track(&format!("a{i}"), true)).collect();
        many.push(track("de", false));
        let (menu, _) = menu_subtitles(&many, &mdm_core::video::LookupSubs::default());
        assert_eq!(menu.iter().filter(|s| s.automatic).count(), 12);
        assert!(menu.len() <= 32);
        assert!(menu.iter().any(|s| s.code == "de" && !s.automatic));
    }

    #[test]
    fn browser_answer_carries_subtitle_tracks() {
        let mut slot = BrowserLookup::new("tok".into(), None);
        slot.title = Some("Video".into());
        slot.subtitles.push(mdm_core::browser_reply::VideoSubtitle {
            code: "de".into(),
            label: "Deutsch".into(),
            automatic: false,
        });
        slot.default_sub = Some("de".into());
        slot.subs_only = true;
        let answer = slot.answer();
        assert_eq!(answer.token.as_deref(), Some("tok"));
        assert_eq!(answer.subtitles.len(), 1);
        assert_eq!(answer.default_sub.as_deref(), Some("de"));
        assert!(answer.subs_only);
        let json = serde_json::to_value(&answer).unwrap();
        assert_eq!(json["subs_only"], true);
        assert_eq!(json["subtitles"][0]["code"], "de");
    }

    #[test]
    fn playlist_warning_only_for_a_list_that_came_short() {
        let gave_up = "Incomplete data received. Giving up after 3 retries".to_owned();
        let short = playlist_list_error(100, Some(250), true, None, Some(gave_up.clone()))
            .expect("said");
        assert!(short.contains("100") && short.contains("Giving up"), "{short}");
        assert!(
            playlist_list_error(250, Some(250), true, None, Some(gave_up.clone())).is_none()
        );
        let failed = playlist_list_error(
            100,
            Some(250),
            true,
            Some("HTTP Error 429: Too Many Requests".into()),
            Some(gave_up),
        )
        .expect("failed");
        assert!(failed.contains("429"), "{failed}");
        assert!(playlist_list_error(0, Some(10), true, None, Some("x".into())).is_some());
    }
}
