//! The shell: one window, one sidebar, a route inside it.
//!
//! Nothing here opens a second window. Downloads, the settings (three columns:
//! sidebar, sections, content — PLAN.md §2.2), queues and the scheduler all
//! swap the same content area.
//!
//! The rows come from [`mdm_core`]; this file paints them and turns clicks into
//! [`Pick`]s. No rule about what a download *is* lives here.

use crate::settings_view::setting_group;
use crate::theme::{self, Tokens, layout};
use chrono::{Datelike as _, Timelike as _};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
// The look-up is `tr`, not `t`: in this crate `t` is the theme's tokens.
use mdm_core::i18n::{self, fmt, tc, tn, t as tr};
use mdm_core::settings::{ProxyMode, StartupView};
use mdm_core::{Category, Pick, Selection, Settings, Status, Task, ago, bytes, eta, rate};
use mdm_jobs::{Job, Runner};

/// Which downloads the list shows: the sidebar's rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    All,
    Unfinished,
    Done,
    Failed,
    Category(Category),
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            View::All => tr("All Downloads"),
            View::Unfinished => tr("Unfinished"),
            View::Done => tr("Finished"),
            View::Failed => tc("extension", "Failed"),
            View::Category(category) => category.label(),
        }
    }

    /// Does `task` belong in this view?
    pub fn matches(self, task: &Task) -> bool {
        match self {
            View::All => true,
            View::Unfinished => task.status != Status::Done,
            View::Done => task.status == Status::Done,
            View::Failed => task.status == Status::Failed,
            View::Category(category) => task.category == category,
        }
    }

    /// What the list says when this view has nothing.
    pub fn empty_hint(self) -> &'static str {
        match self {
            View::All => tr("Paste a link, or press “＋ New” at the top right"),
            _ => tr("This category or queue holds no downloads yet."),
        }
    }
}

/// What the content area shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    Downloads(View),
    Settings(Section),
    Queues,
    Scheduler,
}

/// The settings sections: the twelve pages the egui program had, plus
/// Appearance (light/dark, accent, density).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    General,
    Appearance,
    FileTypes,
    SaveTo,
    Downloads,
    Connection,
    Proxy,
    Logins,
    Accounts,
    Sounds,
    Regional,
    Archives,
    Helpers,
    Remote,
}

impl Section {
    pub const ALL: [Section; 14] = [
        Section::General,
        Section::Appearance,
        Section::FileTypes,
        Section::SaveTo,
        Section::Downloads,
        Section::Connection,
        Section::Proxy,
        Section::Logins,
        Section::Accounts,
        Section::Sounds,
        Section::Regional,
        Section::Archives,
        Section::Helpers,
        Section::Remote,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::General => tr("General"),
            Section::Appearance => tr("Appearance"),
            Section::FileTypes => tr("File types"),
            Section::SaveTo => tr("Save To"),
            Section::Downloads => tr("Downloads"),
            Section::Connection => tr("Connection"),
            Section::Proxy => tr("Proxy / Socks"),
            Section::Logins => tr("Site logins"),
            Section::Accounts => tr("Accounts"),
            Section::Sounds => tr("Sounds"),
            Section::Regional => tr("Regional"),
            Section::Archives => tr("Archives"),
            Section::Helpers => tr("Tools"),
            Section::Remote => tr("Remote control"),
        }
    }
}

/// How tall a list row is. The Appearance page sets it; the list reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    Compact,
    #[default]
    Regular,
    Cozy,
}

impl Density {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Density::Compact => tr("Compact"),
            Density::Regular => tr("Regular"),
            Density::Cozy => tr("Cozy"),
        }
    }

    pub const ALL: [Density; 3] = [Density::Compact, Density::Regular, Density::Cozy];

    /// The row's inner padding and the gap between its two lines.
    fn padding(self) -> (f32, f32) {
        match self {
            Density::Compact => (8.0, 4.0),
            Density::Regular => (12.0, 8.0),
            Density::Cozy => (16.0, 12.0),
        }
    }
}

/// One editable row of the site-rule table. The fields are kept in step with
/// the saved rule by subscriptions, so editing a cell changes the rule at once.
pub(crate) struct SiteRuleInputs {
    pub(crate) site: Entity<InputState>,
    pub(crate) connections: Entity<InputState>,
    pub(crate) agent: Entity<InputState>,
    pub(crate) headers: Entity<InputState>,
    pub(crate) _subs: Vec<Subscription>,
}

impl SiteRuleInputs {
    /// Build one row from a saved rule. Each field writes back into the rule
    /// at `at` as it changes, so there is no separate save step.
    pub(crate) fn new(
        rule: &mdm_core::siterules::SiteRule,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let site = cx.new(|cx| InputState::new(window, cx).default_value(rule.site.clone()));
        let connections = cx.new(|cx| {
            InputState::new(window, cx).default_value(rule.connections.to_string())
        });
        let agent = cx.new(|cx| InputState::new(window, cx).default_value(rule.user_agent.clone()));
        let headers = cx.new(|cx| {
            InputState::new(window, cx).default_value(
                rule.headers
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        });
        let mut subs = Vec::new();

        subs.push(cx.subscribe_in(&site, window, move |this, state, _event: &InputEvent, _window, cx| {
            let value = state.read(cx).value().to_string();
            if let Some(rule) = this.settings.site_rules.get_mut(at) {
                rule.site = value;
                this.persist_settings();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&connections, window, move |this, state, _event: &InputEvent, _window, cx| {
            let value = state.read(cx).value().trim().parse::<u32>().unwrap_or(0).clamp(
                mdm_core::settings::MIN_CONNECTIONS,
                mdm_core::settings::MAX_CONNECTIONS,
            );
            if let Some(rule) = this.settings.site_rules.get_mut(at) {
                rule.connections = value;
                this.persist_settings();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&agent, window, move |this, state, _event: &InputEvent, _window, cx| {
            let value = state.read(cx).value().trim().to_string();
            if let Some(rule) = this.settings.site_rules.get_mut(at) {
                rule.user_agent = value;
                this.persist_settings();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&headers, window, move |this, state, _event: &InputEvent, _window, cx| {
            let headers = state
                .read(cx)
                .value()
                .lines()
                .filter_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    let name = name.trim();
                    let value = value.trim();
                    (!name.is_empty() && !value.is_empty())
                        .then(|| (name.to_owned(), value.to_owned()))
                })
                .collect();
            if let Some(rule) = this.settings.site_rules.get_mut(at) {
                rule.headers = headers;
                this.persist_settings();
                cx.notify();
            }
        }));
        Self { site, connections, agent, headers, _subs: subs }
    }
}

/// Which group of video qualities the Add sheet shows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum QualityTab {
    #[default]
    Video,
    Audio,
}

/// The Add sheet: the link, editable, and where it will land.
pub(crate) struct AddSheet {
    input: Entity<InputState>,
    url: String,
    filename: String,
    filename_input: Entity<InputState>,
    dir: std::path::PathBuf,
    error: Option<String>,
    quality_tab: QualityTab,
    quality_index: Option<usize>,
}

/// What the clipboard offered: a link, and why there is none when there isn't.
fn clipboard_link() -> (String, Option<String>) {
    match read_clipboard() {
        Some(text) if looks_like_link(&text) => (text.trim().to_string(), None),
        Some(_) => (String::new(), Some(tr("No download link in the clipboard").into())),
        None => (String::new(), Some(tr("The clipboard can't be read").into())),
    }
}

/// What ⌘K can take you to.
#[derive(Clone, Copy)]
enum CommandKind {
    All,
    Unfinished,
    Done,
    Failed,
    Queues,
    Scheduler,
    Settings(Section),
}

impl CommandKind {
    /// The palette row's name, in the interface's language.
    fn label(self) -> String {
        match self {
            CommandKind::All => tr("All Downloads").to_owned(),
            CommandKind::Unfinished => tr("Unfinished").to_owned(),
            CommandKind::Done => tr("Finished").to_owned(),
            CommandKind::Failed => tc("extension", "Failed").to_owned(),
            CommandKind::Queues => tr("Queues").to_owned(),
            CommandKind::Scheduler => tr("Scheduler").to_owned(),
            CommandKind::Settings(section) => fmt(
                tr("Settings · {page}"),
                &[("page", tr(section.label()))],
            ),
        }
    }
}

/// `value` as data inside a translated sentence (a number, a path, a reason): a
/// left-to-right isolate, so an Arabic or Hebrew window keeps it in order.
fn data(value: impl std::fmt::Display) -> String {
    i18n::ltr(&value.to_string())
}

/// A weekday chip's letters: the day's name in the interface's language, short
/// enough for a 30 px chip — one character where the script is Chinese,
/// Japanese or Korean, three where it is not (`Sun`, `Mon`…).
fn weekday_label(day: usize) -> String {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let name = tr(DAYS[day.min(6)]);
    let take = if i18n::cjk() { 1 } else { 3 };
    name.chars().take(take).collect()
}

const COMMANDS: &[CommandKind] = &[
    CommandKind::All,
    CommandKind::Unfinished,
    CommandKind::Done,
    CommandKind::Failed,
    CommandKind::Queues,
    CommandKind::Scheduler,
    CommandKind::Settings(Section::General),
    CommandKind::Settings(Section::Appearance),
    CommandKind::Settings(Section::FileTypes),
    CommandKind::Settings(Section::SaveTo),
    CommandKind::Settings(Section::Downloads),
    CommandKind::Settings(Section::Connection),
    CommandKind::Settings(Section::Proxy),
    CommandKind::Settings(Section::Sounds),
    CommandKind::Settings(Section::Archives),
    CommandKind::Settings(Section::Helpers),
];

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
            dir.join(format!("misterdownloadmanager-nmhost{}", std::env::consts::EXE_SUFFIX))
                .to_string_lossy()
                .to_string(),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        ours.push(
            std::path::PathBuf::from(home)
                .join(".local/bin")
                .join(format!("misterdownloadmanager-nmhost{}", std::env::consts::EXE_SUFFIX))
                .to_string_lossy()
                .to_string(),
        );
    }
    let support = home.join("Library/Application Support");
    for folder in ["Google/Chrome", "Vivaldi", "Mozilla", "Chromium", "Microsoft Edge"] {
        let manifest = support.join(folder).join("NativeMessagingHosts/com.misterdownloadmanager.gpui.host.json");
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

/// Which proxy field an input box edits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProxyField {
    Url,
    User,
    Password,
    Script,
}

/// Which protocol the manual proxy applies to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProxyToggle {
    Http,
    Https,
}

/// Which of a schedule's two times a control edits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Start,
    Stop,
}

impl Which {
    fn label(self) -> &'static str {
        match self {
            Which::Start => "start",
            Which::Stop => "stop",
        }
    }
}

/// How the list is ordered.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SortKey {
    /// Newest first: the order the list is read in.
    #[default]
    Added,
    Name,
    Size,
    Progress,
    Status,
}

impl SortKey {
    pub const ALL: [SortKey; 5] = [
        SortKey::Added,
        SortKey::Name,
        SortKey::Size,
        SortKey::Progress,
        SortKey::Status,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Added => tr("Date added"),
            SortKey::Name => tr("File name"),
            SortKey::Size => tr("Size"),
            SortKey::Progress => tr("Progress"),
            SortKey::Status => tr("Status"),
        }
    }
}

/// The row menu: a right click's position, and the row it was on.
#[derive(Clone, Copy)]
pub(crate) struct RowMenu {
    at: Point<Pixels>,
    row: usize,
}

/// A quality-menu look-up the browser's extension asked for. One at a time:
/// the menu can only show one page's choices, and a new request replaces the
/// old one. Kept for a few minutes so a slow menu can still pick a choice.
pub(crate) struct BrowserLookup {
    token: String,
    created: std::time::Instant,
    state: String,
    title: Option<String>,
    choices: Vec<mdm_core::browser_reply::VideoChoice>,
    reason: Option<String>,
    message: Option<String>,
    lookup: Option<mdm_core::video::Lookup>,
}

impl BrowserLookup {
    fn new(token: String) -> Self {
        Self {
            token,
            created: std::time::Instant::now(),
            state: mdm_core::browser_reply::lookup::PENDING.into(),
            title: None,
            choices: Vec::new(),
            reason: None,
            message: None,
            lookup: None,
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
        }
    }
}

/// The "Verify checksum…" dialog on a task: paste the published hash, see
/// whether the saved file matches it.
pub(crate) struct ChecksumDialog {
    row: usize,
    input: Entity<InputState>,
    result: String,
}

/// What a "move to trash?" confirmation does once accepted.
enum ConfirmAction {
    TrashSelection,
    TrashRow(usize),
}

pub(crate) struct ConfirmDialog {
    text: String,
    action: ConfirmAction,
}

pub struct Shell {
    pub(crate) route: Route,
    pub(crate) dark: bool,
    pub(crate) density: Density,
    pub(crate) focus: FocusHandle,
    pub(crate) runner: Runner,
    pub(crate) jobs: Vec<Job>,
    pub(crate) next_id: u64,
    pub(crate) add: Option<AddSheet>,
    pub(crate) _add_subscription: Option<Subscription>,
    pub(crate) _add_filename_subscription: Option<Subscription>,
    pub(crate) menu: Option<RowMenu>,
    pub(crate) checksum_dialog: Option<ChecksumDialog>,
    pub(crate) confirm_dialog: Option<ConfirmDialog>,
    pub(crate) general_note: String,
    pub(crate) settings: Settings,
    pub(crate) sort: SortKey,
    pub(crate) last_tick: Option<u32>,
    pub(crate) bounds_dirty: bool,
    pub(crate) bounds_saved: std::time::Instant,
    pub(crate) descending: bool,
    pub(crate) search: Entity<InputState>,
    pub(crate) query: String,
    pub(crate) _search_subscription: Subscription,
    pub(crate) section_search: Entity<InputState>,
    pub(crate) section_query: String,
    pub(crate) _section_search_subscription: Subscription,
    pub(crate) proxy_url: Entity<InputState>,
    pub(crate) proxy_user: Entity<InputState>,
    pub(crate) proxy_password: Entity<InputState>,
    pub(crate) proxy_script: Entity<InputState>,
    pub(crate) _proxy_subscriptions: Vec<Subscription>,
    pub(crate) site_inputs: Vec<SiteRuleInputs>,
    pub(crate) command: Entity<CommandState>,
    pub(crate) command_open: bool,
    pub(crate) video: Option<mdm_core::video::VideoHub>,
    pub(crate) video_lookup: Option<mdm_core::video::Lookup>,
    pub(crate) video_state: String,
    pub(crate) video_install: bool,
    pub(crate) browser_lookup: Option<BrowserLookup>,
    pub(crate) link_batches: std::collections::HashMap<String, (usize, usize, Vec<String>)>,
    pub(crate) helper_status: String,
    pub(crate) helper_busy: Option<mdm_core::helpers::HelperKind>,
    pub(crate) helper_ytdlp_path: Entity<InputState>,
    pub(crate) helper_ffmpeg_path: Entity<InputState>,
    pub(crate) browser_ipc: Option<mdm_core::browser_ipc::BrowserIpc>,
    pub(crate) host_registered: bool,
    pub(crate) extension_browsers: Vec<(String, String)>,
    pub(crate) extension_poll: u32,
    pub(crate) tasks: Vec<Task>,
    pub(crate) selection: Selection,
}

impl Shell {
    pub fn new(window: &mut Window, _cx: &mut Context<Self>) -> Self {
        // The list comes back from the last run: what was moving is paused now.
        let mut tasks = mdm_core::store::load().unwrap_or_else(|why| {
            eprintln!("the download list could not be read: {why}");
            Vec::new()
        });
        // A video job lives only in the engine while the app runs; a saved
        // video row has no job to poll after a restart. Mark it stopped so it
        // doesn't spin as "running" forever.
        for task in &mut tasks {
            if task.video_id.is_some() && task.status.is_active() {
                task.status = Status::Paused;
                task.rate = 0;
                task.error = Some(tr("Choose the quality again after a restart").into());
            }
        }
        let mut selection = Selection::default();
        if let Some(first) = tasks.first() {
            selection.set(first.id);
        }
        let next_id = tasks.iter().map(|t| t.id).max().unwrap_or(0);
        let search = _cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tc("extension", "Search downloads"))
                .clean_on_escape()
        });
        // Typing has to re-run the filter, so the field's changes wake the shell.
        let subscription = _cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query = state.read(cx).value().to_string();
                    this.sync_selection();
                    cx.notify();
                }
            },
        );
        // A route can be picked from the environment for screenshots; the
        // same trick starts the settings search with a term already in it.
        let initial_query = std::env::var("MDM_SETTINGS_QUERY").unwrap_or_default();
        let section_search = _cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("⌘F to search the settings"))
                .clean_on_escape()
                .default_value(initial_query.clone())
        });
        let section_search_subscription = _cx.subscribe_in(
            &section_search,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.section_query = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );
        let settings = mdm_core::settings::load().unwrap_or_else(|why| {
            eprintln!("the settings could not be read: {why}");
            Settings::default()
        });
        let proxy_url = _cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://127.0.0.1:8080")
                .default_value(settings.proxy.url.clone())
        });
        let proxy_user = _cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Username (optional)"))
                .default_value(settings.proxy.user.clone())
        });
        let proxy_password = _cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Password (optional)"))
                .default_value(settings.proxy.password.clone())
        });
        let proxy_script = _cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("function FindProxyForURL(url, host) { ... }")
                .default_value(settings.proxy.script.clone())
        });
        let mut proxy_subscriptions = Vec::new();
        for (field, input) in [
            (ProxyField::Url, &proxy_url),
            (ProxyField::User, &proxy_user),
            (ProxyField::Password, &proxy_password),
            (ProxyField::Script, &proxy_script),
        ] {
            proxy_subscriptions.push(_cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.set_proxy_field(field, state.read(cx).value().to_string(), cx);
                    }
                },
            ));
        }
        let helper_ytdlp_path = _cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Your own yt-dlp (optional)"))
        });
        let helper_ffmpeg_path = _cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Your own ffmpeg (optional)"))
        });
        let site_inputs = settings
            .site_rules
            .iter()
            .enumerate()
            .map(|(at, rule)| SiteRuleInputs::new(rule, at, window, _cx))
            .collect();
        let command = _cx.new(|cx| CommandState::new(window, cx));
        let mut shell = Self {
            route: start_route(),
            dark: std::env::var_os("MDM_DARK").is_some(),
            density: Density::default(),
            focus: _cx.focus_handle(),
            runner: Runner::new().expect("could not start the download runtime"),
            jobs: Vec::new(),
            next_id,
            add: None,
            _add_subscription: None,
            _add_filename_subscription: None,
            menu: None,
            checksum_dialog: None,
            confirm_dialog: None,
            general_note: String::new(),
            search,
            query: String::new(),
            _search_subscription: subscription,
            section_search,
            section_query: initial_query,
            _section_search_subscription: section_search_subscription,
            proxy_url,
            proxy_user,
            proxy_password,
            proxy_script,
            _proxy_subscriptions: proxy_subscriptions,
            site_inputs,
            command,
            command_open: std::env::var_os("MDM_COMMAND_PALETTE").is_some(),
            video: mdm_core::video::VideoHub::new(),
            video_lookup: None,
            video_state: String::new(),
            video_install: false,
            browser_lookup: None,
            link_batches: std::collections::HashMap::new(),
            helper_status: String::new(),
            helper_busy: None,
            helper_ytdlp_path,
            helper_ffmpeg_path,
            browser_ipc: None, // started below once the registration is known
            host_registered: query_host_status(),
            extension_browsers: mdm_core::extension_seen::browsers(),
            extension_poll: 0,
            settings,
            sort: SortKey::Added,
            descending: true,
            last_tick: None,
            bounds_dirty: false,
            bounds_saved: std::time::Instant::now(),
            tasks,
            selection,
        };

        if shell.command_open {
            let palette = shell.command.clone();
            palette.update(_cx, |state, cx| state.focus(window, cx));
        }

        let _bounds = _cx.observe_window_bounds(window, |this, window, cx| {
            let bounds = window.bounds();
            this.settings.window = Some((
                bounds.origin.x.into(),
                bounds.origin.y.into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
            ));
            this.bounds_dirty = true;
            cx.notify();
        });

        // The rows the engine drives are refreshed on this loop; nothing else
        // wakes the window while a download runs.
        _cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(120))
                    .await;
                if this
                    .update_in(cx, |shell, window, cx| {
                        // Links from another launch join the queue like any
                        // other download; the shell owns the whole pipeline.
                        for url in crate::take_links() {
                            shell.start_download(url, String::new(), cx);
                        }
                        // Only listen for our extension while our host is
                        // registered; unregistering drops the endpoint too.
                        shell.sync_browser_ipc();
                        shell.take_video_events(window, cx);
                        shell.take_requests(cx);
                        if let Some(ipc) = &shell.browser_ipc {
                            ipc.repair();
                        }
                        // The helper writes `hello` notes from its own
                        // process; pick them up while the settings page is
                        // open, so detection appears without a restart.
                        shell.extension_poll += 1;
                        if shell.extension_poll >= 16 {
                            shell.extension_poll = 0;
                            // Whether we own the browser endpoint affects
                            // every page (downloads must stop coming here
                            // after "remove"), so check it everywhere.
                            let registered = query_host_status();
                            if registered != shell.host_registered {
                                shell.host_registered = registered;
                                cx.notify();
                            }
                            if matches!(shell.route, Route::Settings(_)) {
                                let seen = mdm_core::extension_seen::browsers();
                                if seen != shell.extension_browsers {
                                    shell.extension_browsers = seen;
                                    cx.notify();
                                }
                            }
                        }
                        shell.poll_videos(cx);
                        shell.poll_jobs(cx);
                        shell.tick_schedule(cx);
                        shell.save_bounds_if_dirty();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        if let Ok(url) = std::env::var("MDM_ADD_URL") {
            let checksum = std::env::var("MDM_ADD_CHECKSUM").unwrap_or_default();
            shell.start_download(url, checksum, _cx);
        }
        // Rows that were waiting when the program closed keep waiting only
        // until there is a slot for them.
        shell.pump(_cx);
        shell
    }

    pub(crate) fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        self.route = route;
        self.sync_selection();
        cx.notify();
    }

    /// Keeps the selection inside what the list shows: a filter or a query can
    /// leave it on a row that is no longer there.
    fn sync_selection(&mut self) {
        let visible = self.visible();
        let focus_shown = self
            .selection
            .focus()
            .is_some_and(|id| visible.iter().any(|ix| self.tasks[*ix].id == id));
        if !focus_shown {
            match visible.first() {
                Some(ix) => self.selection.set(self.tasks[*ix].id),
                None => self.selection = Selection::default(),
            }
        }
    }

    /// Writes the list where the next run finds it. Cheap enough to do on every
    /// change: a few rows of JSON.
    fn persist(&self) {
        // A private window's downloads stay in memory unless asked to keep
        // them; their cookies are never written either way.
        let to_save: Vec<Task> = if self.settings.keep_private_downloads {
            self.tasks.clone()
        } else {
            self.tasks.iter().filter(|task| !task.private).cloned().collect()
        };
        if let Err(why) = mdm_core::store::save(&to_save) {
            eprintln!("the download list could not be written: {why}");
        }
    }

    /// A row's own cap wins; 0 means the global setting decides.
    pub(crate) fn limit_for(&self, task: &Task) -> Option<u64> {
        if task.speed_limit > 0 {
            Some(task.speed_limit)
        } else {
            self.settings.speed_limit_bytes()
        }
    }

    /// Push the current caps into a running job, and remember them on disk.
    pub(crate) fn apply_limit(&mut self, at: usize, cx: &mut Context<Self>) {
        let (id, limit) = {
            let task = &self.tasks[at];
            (task.id, self.limit_for(task))
        };
        if let Some(job) = self.jobs.iter().find(|job| job.id() == id) {
            job.set_limit(limit);
        }
        self.persist();
        cx.notify();
    }

    /// Looks at the clock once a tick: has a scheduled start or stop passed?
    fn tick_schedule(&mut self, cx: &mut Context<Self>) {
        let now = chrono::Local::now();
        let time = now.time();
        let seconds = time.hour() * 3600 + time.minute() * 60 + time.second();
        let weekday = now.weekday().num_days_from_sunday() as usize;

        let previous = self.last_tick.replace(seconds);
        let Some(previous) = previous else {
            return;
        };
        // Nothing to do on the tick that set the baseline, or when the clock
        // did not move (the loop runs faster than a second).
        if previous == seconds {
            return;
        }

        match mdm_core::due(&self.settings.schedule, weekday, previous, seconds) {
            Some(mdm_core::Action::Start) => {
                // The whole queue may go: everything stopped or waiting starts.
                for at in 0..self.tasks.len() {
                    if !self.tasks[at].status.is_active() {
                        if let Some(slot) = self.tasks.get_mut(at) {
                            slot.status = Status::Queued;
                        }
                    }
                }
                self.persist();
                self.pump(cx);
            }
            Some(mdm_core::Action::Stop) => {
                for at in 0..self.tasks.len() {
                    if self.tasks[at].status.is_active() {
                        self.stop_at(at, cx);
                    }
                }
                self.persist();
            }
            None => {}
        }
    }

    /// Writes the window's place at most every couple of seconds: a drag sends
    /// an event per pixel, and the file is not worth that many writes.
    fn save_bounds_if_dirty(&mut self) {
        if !self.bounds_dirty || self.bounds_saved.elapsed().as_secs() < 2 {
            return;
        }
        self.bounds_dirty = false;
        self.bounds_saved = std::time::Instant::now();
        self.persist_settings();
    }

    pub(crate) fn persist_settings(&self) {
        if let Err(why) = mdm_core::settings::save(&self.settings) {
            eprintln!("the settings could not be written: {why}");
        }
    }

    /// A proxy input changed: keep the setting and the file in step.
    fn set_proxy_field(&mut self, field: ProxyField, value: String, cx: &mut Context<Self>) {
        let proxy = &mut self.settings.proxy;
        match field {
            ProxyField::Url => proxy.url = value,
            ProxyField::User => proxy.user = value,
            ProxyField::Password => proxy.password = value,
            ProxyField::Script => proxy.script = value,
        }
        self.persist_settings();
        cx.notify();
    }

    pub(crate) fn tokens(&self) -> Tokens {
        theme::of(self.dark)
    }

    /// The view the content area is on, when it is the downloads list.
    fn view(&self) -> View {
        match self.route {
            Route::Downloads(view) => view,
            _ => View::All,
        }
    }

    /// Indices, into `tasks`, of the rows this view shows.
    fn visible(&self) -> Vec<usize> {
        let view = self.view();
        let query = self.query.trim().to_lowercase();
        let mut rows: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| view.matches(task))
            .filter(|(_, task)| {
                query.is_empty() || task.name.to_lowercase().contains(&query)
            })
            .map(|(ix, _)| ix)
            .collect();

        let tasks = &self.tasks;
        rows.sort_by(|a, b| {
            let (a, b) = (&tasks[*a], &tasks[*b]);
            match self.sort {
                SortKey::Added => a.added.cmp(&b.added),
                SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortKey::Size => a.size.unwrap_or(0).cmp(&b.size.unwrap_or(0)),
                SortKey::Progress => a
                    .progress()
                    .unwrap_or(0.0)
                    .partial_cmp(&b.progress().unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Status => rank(a.status).cmp(&rank(b.status)),
            }
        });
        if self.descending {
            rows.reverse();
        }
        rows
    }

    /// The row ids as the list shows them: the selection keeps its ids by these.
    fn row_ids(&self) -> Vec<u64> {
        self.visible()
            .into_iter()
            .map(|ix| self.tasks[ix].id)
            .collect()
    }

    fn select(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let rows = self.row_ids();
        self.selection.apply(pick, &rows);
        cx.notify();
    }

    /// The task the detail panel describes: the focused row when it is in the
    /// view, else the first row that is.
    fn shown(&self) -> Option<&Task> {
        let visible = self.visible();
        let focus = self.selection.focus();
        focus
            .and_then(|id| {
                visible
                    .iter()
                    .find(|ix| self.tasks[**ix].id == id)
                    .map(|ix| &self.tasks[*ix])
            })
            .or_else(|| visible.first().map(|ix| &self.tasks[*ix]))
    }

    fn total_rate(&self) -> u64 {
        self.tasks
            .iter()
            .filter(|t| t.status.is_active())
            .map(|t| t.rate)
            .sum()
    }

    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (url, error) = clipboard_link();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Paste or type a link"))
                .default_value(url.clone())
        });
        // The field's changes drive the button's state, so they come back here.
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(add) = &mut this.add
                {
                    add.url = state.read(cx).value().to_string();
                    // Whatever the clipboard did, the user has taken over.
                    add.error = None;
                    let url = add.url.clone();
                    this.lookup_video(&url);
                    cx.notify();
                }
            },
        );
        self._add_subscription = Some(subscription);

        let raw_hint = file_hint(&url);
        let filename: String = raw_hint.chars().take(SUGGESTED_STEM_MAX + 8).collect();
        let filename_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("File name"))
                .default_value(filename.clone())
        });
        let filename_subscription = cx.subscribe_in(
            &filename_input,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(add) = &mut this.add
                {
                    add.filename = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );
        self._add_filename_subscription = Some(filename_subscription);

        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.add = Some(AddSheet {
            input,
            url: url.clone(),
            filename,
            filename_input,
            dir: self.settings.save_to.clone(),
            error,
            quality_tab: QualityTab::Video,
            quality_index: None,
        });
        self.video_lookup = None;
        self.video_state.clear();
        self.lookup_video(&url);
        cx.notify();
    }

    /// Ask the video engine about a page. Only video-ish links are worth the
    /// lookup; a plain file goes straight to the normal download path.
    fn lookup_video(&mut self, url: &str) {
        let Some(hub) = &self.video else {
            return;
        };
        self.video_lookup = None;
        self.video_state.clear();
        self.video_install = false;
        if looks_like_video(url) {
            hub.lookup(url.to_string());
            self.video_state = tr("Looking up the qualities…").into();
        }
    }

    fn close_add(&mut self, cx: &mut Context<Self>) {
        self.add = None;
        cx.notify();
    }

    /// Start what the sheet holds, or keep it open when there is nothing to start.
    fn confirm_add(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.add.take() else {
            return;
        };
        if sheet.url.is_empty() {
            self.add = Some(sheet);
            return;
        }
        // A video page downloads through the video engine, with the quality
        // chosen in the picker (or the best match by default). A plain link
        // goes to the ordinary download queue.
        if let Some(lookup) = self.video_lookup.clone() {
            let ix = sheet.quality_index.unwrap_or(0).min(lookup.qualities.len() - 1);
            let quality = &lookup.qualities[ix];
            let name = if sheet.filename.trim().is_empty() {
                suggested_filename(&lookup.title, &quality.ext)
            } else {
                sheet.filename.trim().to_string()
            };
            self.start_video(
                lookup.url.clone(),
                quality.selector.clone(),
                sheet.dir.clone(),
                name,
                cx,
            );
        } else {
            let name = if sheet.filename.trim().is_empty() {
                None
            } else {
                Some(sheet.filename.trim().to_string())
            };
            self.queue_download(sheet.url, String::new(), Some(sheet.dir), name, None, None, None, false, None, None, cx);
        }
    }

    /// The list's focus handle, for the window to hand it the keys at startup.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Where the keyboard is: the focused row's index, or the top.
    fn focus_index(&self) -> usize {
        let rows = self.row_ids();
        self.selection
            .focus()
            .and_then(|id| rows.iter().position(|r| *r == id))
            .unwrap_or(0)
    }

    /// The keyboard moved `by` rows. Shift takes the range, as every list does.
    fn step(&mut self, by: isize, range: bool, cx: &mut Context<Self>) {
        let last = self.tasks.len().saturating_sub(1);
        let from = self.focus_index() as isize;
        let to = (from + by).clamp(0, last as isize) as usize;
        self.move_to(to, range, cx);
    }

    fn move_to(&mut self, to: usize, range: bool, cx: &mut Context<Self>) {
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
    fn toggle_selected(&mut self, cx: &mut Context<Self>) {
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

    /// Stops the row at `at`: a running download is cancelled (what arrived stays
    /// on disk), a waiting one simply stops waiting.
    fn stop_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(at).cloned() else {
            return;
        };
        if let Some(pos) = self.jobs.iter().position(|job| job.id() == task.id) {
            self.jobs[pos].cancel();
            self.jobs.remove(pos);
        }
        if let Some(video_id) = task.video_id {
            if let Some(hub) = &self.video {
                hub.stop(video_id);
            }
        }
        if let Some(slot) = self.tasks.get_mut(at) {
            if slot.status.is_active() || slot.status == Status::Queued {
                slot.status = Status::Paused;
            }
            slot.rate = 0;
            slot.connections = 0;
        }
        cx.notify();
    }

    /// Starts the row at `at`: continues it from its resume state when there is
    /// one, else puts it back in the queue to start from the beginning.
    fn start_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(at).cloned() else {
            return;
        };
        if self.jobs.iter().any(|job| job.id() == task.id) {
            return;
        }
        // Nothing to fetch from: the row only says why.
        if task.source.is_empty() && !mdm_jobs::can_resume(&task.path()) {
            return;
        }

        if mdm_jobs::can_resume(&task.path()) {
            match self
                .runner
                .resume(
                    task.id,
                    task.path(),
                    &self.settings.proxy,
                    &task.checksum,
                )
            {
                Ok(job) => {
                    job.set_limit(self.limit_for(&task));
                    self.jobs.push(job);
                    if let Some(slot) = self.tasks.get_mut(at) {
                        slot.status = Status::Connecting;
                    }
                }
                Err(why) => {
                    eprintln!("could not resume {}: {why}", task.path().display());
                    if let Some(slot) = self.tasks.get_mut(at) {
                        slot.status = Status::Failed;
                        slot.error = Some(why);
                    }
                }
            }
            return;
        }

        if let Some(slot) = self.tasks.get_mut(at) {
            slot.status = Status::Queued;
        }
        self.pump(cx);
    }

    /// One key on one row: the row under the keyboard.
    fn toggle_at(&mut self, at: usize, cx: &mut Context<Self>) {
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
    fn copy_link(&mut self, cx: &mut Context<Self>) {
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
    fn open_selected(&mut self, reveal: bool) {
        if let Some(task) = self.shown() {
            open_with(&task.path(), reveal);
        }
    }

    /// ⌘⌫: put the selected files in the Trash.
    fn trash_selected(&mut self, cx: &mut Context<Self>) {
        if self.settings.confirm_delete {
            let count = self.selection.ids().len();
            self.confirm_dialog = Some(ConfirmDialog {
                text: tn(
                    count as u64,
                    "Move the {n} chosen download and its file to the Trash?",
                    "Move the {n} chosen downloads and their files to the Trash?",
                ),
                action: ConfirmAction::TrashSelection,
            });
            cx.notify();
            return;
        }
        self.trash_selected_now(cx);
    }

    /// The actual deletion, after any confirmation.
    fn trash_selected_now(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.ids().to_vec();
        for id in ids {
            let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
                continue;
            };
            self.trash_row(at, cx);
        }
        cx.notify();
    }

    /// Move one row's file and state to the trash, then drop the row.
    fn trash_row(&mut self, at: usize, cx: &mut Context<Self>) {
        // `remove_at` changes indices; take the path first.
        let Some(task) = self.tasks.get(at) else { return };
        let path = task.path();
        match trash(&path) {
            Ok(()) => {
                let state = mdm_jobs::state_path(&path);
                if state.exists() {
                    let _ = trash(&state);
                }
                self.remove_at(at, cx);
            }
            Err(why) => {
                eprintln!("could not put {} in the trash: {why}", path.display());
                if let Some(slot) = self.tasks.get_mut(at) {
                    slot.error = Some(fmt(
                        tr("Could not move it to the Trash: {why}"),
                        &[("why", &data(why))],
                    ));
                }
            }
        }
    }

    /// Take the row at `at` out of the list.
    fn remove_at(&mut self, at: usize, cx: &mut Context<Self>) {
        if at >= self.tasks.len() {
            return;
        }
        let before = self.row_ids();
        let id = self.tasks[at].id;
        let video_id = self.tasks[at].video_id;
        if let Some(pos) = self.jobs.iter().position(|job| job.id() == id) {
            self.jobs[pos].cancel();
            self.jobs.remove(pos);
        }
        if let Some(video_id) = video_id {
            if let Some(hub) = &self.video {
                hub.stop(video_id);
            }
        }
        self.tasks.remove(at);
        let after = self.row_ids();
        self.selection.after_removal(&before, &after);
        if after.is_empty() {
            self.selection = Selection::default();
        }
        self.persist();
        cx.notify();
    }

    /// Delete: the selected rows leave the list (no file is touched yet — the
    /// engine owns the files, and it is not here until M2's second half).
    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let before = self.row_ids();
        self.tasks.retain(|t| !self.selection.contains(t.id));
        let after = self.row_ids();
        self.selection.after_removal(&before, &after);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let shift = event.keystroke.modifiers.shift;
        let command = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;

        if key == "escape" && self.menu.is_some() {
            self.menu = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.checksum_dialog.is_some() {
            self.checksum_dialog = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.confirm_dialog.is_some() {
            self.confirm_dialog = None;
            cx.notify();
            return;
        }

        // While the Add sheet is open it owns the keys.
        if self.add.is_some() {
            match key {
                "escape" => self.close_add(cx),
                "enter" => self.confirm_add(cx),
                _ => {}
            }
            return;
        }

        match (key, command) {
            ("a", true) => self.select(Pick::All, cx),
            ("n", true) => self.open_add(window, cx),
            ("c", true) => self.copy_link(cx),
            ("o", true) => self.open_selected(false),
            ("r", true) => self.open_selected(true),
            ("backspace", true) => self.trash_selected(cx),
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
            ("delete", _) | ("backspace", _) => self.remove_selected(cx),
            _ => {}
        }
    }

    fn count(&self, keep: impl Fn(Status) -> bool) -> String {
        self.tasks
            .iter()
            .filter(|t| keep(t.status))
            .count()
            .to_string()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens();
        let sheet = self.add.as_ref().map(|s| self.add_sheet(&t, s, cx));
        let viewport = window.bounds().size;
        let menu = self
            .menu
            .map(|menu| self.row_menu(&t, menu, viewport, cx));
        let checksum_dialog = self
            .checksum_dialog
            .as_ref()
            .map(|dialog| self.checksum_dialog_view(&t, dialog, cx));
        let confirm_dialog = self
            .confirm_dialog
            .as_ref()
            .map(|dialog| self.confirm_dialog_view(&t, dialog, cx));
        v_flex()
            .relative()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text_primary)
            .text_size(px(13.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let with_cmd =
                    event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if key == "k" && with_cmd {
                    this.command_open = true;
                    let palette = this.command.clone();
                    palette.update(cx, |state, cx| state.focus(window, cx));
                    cx.notify();
                } else if key == "f" && with_cmd && matches!(this.route, Route::Settings(_)) {
                    let focus = this.section_search.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }))
            .child(self.title_bar(&t, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.sidebar(&t, cx))
                    .child(self.content(&t, window, cx)),
            )
            .when_some(menu, |this, menu| this.child(menu))
            .when_some(checksum_dialog, |this, dialog| this.child(dialog))
            .when_some(confirm_dialog, |this, dialog| this.child(dialog))
            .when_some(sheet, |this, sheet| this.child(sheet))
            .when(self.command_open, |this| this.child(self.command_palette(&t, cx)))
    }
}

/// Where the window starts. The screenshot harness (PLAN.md §7) and quick
/// hands-on checks pick a route with `MDM_START_ROUTE=settings:appearance`
/// and a mode with `MDM_DARK=1`; a normal launch starts on the downloads.
fn start_route() -> Route {
    let Ok(value) = std::env::var("MDM_START_ROUTE") else {
        let settings = mdm_core::settings::load().unwrap_or_default();
        return match settings.startup_view {
            StartupView::All => Route::Downloads(View::All),
            StartupView::Unfinished => Route::Downloads(View::Unfinished),
            StartupView::Queues => Route::Queues,
        };
    };
    match value.as_str() {
        "scheduler" => return Route::Scheduler,
        "queues" => return Route::Queues,
        _ => {}
    }
    let Some((page, name)) = value.split_once(':') else {
        return Route::Downloads(View::All);
    };
    if page != "settings" {
        return Route::Downloads(View::All);
    }
    Section::ALL
        .into_iter()
        .find(|s| format!("{s:?}").eq_ignore_ascii_case(name))
        .map(Route::Settings)
        .unwrap_or(Route::Downloads(View::All))
}

/// The system's own completion chime, played without waiting for it.
fn play_done_sound() {
    let _ = std::process::Command::new("afplay")
        .arg("/System/Library/Sounds/Glass.aiff")
        .spawn();
}

/// An error message cut to what a row can show.
fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// Where a status sits in a list sorted by status: what needs attention first.
fn rank(status: Status) -> u8 {
    match status {
        Status::Running | Status::Connecting => 0,
        Status::Queued => 1,
        Status::Paused => 2,
        Status::Failed => 3,
        Status::Done => 4,
    }
}

/// The user's home folder, for the save-to shortcuts.
pub(crate) fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

/// What a row menu can do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    Open,
    Reveal,
    CopyLink,
    Redownload,
    VerifyChecksum,
    Trash,
    Remove,
}

/// Hands a file to the system: opened, or shown in its folder.
/// Serialize a browser answer to the one JSON line its helper expects.
fn json_line<T: serde::Serialize>(answer: &T) -> String {
    serde_json::to_string(answer).unwrap_or_else(|_| "{}".into())
}

fn open_with(path: &std::path::Path, reveal: bool) {
    let mut command = std::process::Command::new("open");
    if reveal {
        command.arg("-R");
    }
    if let Err(why) = command.arg(path).spawn() {
        eprintln!("could not open {}: {why}", path.display());
    }
}

/// Puts a file in the Trash. Moving it there ourselves rather than asking the
/// Finder: the Finder route needs Automation permission, and when it is refused
/// it fails without saying so.
fn trash(path: &std::path::Path) -> std::io::Result<()> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| std::io::Error::other("no home folder"))?;
    let trash_dir = home.join(".Trash");
    std::fs::create_dir_all(&trash_dir)?;

    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    let mut target = trash_dir.join(&name);
    // The Trash may already hold something of that name: number past it, as
    // the Finder would.
    let mut spare = 1;
    while target.exists() {
        let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, ""));
        let numbered = if extension.is_empty() {
            format!("{stem} ({spare})")
        } else {
            format!("{stem} ({spare}).{extension}")
        };
        target = trash_dir.join(numbered);
        spare += 1;
    }

    match std::fs::rename(path, &target) {
        Ok(()) => Ok(()),
        // Another volume: copy across, then remove the original.
        Err(_) => {
            std::fs::copy(path, &target)?;
            std::fs::remove_file(path)
        }
    }
}

/// One line of the queue page: where it is in line, and what it is.
fn queue_row(t: &Tokens, task: &Task, position: Option<usize>) -> AnyElement {
    h_flex()
        .h(px(30.))
        .px_2()
        .gap_3()
        .items_center()
        .rounded(layout::RADIUS_MD)
        .border_1()
        .border_color(t.border)
        .child(
            div()
                .w(px(20.))
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(match position {
                    Some(at) => at.to_string(),
                    None => "▶".to_string(),
                }),
        )
        .child(
            div()
                .w(px(22.))
                .flex_shrink_0()
                .text_xs()
                .text_color(if task.priority > 0 { t.accent } else { t.text_tertiary })
                .child(if task.priority > 0 { "↑" } else { "·" }),
        )
        .child(div().flex_1().min_w_0().truncate().child(task.name.clone()))
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(task.size.map(bytes).unwrap_or_else(|| tr("size unknown").into())),
        )
        .into_any_element()
}

impl Shell {
    /// A waiting row with a button to raise or lower its priority.
    fn waiting_row(
        &self,
        t: &Tokens,
        task: &Task,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.id;
        h_flex()
            .gap_1()
            .items_center()
            .child(queue_row(t, task, Some(position)))
            .child(
                div()
                    .w(px(24.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(layout::RADIUS_SM)
                    .text_xs()
                    .text_color(t.text_secondary)
                    .hover(|s| s.bg(t.surface_sunken).text_color(t.accent))
                    .id(ElementId::Name(format!("priority-{id}").into()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if let Some(at) = this.tasks.iter().position(|task| task.id == id) {
                            let task = &mut this.tasks[at];
                            // Two levels: normal and high. Within a level the
                            // queue stays FIFO, so only the flag changes.
                            task.priority = if task.priority == 0 { 1 } else { 0 };
                            this.persist();
                            cx.notify();
                        }
                    }))
                    .child(if task.priority > 0 { "↓" } else { "↑" }),
            )
            .into_any_element()
    }
}

fn menu_divider(_t: &Tokens) -> impl IntoElement {
    gpui_kit::component::separator::Separator::horizontal()
}

/// The text on the clipboard, if it can be read.
fn read_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// Does this look like something the engine can fetch?
fn looks_like_link(text: &str) -> bool {
    let text = text.trim();
    ["http://", "https://", "ftp://", "ftps://", "magnet:"]
        .iter()
        .any(|scheme| text.starts_with(scheme))
}

/// Whether a link is worth asking the video engine about. A page URL (a
/// video site) has no file extension, while a direct file is better handled
/// by the normal download path.
fn looks_like_video(url: &str) -> bool {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return false;
    }
    let last = url.rsplit('/').next().unwrap_or("").split(['?', '#']).next().unwrap_or("");
    !last.contains('.')
}

/// A file stem safe to use as a name on disk.
fn safe_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        "video".into()
    } else {
        cleaned
    }
}

/// Longest title we put in an automatically suggested file name. The person
/// can always type a longer name themselves.
pub(crate) const SUGGESTED_STEM_MAX: usize = 20;

/// A file name suggested from a page title: sanitized, capped in length, with
/// the quality's extension on the end.
pub(crate) fn suggested_filename(title: &str, ext: &str) -> String {
    let safe = safe_stem(title);
    let stem: String = safe.chars().take(SUGGESTED_STEM_MAX).collect();
    let stem = stem.trim_end_matches(|c: char| c == '.' || c == ' ');
    if stem.is_empty() {
        format!("video.{ext}")
    } else {
        format!("{stem}.{ext}")
    }
}

/// The usable stem of a file name: sanitize, then strip any trailing media
/// extension. Older versions stacked `.mp4.mp4.mp3` on every switch, so strip
/// repeatedly until no known extension is left.
pub(crate) fn file_stem(name: &str) -> String {
    const KNOWN: [&str; 12] = [
        "mp4", "mkv", "webm", "mov", "avi", "flv", "m4a", "mp3", "flac", "aac", "opus", "wav",
    ];
    let mut stem = safe_stem(name);
    loop {
        let Some((head, ext)) = stem.rsplit_once('.') else { break };
        if head.is_empty() || !KNOWN.contains(&ext.to_ascii_lowercase().as_str()) {
            break;
        }
        stem = head.to_string();
    }
    stem
}

/// A short size label for one quality line.
fn quality_size(size: Option<u64>, approx: bool) -> String {
    match size {
        Some(bytes) => {
            let prefix = if approx { "~" } else { "" };
            format!("{}{}", prefix, mdm_core::bytes(bytes))
        }
        None => String::new(),
    }
}

/// The name a URL suggests, before the engine settles the real one.
fn file_hint(url: &str) -> String {
    url.rsplit('/')
        .next()
        .filter(|last| !last.is_empty())
        .map(|last| last.split(['?', '#']).next().unwrap_or(last).to_string())
        .unwrap_or_else(|| "download".to_string())
}

/// The host of a URL, for the detail panel's server line.
fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_string()
}

// ---- title bar -------------------------------------------------------------------------

impl Shell {
    fn title_bar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new()
            .h(layout::TITLE_H)
            .bg(t.canvas)
            .text_color(t.text_primary)
            .border_color(t.border)
            .child(
                h_flex()
                    .flex_1()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_semibold()
                            .child("Mister Download Manager"),
                    )
                    .child(
                        div()
                            .w(px(280.))
                            .flex_shrink_0()
                            .child(Input::new(&self.search).w_full().small()),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(t.accent)
                            .child(format!("↓ {}", rate(self.total_rate()))),
                    )
                    .child(
                        Button::new("new-download")
                            .label(format!("＋ {}", tr("New")))
                            .primary()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_add(window, cx);
                            })),
                    )
                    .child(
                        Button::new("theme-toggle")
                            .label(if self.dark { "☀" } else { "☾" })
                            .ghost()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.dark = !this.dark;
                                cx.notify();
                            })),
                    ),
            )
    }
}

// ---- sidebar ---------------------------------------------------------------------------

impl Shell {
    /// The navigation column. Its foot holds Settings, which swaps the content
    /// area for the settings rather than the sidebar itself.
    fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(layout::SIDEBAR_W)
            .h_full()
            .flex_shrink_0()
            .bg(t.surface_sunken)
            .border_r_1()
            .border_color(t.border)
            .p_2()
            .gap_0p5()
            .child(self.nav_filter(t, View::All, self.count(|_| true), cx))
            .child(self.nav_filter(t, View::Unfinished, self.count(|s| s != Status::Done), cx))
            .child(self.nav_filter(t, View::Done, self.count(|s| s == Status::Done), cx))
            .child(self.nav_filter(t, View::Failed, self.count(|s| s == Status::Failed), cx))
            .child(divider(t))
            .child(nav_group(t, tr("Category")))
            .children(
                Category::ALL
                    .into_iter()
                    .map(|category| {
                        let n = self
                            .tasks
                            .iter()
                            .filter(|task| task.category == category)
                            .count();
                        self.nav_filter(t, View::Category(category), n.to_string(), cx)
                    })
                    .collect::<Vec<_>>(),
            )
            .child(nav_group(t, tc("column", "Queue")))
            .child(self.nav_row(
                t,
                tr("Queues"),
                self.tasks
                    .iter()
                    .filter(|task| task.status == Status::Queued)
                    .count()
                    .to_string(),
                matches!(self.route, Route::Queues),
                cx,
                Route::Queues,
            ))
            .child(self.nav_row(
                t,
                tr("Scheduler"),
                match self.settings.schedule.start_at {
                    Some((h, m, _)) => format!("{h:02}:{m:02}"),
                    None => tr("Off").to_string(),
                },
                matches!(self.route, Route::Scheduler),
                cx,
                Route::Scheduler,
            ))
            .child(divider(t))
            .child(self.nav_row(
                t,
                tc("extension", "Settings"),
                "⌘,".into(),
                matches!(self.route, Route::Settings(_)),
                cx,
                Route::Settings(Section::General),
            ))
    }

    /// A sidebar row that chooses which downloads the list shows.
    fn nav_filter(&self, t: &Tokens, view: View, trailing: String, cx: &mut Context<Self>) -> AnyElement {
        let active = self.view() == view && matches!(self.route, Route::Downloads(_));
        let indented = matches!(view, View::Category(_));
        h_flex()
            .h(px(if indented { 28. } else { 30. }))
            .when(indented, |this| this.pl(px(20.)))
            .when(!indented, |this| this.px_2())
            .when(indented, |this| this.pr_2())
            .rounded(layout::RADIUS_MD)
            .justify_between()
            .items_center()
            .when(active, |this| this.bg(t.accent_soft).text_color(t.accent))
            .when(!active, |this| this.text_color(t.text_secondary))
            .hover(|s| s.bg(t.accent_soft))
            .id(view.label())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(Route::Downloads(view), cx);
            }))
            .child(div().child(view.label()))
            .child(div().text_xs().text_color(t.text_tertiary).child(trailing))
            .into_any_element()
    }

    fn nav_row(
        &self,
        t: &Tokens,
        label: &'static str,
        trailing: String,
        active: bool,
        cx: &mut Context<Self>,
        route: Route,
    ) -> impl IntoElement {
        h_flex()
            .h(px(30.))
            .px_2()
            .rounded(layout::RADIUS_MD)
            .justify_between()
            .items_center()
            .when(active, |this| this.bg(t.accent_soft).text_color(t.accent))
            .when(!active, |this| this.text_color(t.text_secondary))
            .hover(|s| s.bg(t.accent_soft))
            .id(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(route, cx);
            }))
            .child(div().child(label))
            .child(div().text_xs().text_color(t.text_tertiary).child(trailing))
    }

    fn content(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.route {
            Route::Settings(section) => self.settings(section, window, cx).into_any_element(),
            Route::Downloads(view) => self.downloads(t, view, cx).into_any_element(),
            Route::Queues => self.queue_page(t, cx).into_any_element(),
            Route::Scheduler => self.schedule_page(t, cx).into_any_element(),
        }
    }
}

// ---- downloads -------------------------------------------------------------------------

impl Shell {
    /// Adds a download to the list. It runs when a slot is free: the list may
    /// hold more downloads than the settings let run at once.
    fn start_download(&mut self, url: String, checksum: String, cx: &mut Context<Self>) {
        self.queue_download(url, checksum, None, None, None, None, None, false, None, None, cx);
    }

    /// Queue a link, with an optional folder and name from the browser.
    fn queue_download(
        &mut self,
        url: String,
        checksum: String,
        dir: Option<std::path::PathBuf>,
        name: Option<String>,
        cookies: Option<String>,
        final_url: Option<String>,
        post: Option<String>,
        private: bool,
        proxy: Option<String>,
        proxy_pac: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.next_id += 1;
        let id = self.next_id;
        let hint = name.unwrap_or_else(|| file_hint(&url));
        // The browser's folder wins; otherwise the category rules decide.
        let dir = dir.unwrap_or_else(|| self.settings.destination_for(&hint));

        // The row exists before anything is fetched, so the list shows it at once.
        let mut row = Task::new(id, hint, dir);
        row.checksum = checksum;
        row.cookies = cookies;
        row.final_url = final_url;
        row.post = post;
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

    /// Own our extension's endpoint only while the host is registered.
    /// Dropping the listener removes our `browser-port.json` too.
    fn sync_browser_ipc(&mut self) {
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

    /// Start a video download from the quality the user picked. The row goes
    /// into the same list as ordinary downloads; only its engine differs.
    fn start_video(
        &mut self,
        url: String,
        selector: String,
        dir: std::path::PathBuf,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let started = self
            .video
            .as_ref()
            .and_then(|hub| hub.start(url.clone(), selector, dir.clone(), name.clone()));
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
        self.add = None;
        cx.notify();
    }

    /// Receive the video engine's answers on the UI thread.
    fn take_video_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = &self.video else {
            return;
        };
        let events = hub.take_events();
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                mdm_core::video::Event::LookupTagged { token, result } => {
                    let Some(slot) = self.browser_lookup.as_mut() else { continue };
                    if slot.token != token {
                        continue;
                    }
                    use mdm_core::browser_reply::lookup::{ERROR, FAILED, NO_CHOICES, READY};
                    match result {
                        Ok(lookup) if lookup.qualities.is_empty() => {
                            slot.state = FAILED.into();
                            slot.reason = Some(NO_CHOICES.into());
                            slot.lookup = Some(lookup);
                        }
                        Ok(lookup) => {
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
                    if lookup.qualities.is_empty() {
                        self.video_state = tr("This page has no downloadable quality").into();
                    } else {
                        // The best match comes first. Name the file after the
                        // page title with that format's extension, and select
                        // it so the single Download button knows what to get.
                        let best = lookup.qualities.first();
                        let suggested = best
                            .map(|q| suggested_filename(&lookup.title, &q.ext))
                            .unwrap_or_else(|| suggested_filename(&lookup.title, "mp4"));
                        if let Some(sheet) = &mut self.add {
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
                    self.video_state = tr("Downloading videos needs yt-dlp").into();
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
                            self.helper_status = fmt(
                                tr("{name} {version} is installed"),
                                &[("name", tr(name)), ("version", &data(&version))],
                            );
                            self.video_state = fmt(
                                tr("{name} {version} is installed: choose the quality again"),
                                &[("name", tr(name)), ("version", &data(&version))],
                            );
                            self.video_install = false;
                        }
                        Err(why) => {
                            self.helper_status = fmt(
                                tr("{what} could not be installed: {error}"),
                                &[("what", tr(name)), ("error", &data(why))],
                            );
                            self.video_state = self.helper_status.clone();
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
        cx.notify();
    }

    /// Requests handed over by the browser extension: plain downloads, the
    /// popup's list and its buttons, and the quality menu's questions.
    fn take_requests(&mut self, cx: &mut Context<Self>) {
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
                        &self.tasks, &ask.filter, &ask.search, ask.limit, speed,
                    );
                    let _ = reply.send(json_line(&RecentReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::RecentAct { act, reply } => {
                    use mdm_core::browser_reply::RecentActReply;
                    let answer = self.recent_act(&act, cx);
                    let _ = reply.send(json_line(&RecentActReply::from(answer)));
                }
                mdm_core::browser_ipc::Request::VideoLookup { lookup, reply } => {
                    use mdm_core::browser_reply::VideoReply;
                    let answer = self.browser_lookup(&lookup);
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
                mdm_core::browser_ipc::Request::Links { urls, part, reply, .. } => {
                    let answer = self.take_link_batch(urls, part, cx);
                    let _ = reply.send(json_line(&answer));
                }
            }
        }
    }

    /// Start a quality-menu look-up for the browser, or report the one in
    /// flight. A new request replaces an expired one; a fresh one is `busy`.
    fn browser_lookup(
        &mut self,
        req: &mdm_core::browser_ipc::VideoLookup,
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
        let mut slot = BrowserLookup::new(token.clone());
        slot.title = req.title.clone();
        let answer = slot.answer();
        self.browser_lookup = Some(slot);
        if let Some(hub) = &self.video {
            hub.lookup_for_browser(
                req.target().to_owned(),
                token,
                req.cookies.clone(),
                req.cookie_jar.clone(),
            );
        }
        answer
    }

    /// Where a quality-menu look-up has got to.
    fn browser_poll(&mut self, token: &str) -> mdm_core::browser_reply::VideoLookupAnswer {
        use mdm_core::browser_reply::lookup::GONE;
        let expired = self.browser_lookup.as_ref().is_some_and(BrowserLookup::expired);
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
    fn browser_pick(
        &mut self,
        pick: &mdm_core::browser_ipc::VideoPick,
        cx: &mut Context<Self>,
    ) -> mdm_core::browser_reply::VideoLookupAnswer {
        use mdm_core::browser_reply::lookup::{GONE, STARTED};
        let ready = self.browser_lookup.as_ref().is_some_and(|l| {
            !l.expired() && l.token == pick.token && l.state == mdm_core::browser_reply::lookup::READY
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
        self.start_video(lookup.url.clone(), quality.selector.clone(), dir, name, cx);
        mdm_core::browser_reply::VideoLookupAnswer {
            state: STARTED.into(),
            ..Default::default()
        }
    }

    /// Collect the parts of links the extension sent and queue them once the
    /// whole list is in. A single message has no part and goes straight in.
    fn take_link_batch(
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
                let entry = self
                    .link_batches
                    .entry(part.batch.clone())
                    .or_insert((part.count, 0, Vec::new()));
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
                self.queue_download(url, String::new(), None, None, None, None, None, false, None, None, cx);
                sent += 1;
            }
        }
        serde_json::json!({ "ok": true, "sent": sent })
    }

    /// Buttons in the extension that ask the app to show itself or a row.
    /// The ones about the video button's panel have no setting of ours yet;
    /// answering `ok` lets the extension use its own defaults.
    /// Returns whether the button should be hidden for this site.
    fn ui_control(&mut self, kind: &str, value: Option<&str>, cx: &mut Context<Self>) -> bool {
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
    fn recent_act(
        &mut self,
        act: &mdm_core::browser_ipc::RecentAct,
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
                let Some(at) = at else { return Answer::not(recent_why::GONE) };
                let path = self.tasks[at].path();
                if !path.exists() {
                    return Answer::not(recent_why::MISSING);
                }
                match act.act.as_str() {
                    "open" => open_with(&path, false),
                    "folder" | "share" => open_with(&path, true),
                    "copy-file" => {
                        if let Ok(mut clipboard) = arboard::Clipboard::new()
                            && clipboard.set_text(path.to_string_lossy().into_owned()).is_ok()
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
                let Some(at) = at else { return Answer::not(recent_why::GONE) };
                if !self.tasks[at].status.is_active() {
                    return Answer::not(recent_why::CANT);
                }
                self.stop_at(at, cx);
                return Answer::done();
            }
            "remove" => {
                let Some(at) = at else { return Answer::not(recent_why::GONE) };
                self.remove_at(at, cx);
                return Answer::done();
            }
            "delete" => {
                let Some(at) = at else { return Answer::not(recent_why::GONE) };
                let path = self.tasks[at].path();
                if path.exists() && trash(&path).is_err() {
                    return Answer::not(recent_why::FAILED);
                }
                self.remove_at(at, cx);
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
            .filter(|(_, task)| !self.jobs.iter().any(|job| job.id() == task.id))
            .map(|(ix, _)| ix)
            .collect();
        waiting.sort_by_key(|ix| {
            let task = &self.tasks[*ix];
            (std::cmp::Reverse(task.priority), task.added, task.id)
        });

        let connections = self.settings.connections();
        let mut started = false;
        for ix in waiting {
            if active >= limit {
                break;
            }
            let (id, url, dir, limit, checksum, applied, cookies, post, browser_proxy) = {
                let task = &self.tasks[ix];
                (
                    task.id,
                    task.final_url.clone().unwrap_or_else(|| task.source.clone()),
                    task.dir.clone(),
                    self.limit_for(task),
                    task.checksum.clone(),
                    mdm_core::siterules::for_url(
                        &self.settings.site_rules,
                        &task.source,
                    ),
                    task.cookies.clone(),
                    task.post.clone(),
                    match (&task.proxy, &task.proxy_pac) {
                        (Some(url), _) if !url.is_empty() => Some(mdm_core::settings::ProxySettings {
                            mode: ProxyMode::Manual,
                            url: url.clone(),
                            http: true,
                            https: true,
                            ..Default::default()
                        }),
                        (_, Some(pac)) if !pac.is_empty() => Some(mdm_core::settings::ProxySettings {
                            mode: ProxyMode::Pac,
                            script: pac.clone(),
                            ..Default::default()
                        }),
                        _ => None,
                    },
                )
            };
            match self.runner.start(
                id,
                &url,
                dir,
                connections,
                browser_proxy.as_ref().unwrap_or(&self.settings.proxy),
                &checksum,
                &applied,
                cookies.as_deref(),
                post.as_deref(),
            ) {
                Ok(job) => {
                    job.set_limit(limit);
                    self.jobs.push(job);
                    self.tasks[ix].status = Status::Connecting;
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

    /// Copy the video engine's progress into the matching rows.
    fn poll_videos(&mut self, cx: &mut Context<Self>) {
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
        let mut completed: Vec<(u64, String)> = Vec::new();
        for (task_id, progress) in updates {
            let Some(slot) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
                continue;
            };
            let status = match progress.state {
                mdm_core::video::State::Running => Status::Running,
                mdm_core::video::State::Done(path) => {
                    completed.push((task_id, path.to_string_lossy().into_owned()));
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
        for (id, path) in completed {
            let slot = self.tasks.iter_mut().find(|t| t.id == id);
            if let Some(slot) = slot {
                // The engine reports the saved file; keep the row's name honest.
                if let Some(name) = std::path::Path::new(&path).file_name() {
                    slot.name = name.to_string_lossy().into_owned();
                }
            }
            if self.settings.sound_on_done {
                play_done_sound();
            }
        }
        if settled {
            self.persist();
        }
        if changed {
            cx.notify();
        }
    }

    /// Takes each running download's state and puts it in its row.
    fn poll_jobs(&mut self, cx: &mut Context<Self>) {
        if self.jobs.is_empty() {
            return;
        }
        let updates: Vec<Task> = self.jobs.iter_mut().map(|job| job.poll()).collect();
        let mut changed = false;
        // A status is worth a write to disk; a byte count is not — that is 8
        // times a second while a download runs.
        let mut settled = false;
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
                    if slot.status != update.status {
                        settled = true;
                        if update.status == Status::Done {
                            if self.settings.sound_on_done {
                                play_done_sound();
                            }
                            if self.settings.auto_extract
                                && mdm_core::extract::kind(&update.path()).is_some()
                            {
                                to_extract.push((update.id, update.path()));
                            }
                        }
                    }
                    // A fresh snapshot replaces the row, but the cap the user
                    // set on this one belongs to the row, not to the engine.
                    let own_limit = slot.speed_limit;
                    let own_checksum = slot.checksum.clone();
                    let own_extract = slot.extract.clone();
                    let own_priority = slot.priority;
                    *slot = update;
                    slot.speed_limit = own_limit;
                    slot.checksum = own_checksum;
                    slot.extract = own_extract;
                    slot.priority = own_priority;
                }
                None => {
                    self.tasks.insert(0, update);
                    changed = true;
                }
            }
        }
        // A job that is over gives its slot to whatever waits behind it.
        let finished = self.jobs.iter().any(|job| job.is_over());
        if finished {
            self.jobs.retain(|job| !job.is_over());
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
            let keep = self.settings.keep_archive;
            cx.spawn(async move |this, cx| {
                for (id, path) in to_extract {
                    let to_unpack = path.clone();
                    let outcome = cx
                        .background_executor()
                        .spawn(async move { mdm_core::extract::unpack(&to_unpack) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        if let Some(task) = shell.tasks.iter_mut().find(|task| task.id == id) {
                            match outcome {
                                Ok(dir) => {
                                    task.extract = Some(fmt(
                                        tr("Extracted to {folder}"),
                                        &[("folder", &data(dir.display()))],
                                    ));
                                    if !keep {
                                        let _ = std::fs::remove_file(&path);
                                    }
                                }
                                Err(why) => {
                                    task.extract = Some(fmt(
                                        tr("Couldn't extract it: {why}"),
                                        &[("why", &data(why))],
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

    fn downloads(&self, t: &Tokens, view: View, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.visible();
        let rows: Vec<_> = visible
            .iter()
            .enumerate()
            .map(|(pos, &ix)| self.task_row(t, ix, pos, cx))
            .collect();
        h_flex()
            .flex_1()
            .min_w_0()
            .items_stretch()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key))
                    .child(
                        h_flex()
                            .h(px(44.))
                            .px_4()
                            .items_center()
                            .justify_between()
                            .border_b_1()
                            .border_color(t.border)
                            .child(div().font_semibold().child(view.label()))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        div().text_xs().text_color(t.text_tertiary).child(fmt(
                                            tr("{shown} shown · {selected} selected"),
                                            &[
                                                ("shown", &data(visible.len())),
                                                ("selected", &data(self.selection.ids().len())),
                                            ],
                                        )),
                                    )
                                    .child(
                                        Button::new("sort")
                                            .label(format!(
                                                "{} {}",
                                                self.sort.label(),
                                                if self.descending { "↓" } else { "↑" }
                                            ))
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(
                                                |this, event: &ClickEvent, _window, cx| {
                                                    if event.modifiers().shift {
                                                        this.descending = !this.descending;
                                                    } else {
                                                        let at = SortKey::ALL
                                                            .iter()
                                                            .position(|k| *k == this.sort)
                                                            .unwrap_or(0);
                                                        this.sort =
                                                            SortKey::ALL[(at + 1) % SortKey::ALL.len()];
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .child(if visible.is_empty() {
                        let searching = !self.query.trim().is_empty();
                        let title = if searching { tr("No matching downloads") } else { tr("No downloads yet") };
                        let hint = if searching {
                            tr("Try another word, or press Esc to clear the search")
                        } else {
                            view.empty_hint()
                        };
                        v_flex()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .child(div().text_color(t.text_secondary).child(title))
                            .child(div().text_xs().text_color(t.text_tertiary).child(hint))
                            .when(!searching, |this| {
                                this.child(
                                    Button::new("empty-new")
                                        .label(tr("Add new download"))
                                        .primary()
                                        .mt_2()
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.open_add(window, cx);
                                            },
                                        )),
                                )
                            })
                            .into_any_element()
                    } else {
                        v_flex().flex_1().p_3().gap_1().children(rows).into_any_element()
                    })
                    .child(
                        h_flex()
                            .h(px(28.))
                            .flex_shrink_0()
                            .px_4()
                            .items_center()
                            .justify_between()
                            .border_t_1()
                            .border_color(t.border)
                            .bg(t.surface_sunken)
                            .child(
                                div().text_xs().text_color(t.text_tertiary).child(fmt(
                                    tr("{active} downloading · {queued} queued"),
                                    &[
                                        (
                                            "active",
                                            &data(
                                                self.tasks
                                                    .iter()
                                                    .filter(|t| t.status.is_active())
                                                    .count(),
                                            ),
                                        ),
                                        (
                                            "queued",
                                            &data(
                                                self.tasks
                                                    .iter()
                                                    .filter(|t| t.status == Status::Queued)
                                                    .count(),
                                            ),
                                        ),
                                    ],
                                )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_tertiary)
                                    .child(fmt(
                                        tr("Total speed ↓ {rate}"),
                                        &[("rate", &data(rate(self.total_rate())))],
                                    )),
                            ),
                    ),
            )
            .when(self.shown().is_some(), |this| this.child(self.detail(t, cx)))
    }

    /// One row: `ix` indexes `tasks`, `pos` is where it shows in the list (the
    /// selection works by position, the actions by task).
    fn task_row(&self, t: &Tokens, ix: usize, pos: usize, cx: &mut Context<Self>) -> AnyElement {
        let task = &self.tasks[ix];
        let selected = self.selection.contains(task.id);
        let (label, chip_bg, chip_fg) = status_look(t, task.status);
        let progress = task.progress().unwrap_or(0.0);
        let bar = if task.status == Status::Done {
            t.success
        } else if task.status == Status::Failed {
            t.text_tertiary
        } else {
            t.accent
        };

        let (pad, gap) = self.density.padding();
        v_flex()
            .p(px(pad))
            .gap(px(gap))
            .rounded(layout::RADIUS_LG)
            .border_1()
            .border_color(if selected { t.accent } else { t.border })
            .bg(if selected { t.accent_soft } else { t.surface })
            .hover(|s| s.border_color(t.border_strong))
            .group("row")
            .id(ElementId::Name(format!("row-{ix}").into()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let focus = this.focus.clone();
                window.focus(&focus, cx);
                // A double click opens what it is on, as a file manager does.
                if event.click_count() == 2 {
                    if let Some(task) = this.tasks.get(ix)
                        && task.status == Status::Done
                    {
                        open_with(&task.path(), false);
                    }
                    return;
                }
                let modifiers = event.modifiers();
                let pick = if modifiers.shift {
                    Pick::Range {
                        to: pos,
                        add: modifiers.platform || modifiers.control,
                    }
                } else if modifiers.platform || modifiers.control {
                    Pick::Toggle(pos)
                } else {
                    Pick::Only(pos)
                };
                this.select(pick, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    this.selection.set(this.tasks[ix].id);
                    this.menu = Some(RowMenu {
                        at: event.position,
                        row: ix,
                    });
                    cx.notify();
                }),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(24.))
                            .h(px(24.))
                            .flex_shrink_0()
                            .rounded(layout::RADIUS_MD)
                            .bg(t.surface_sunken)
                            .border_1()
                            .border_color(t.border),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(task.name.clone()))
                    .child(self.row_actions(t, ix, task.status, cx))
                    .child(
                        div()
                            .px_2()
                            .flex_shrink_0()
                            .rounded(layout::RADIUS_SM)
                            .bg(chip_bg)
                            .text_color(chip_fg)
                            .text_xs()
                            .child(label),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .h(px(4.))
                            .rounded_full()
                            .bg(t.track)
                            .child(div().h_full().w(relative(progress)).rounded_full().bg(bar)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(row_meta(task)),
                    ),
            )
            .into_any_element()
    }

    /// The row's hover actions: stop or start it, take it out of the list.
    fn row_actions(
        &self,
        t: &Tokens,
        ix: usize,
        status: Status,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let glyph = if status.is_active() { "⏸" } else { "▶" };
        h_flex()
            .gap_1()
            .flex_shrink_0()
            .opacity(0.)
            .group_hover("row", |s| s.opacity(1.))
            .child(icon_button(
                t,
                format!("pause-{ix}"),
                glyph,
                move |this, cx| this.toggle_at(ix, cx),
                cx,
            ))
            .child(icon_button(
                t,
                format!("remove-{ix}"),
                "✕",
                move |this, cx| this.remove_at(ix, cx),
                cx,
            ))
            .into_any_element()
    }

    /// Runs a row menu's action on `row`.
    fn menu_do(&mut self, action: MenuAction, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(task) = self.tasks.get(row).cloned() else {
            cx.notify();
            return;
        };
        match action {
            MenuAction::Open => open_with(&task.path(), false),
            MenuAction::Reveal => open_with(&task.path(), true),
            MenuAction::CopyLink => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(task.source.clone());
                }
            }
            MenuAction::Redownload => {
                self.start_download(task.source.clone(), task.checksum.clone(), cx)
            }
            MenuAction::VerifyChecksum => {
                let input = cx.new(|cx| {
                    InputState::new(window, cx).placeholder(tr("sha256:… or paste the hex digest"))
                });
                if !task.checksum.is_empty() {
                    let known = task.checksum.clone();
                    input.update(cx, |state, cx| state.set_value(known, window, cx));
                }
                self.checksum_dialog = Some(ChecksumDialog {
                    row,
                    input,
                    result: String::new(),
                });
            }
            MenuAction::Trash => {
                if self.settings.confirm_delete {
                    self.confirm_dialog = Some(ConfirmDialog {
                        text: fmt(
                            tr("Move “{name}” and its file to the Trash?"),
                            &[("name", &i18n::isolate(&task.name))],
                        ),
                        action: ConfirmAction::TrashRow(row),
                    });
                } else {
                    self.trash_row(row, cx);
                }
            }
            MenuAction::Remove => self.remove_at(row, cx),
        }
        cx.notify();
    }

    /// The scheduler's page: the times the queue runs by itself.
    fn schedule_page(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let days = self.settings.schedule.days;
        let start = self.settings.schedule.start_at;
        let stop = self.settings.schedule.stop_at;

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .h(px(44.))
                    .px_4()
                    .items_center()
                    .border_b_1()
                    .border_color(t.border)
                    .child(div().font_semibold().child(tr("Scheduler"))),
            )
            .child(
                v_flex()
                    .p_6()
                    .gap_4()
                    .child(setting_group(
                        t,
                        tr("Run a queue on a schedule"),
                        tr("At that time the queue's downloads start, and they all stop again at the stop time."),
                        h_flex()
                            .gap_1()
                            .child(self.schedule_toggle(t, true, cx))
                            .child(self.schedule_toggle(t, false, cx)),
                    ))
                    .child(setting_group(
                        t,
                        tr("Start"),
                        tr("The queue starts at this time every day."),
                        self.time_row(t, Which::Start, start, cx),
                    ))
                    .child(setting_group(
                        t,
                        tr("Stop"),
                        tr("Stop the downloads at that time; empty runs on."),
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(self.time_row(t, Which::Stop, stop, cx))
                            .when(stop.is_some(), |this| {
                                this.child(
                                    Button::new("stop-clear")
                                        .label(tr("Not set"))
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, _window, cx| {
                                                this.settings.schedule.stop_at = None;
                                                this.persist_settings();
                                                cx.notify();
                                            },
                                        )),
                                )
                            }),
                    ))
                    .child(setting_group(
                        t,
                        tr("Days"),
                        tr("Only on these days."),
                        h_flex().gap_1().children(
                            (0..7)
                                .map(|day| self.weekday_chip(t, day, days[day], cx))
                                .collect::<Vec<_>>(),
                        ),
                    )),
            )
    }

    fn schedule_toggle(&self, _t: &Tokens, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let active = self.settings.schedule.start_at.is_some() == on;
        Button::new(ElementId::Name(format!("schedule-{on}").into()))
            .label(if on { tr("On") } else { tr("Off") })
            .when(active, |b| b.primary())
            .when(!active, |b| b.ghost())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.schedule.start_at = if on { Some((23, 0, 0)) } else { None };
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

    fn time_row(
        &self,
        t: &Tokens,
        which: Which,
        value: Option<(u8, u8, u8)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((hour, minute, _)) = value else {
            return div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr("Not set"))
                .into_any_element();
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(self.time_step(t, which, -30, "−30", cx))
            .child(
                div()
                    .w(px(56.))
                    .flex()
                    .justify_center()
                    .text_size(px(15.))
                    .font_semibold()
                    .child(format!("{hour:02}:{minute:02}")),
            )
            .child(self.time_step(t, which, 30, "＋30", cx))
            .into_any_element()
    }

    fn time_step(
        &self,
        t: &Tokens,
        which: Which,
        minutes: i32,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .px_2()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .border_color(t.border)
            .text_xs()
            .text_color(t.text_secondary)
            .hover(|s| s.bg(t.surface_sunken).border_color(t.border_strong))
            .id(ElementId::Name(format!("time-{label}-{}", which.label()).into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.bump_schedule(which, minutes);
                this.persist_settings();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn bump_schedule(&mut self, which: Which, minutes: i32) {
        let schedule = &mut self.settings.schedule;
        let slot = match which {
            Which::Start => &mut schedule.start_at,
            Which::Stop => &mut schedule.stop_at,
        };
        let (hour, minute, _) = slot.unwrap_or((23, 0, 0));
        let total = (i32::from(hour) * 60 + i32::from(minute) + minutes).rem_euclid(24 * 60);
        *slot = Some(((total / 60) as u8, (total % 60) as u8, 0));
    }

    fn weekday_chip(
        &self,
        t: &Tokens,
        day: usize,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = weekday_label(day);
        div()
            .w(px(30.))
            .h(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(on, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!on, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(format!("day-{day}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.schedule.days[day] = !this.settings.schedule.days[day];
                this.persist_settings();
                cx.notify();
            }))
            .child(name)
            .into_any_element()
    }

    /// The queue as its own page: what is waiting, in the order it will start.
    fn queue_page(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let mut waiting: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.status == Status::Queued)
            .collect();
        waiting.sort_by_key(|task| {
            (std::cmp::Reverse(task.priority), task.added, task.id)
        });
        let running: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.status.is_active())
            .collect();

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .h(px(44.))
                    .px_4()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(t.border)
                    .child(div().font_semibold().child(tc("column", "Queue")))
                    .child(
                        div().text_xs().text_color(t.text_tertiary).child(fmt(
                            tr("{active} at a time · {waiting} waiting"),
                            &[
                                ("active", &data(self.settings.active())),
                                ("waiting", &data(waiting.len())),
                            ],
                        )),
                    ),
            )
            .child(
                v_flex()
                    .p_4()
                    .gap_3()
                    .child(nav_group(t, tr("Downloading")))
                    .child(if running.is_empty() {
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Nothing is downloading"))
                            .into_any_element()
                    } else {
                        v_flex()
                            .gap_1()
                            .children(running.into_iter().map(|task| {
                                queue_row(t, task, None)
                            }))
                            .into_any_element()
                    })
                    .child(nav_group(t, tr("Waiting")))
                    .child(if waiting.is_empty() {
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("The queue is empty"))
                            .into_any_element()
                    } else {
                        v_flex()
                            .gap_1()
                            .children(
                                waiting
                                    .into_iter()
                                    .enumerate()
                                    .map(|(at, task)| {
                                        self.waiting_row(t, task, at + 1, cx)
                                    })
                                    .collect::<Vec<_>>(),
                            )
                            .into_any_element()
                    }),
            )
    }

    /// One helper's card on the Helpers page: what is in use, an install
    /// button, and a field to point at a program the person already has.
    pub(crate) fn helper_group(
        &self,
        t: &Tokens,
        kind: mdm_core::helpers::HelperKind,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let name = kind.label();
        let status = mdm_core::helpers::status(kind);
        let state = match &status {
            Some(info) => {
                let source = if info.chosen {
                    tr("(chosen)")
                } else if info.system {
                    tr("(system)")
                } else {
                    ""
                };
                format!(
                    "{} {}{}\n{}",
                    name,
                    data(&info.version),
                    source,
                    data(info.path.display())
                )
            }
            None => fmt(tr("{name}: not installed"), &[("name", tr(name))]),
        };
        let busy = self.helper_busy == Some(kind);
        let field = match kind {
            mdm_core::helpers::HelperKind::YtDlp => &self.helper_ytdlp_path,
            mdm_core::helpers::HelperKind::Ffmpeg => &self.helper_ffmpeg_path,
        };
        setting_group(
            t,
            name,
            hint,
            v_flex()
                .gap_2()
                .child(div().text_xs().child(state))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            div()
                                .px_3()
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .rounded(layout::RADIUS_MD)
                                .bg(if busy { t.neutral_soft } else { t.accent })
                                .text_color(if busy { t.text_tertiary } else { t.accent_fg })
                                .id(ElementId::Name(format!("helper-install-{name}").into()))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    let Some(hub) = &this.video else { return };
                                    this.helper_busy = Some(kind);
                                    this.helper_status =
                                        fmt(tr("Installing {name}…"), &[("name", tr(name))]);
                                    hub.install_helper(kind, &this.settings.proxy);
                                    cx.notify();
                                }))
                                .child(if busy { tr("Installing…") } else { tr("Install / Update") }),
                        )
                        .when(status.as_ref().is_some_and(|s| s.chosen), |this| {
                            this.child(
                                div()
                                    .px_3()
                                    .h(px(26.))
                                    .flex()
                                    .items_center()
                                    .rounded(layout::RADIUS_MD)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .id(ElementId::Name(format!("helper-forget-{name}").into()))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                        if let Some(hub) = &this.video {
                                            this.helper_status = hub.forget_helper(kind)
                                                .map(|_| {
                                                    fmt(
                                                        tr("{name} uses its default program again"),
                                                        &[("name", tr(name))],
                                                    )
                                                })
                                                .unwrap_or_else(|e| {
                                                    fmt(
                                                        tr("Could not restore it: {why}"),
                                                        &[("why", &data(e))],
                                                    )
                                                });
                                        }
                                        cx.notify();
                                    }))
                                    .child(tr("Restore default")),
                            )
                        }),
                )
                .child(Input::new(field).w_full())
                .child(
                    div()
                        .w(px(90.))
                        .px_3()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .rounded(layout::RADIUS_MD)
                        .border_1()
                        .border_color(t.border)
                        .text_xs()
                        .text_color(t.text_secondary)
                        .id(ElementId::Name(format!("helper-choose-{name}").into()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let path = match kind {
                                mdm_core::helpers::HelperKind::YtDlp =>
                                    this.helper_ytdlp_path.read(cx).value().to_string(),
                                mdm_core::helpers::HelperKind::Ffmpeg =>
                                    this.helper_ffmpeg_path.read(cx).value().to_string(),
                            };
                            if path.is_empty() {
                                this.helper_status = tr("Fill in the program's path first").into();
                            } else if let Some(hub) = &this.video {
                                this.helper_status = hub.choose_helper(kind, path.into())
                                    .map(|v| {
                                        fmt(
                                            tr("{name} {version} is the program now"),
                                            &[("name", tr(name)), ("version", &data(v))],
                                        )
                                    })
                                    .unwrap_or_else(|e| {
                                        fmt(
                                            tr("Could not set it: {why}"),
                                            &[("why", &data(e))],
                                        )
                                    });
                            }
                            let _ = window;
                            cx.notify();
                        }))
                        .child(tr("Use this program")),
                ),
        )
    }

    /// The video section of the Add sheet: a lookup status, or the quality
    /// list when the page turned out to be a video.
    fn video_picker(&self, t: &Tokens, sheet: &AddSheet, cx: &mut Context<Self>) -> AnyElement {
        let mut column = v_flex().gap_1();
        if !self.video_state.is_empty() {
            column = column.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(self.video_state.clone()),
            );
        }
        if self.video_install {
            column = column.child(
                Button::new("install-ytdlp")
                    .label(tr("Install yt-dlp"))
                    .primary()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        if let Some(hub) = &this.video {
                            hub.install(&this.settings.proxy);
                            this.video_state = tr("Installing yt-dlp…").into();
                            this.video_install = false;
                        }
                        cx.notify();
                    })),
            );
        }
        if let Some(lookup) = &self.video_lookup {
            column = column.child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(lookup.title.clone()),
            );
            // Split by whether a line has a picture: the separate sound-only
            // choices are a different thing from a quality, so they get their
            // own tab.
            let video_count = lookup
                .qualities
                .iter()
                .filter(|q| q.height.is_some())
                .count();
            let audio_count = lookup.qualities.len() - video_count;
            let tab = sheet.quality_tab;
            // Tab strip: the count keeps the hidden group discoverable.
            column = column.child(
                TabBar::new("quality-tabs")
                    .outline()
                    .small()
                    .child(Tab::new().small().label(fmt(
                        tr("Video {count}"),
                        &[("count", &data(video_count))],
                    )))
                    .child(Tab::new().small().label(fmt(
                        tr("Audio {count}"),
                        &[("count", &data(audio_count))],
                    )))
                    .selected_index(if tab == QualityTab::Video { 0 } else { 1 })
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        let tab = if *ix == 0 { QualityTab::Video } else { QualityTab::Audio };
                        if let Some(sheet) = &mut this.add {
                            sheet.quality_tab = tab;
                            // Keep the file name's extension in step with the group.
                            let first = this.video_lookup.as_ref().and_then(|l| {
                                l.qualities.iter().position(|q| {
                                    (q.height.is_some()) == (tab == QualityTab::Video)
                                })
                            });
                            if let Some(ix) = first
                                && let Some(lookup) = &this.video_lookup
                                && let Some(q) = lookup.qualities.get(ix)
                            {
                                sheet.quality_index = Some(ix);
                                let stem = if sheet.filename.trim().is_empty() {
                                    "download".to_string()
                                } else {
                                    file_stem(&sheet.filename)
                                };
                                sheet.filename = format!("{stem}.{}", q.ext);
                                let input = sheet.filename_input.clone();
                                input.update(cx, |state, cx| {
                                    state.set_value(sheet.filename.clone(), window, cx)
                                });
                            }
                        }
                        cx.notify();
                    })),
            );
            // A capped, scrollable list so a long quality menu never pushes
            // the sheet's buttons out of the window.
            let mut list = v_flex().gap_1().max_h(px(220.)).overflow_y_scrollbar();
            for (index, quality) in lookup.qualities.iter().enumerate() {
                if (quality.height.is_some()) != (tab == QualityTab::Video) {
                    continue;
                }
                let label = quality.text();
                let ext = quality.ext.clone();
                let selected = sheet.quality_index.unwrap_or(0) == index;
                list = list.child(
                    div()
                        .px_2()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(layout::RADIUS_SM)
                        .border_1()
                        .when(selected, |this| {
                            this.border_color(t.accent).bg(t.accent_soft)
                        })
                        .when(!selected, |this| {
                            this.border_color(t.border).hover(|s| s.bg(t.surface_sunken))
                        })
                        .id(("video-quality", index as u32))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            // Choosing a quality only selects it; the single
                            // Download button starts the download. Keep the
                            // file name's extension in step with the choice.
                            let Some(sheet) = &mut this.add else { return };
                            sheet.quality_index = Some(index);
                            let stem = if sheet.filename.trim().is_empty() {
                                "download".to_string()
                            } else {
                                file_stem(&sheet.filename)
                            };
                            sheet.filename = format!("{stem}.{ext}");
                            let input = sheet.filename_input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value(sheet.filename.clone(), window, cx)
                            });
                            cx.notify();
                        }))
                        .child(div().text_xs().child(label))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(quality_size(quality.size, quality.approx)),
                        ),
                );
            }
            column = column.child(list);
        }
        column.into_any_element()
    }

    /// The Add sheet: a link from the clipboard, the folder it lands in, and
    /// two buttons. It covers the window; Escape closes it, Enter starts it.
    fn add_sheet(&self, t: &Tokens, sheet: &AddSheet, cx: &mut Context<Self>) -> AnyElement {
        let has_link = !sheet.url.is_empty();
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000059))
            .occlude()
            .child(
                v_flex()
                    .w(px(480.))
                    .p_5()
                    .gap_3()
                    .occlude()
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => this.close_add(cx),
                            "enter" => this.confirm_add(cx),
                            _ => {}
                        }
                    }))
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_size(px(16.)).font_semibold().child(tr("Add new download")))
                            .child(
                                Button::new("reload-clipboard")
                                    .label(tr("Read the clipboard again"))
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.open_add(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Link")),
                    )
                    .child(Input::new(&sheet.input).w_full())
                    .child(self.video_picker(t, sheet, cx))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("File name")),
                    )
                    .child(Input::new(&sheet.filename_input).w_full())
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Save to")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .px_2()
                                    .h(px(28.))
                                    .flex()
                                    .items_center()
                                    .rounded(layout::RADIUS_SM)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .child(sheet.dir.display().to_string()),
                            )
                            .child(
                                Button::new("add-browse-dir")
                                    .label(tr("Browse..."))
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|_this: &mut Self, _: &ClickEvent, window, cx| {
                                        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: false,
                                            prompt: Some(tr("Choose the folder to save in").into()),
                                        });
                                        let _ = window;
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(paths))) = receiver.await
                                                && let Some(dir) = paths.into_iter().next()
                                            {
                                                this.update(cx, |this, cx| {
                                                    if let Some(sheet) = &mut this.add {
                                                        sheet.dir = dir;
                                                    }
                                                    cx.notify();
                                                }).ok();
                                            }
                                        }).detach();
                                    })),
                            ),
                    )
                    .when_some(sheet.error.clone(), |this, error| {
                        this.child(div().text_xs().text_color(t.danger).child(error))
                    })
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("add-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.close_add(cx);
                                    })),
                            )
                            .child(
                                Button::new("add-start")
                                    .label(tr("Start Download"))
                                    .primary()
                                    .disabled(!has_link)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.confirm_add(cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// A right click's menu: what can be done with the row under the pointer.
    fn row_menu(
        &self,
        t: &Tokens,
        menu: RowMenu,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(task) = self.tasks.get(menu.row) else {
            return div().into_any_element();
        };
        let finished = task.status == Status::Done;
        let has_link = !task.source.is_empty();

        // Kept inside the window: a menu that opens off the edge is useless.
        let width = px(184.);
        let height = px(256.);
        let x = menu.at.x.min(viewport.width - width - px(8.)).max(px(8.));
        let y = menu.at.y.min(viewport.height - height - px(8.)).max(px(8.));

        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("menu-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.menu = None;
                        cx.notify();
                    })),
            )
            .child(
                v_flex()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(width)
                    .p_1()
                    .gap_0p5()
                    .rounded(layout::RADIUS_LG)
                    .border_1()
                    .border_color(t.border_strong)
                    .bg(t.surface)
                    .occlude()
                    .child(self.menu_item(t, MenuAction::Open, tr("Open file"), finished, menu.row, cx))
                    .child(self.menu_item(t, MenuAction::Reveal, tr("Open folder"), true, menu.row, cx))
                    .child(menu_divider(t))
                    .child(self.menu_item(t, MenuAction::CopyLink, tc("extension", "Copy link"), has_link, menu.row, cx))
                    .child(self.menu_item(t, MenuAction::Redownload, tr("Redownload"), has_link, menu.row, cx))
                    .child(self.menu_item(t, MenuAction::VerifyChecksum, tr("Verify checksum"), true, menu.row, cx))
                    .child(menu_divider(t))
                    .child(self.menu_item(
                        t,
                        MenuAction::Trash,
                        tr("Move to Trash"),
                        task.path().exists(),
                        menu.row,
                        cx,
                    ))
                    .child(self.menu_item(t, MenuAction::Remove, tc("extension", "Remove from list"), true, menu.row, cx)),
            )
            .into_any_element()
    }

    /// The checksum dialog: paste a published hash, check the saved file, or
    /// keep it on the task so the engine checks when the download ends.
    fn checksum_dialog_view(&self, t: &Tokens, dialog: &ChecksumDialog, cx: &mut Context<Self>) -> AnyElement {
        let row = dialog.row;
        let result = dialog.result.clone();
        let result_color = if result.starts_with("✓") {
            t.accent
        } else if result.is_empty() {
            t.text_tertiary
        } else {
            t.danger
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x00000059))
                    .id("checksum-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.checksum_dialog = None;
                        cx.notify();
                    })),
            )
            .child(
                v_flex()
                    .w(px(400.))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_semibold()
                            .child(tr("Verify checksum")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Paste the checksum the file's page publishes. A finished file is checked now; one still downloading, when it ends.")),
                    )
                    .child(Input::new(&dialog.input).w_full())
                    .when(!result.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(result_color)
                                .child(result.clone()),
                        )
                    })
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("checksum-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.checksum_dialog = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("checksum-verify")
                                    .label(tr("Verify"))
                                    .primary()
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                        let Some(dlg) = &this.checksum_dialog else { return };
                                        let text = dlg.input.read(cx).value().to_string();
                                        let Some(task) = this.tasks.get(row).cloned() else { return };
                                        let path = task.path();
                                        let verdict = if path.is_file() {
                                            mdm_core::checksum::verify_file(&path, &text)
                                        } else {
                                            mdm_core::checksum::Verdict::Unreadable(tr("The file isn't finished downloading yet").into())
                                        };
                                        let message = match verdict {
                                            mdm_core::checksum::Verdict::Match => {
                                                tr("✓ Matches: the file is the one the checksum names").to_string()
                                            }
                                            mdm_core::checksum::Verdict::Mismatch(got) => {
                                                fmt(
                                                    tr("✗ Mismatch: the file's is {got}"),
                                                    &[("got", &data(got))],
                                                )
                                            }
                                            mdm_core::checksum::Verdict::BadHash => {
                                                tr("Not a checksum this can read").to_string()
                                            }
                                            mdm_core::checksum::Verdict::Unreadable(why) => why,
                                        };
                                        // Keep a valid hash on the task so the engine
                                        // checks it when a running download ends.
                                        if mdm_core::checksum::hash_valid(&text) {
                                            if let Some(slot) = this.tasks.iter_mut().find(|t| t.id == task.id) {
                                                slot.checksum = text;
                                            }
                                            this.persist();
                                        }
                                        if let Some(dlg) = &mut this.checksum_dialog {
                                            dlg.result = message;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// A small confirmation over the list: "move these to the trash?".
    fn confirm_dialog_view(&self, t: &Tokens, dialog: &ConfirmDialog, cx: &mut Context<Self>) -> AnyElement {
        let text = dialog.text.clone();
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x00000059))
                    .id("confirm-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.confirm_dialog = None;
                        cx.notify();
                    })),
            )
            .child(
                v_flex()
                    .w(px(360.))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .child(div().text_size(px(15.)).font_semibold().child(tr("Move to Trash")))
                    .child(div().text_xs().text_color(t.text_tertiary).child(text))
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("confirm-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.confirm_dialog = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("confirm-trash")
                                    .label(tr("Move to Trash"))
                                    .primary()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        let Some(dlg) = this.confirm_dialog.take() else { return };
                                        match dlg.action {
                                            ConfirmAction::TrashSelection => this.trash_selected_now(cx),
                                            ConfirmAction::TrashRow(at) => this.trash_row(at, cx),
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn menu_item(
        &self,
        t: &Tokens,
        action: MenuAction,
        label: &'static str,
        enabled: bool,
        row: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let danger = matches!(action, MenuAction::Remove);
        div()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .rounded(layout::RADIUS_SM)
            .text_size(px(12.))
            .id(ElementId::Name(format!("menu-{label}").into()))
            .when(enabled && danger, |this| this.text_color(t.danger))
            .when(enabled && !danger, |this| this.text_color(t.text_primary))
            .when(!enabled, |this| this.text_color(t.text_tertiary))
            .when(enabled, |this| {
                this.hover(|s| s.bg(t.accent_soft))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.menu_do(action, row, window, cx);
                    }))
            })
            .child(label)
            .into_any_element()
    }

    /// The ⌘K palette: a searchable list of places to go.
    fn command_palette(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.entity();
        let items = COMMANDS
            .iter()
            .map(|kind| CommandItem::new().label(kind.label()))
            .collect::<Vec<_>>();
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(px(72.))
            .bg(rgba(0x00000040))
            .child(
                v_flex()
                    .w(px(460.))
                    .max_h(px(420.))
                    .rounded(layout::RADIUS_XL)
                    .border_1()
                    .border_color(t.border_strong)
                    .bg(t.surface)
                    .shadow_lg()
                    .child(
                        Command::new(&self.command)
                            .items(items)
                            .placeholder(tr("Type a command or a setting…"))
                            .on_confirm({
                                let shell = shell.clone();
                                move |index, _, cx| {
                                let Some(kind) = COMMANDS.get(index.row) else {
                                    return;
                                };
                                let kind = *kind;
                                let _ = shell.update(cx, |this, cx| {
                                    this.command_open = false;
                                    let route = match kind {
                                        CommandKind::All => Route::Downloads(View::All),
                                        CommandKind::Unfinished => Route::Downloads(View::Unfinished),
                                        CommandKind::Done => Route::Downloads(View::Done),
                                        CommandKind::Failed => Route::Downloads(View::Failed),
                                        CommandKind::Queues => Route::Queues,
                                        CommandKind::Scheduler => Route::Scheduler,
                                        CommandKind::Settings(section) => Route::Settings(section),
                                    };
                                    this.go(route, cx);
                                });
                                }
                            })
                            .on_cancel(move |_, cx| {
                                let _ = shell.clone().update(cx, |this, cx| {
                                    this.command_open = false;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    fn detail(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.shown().map(|task| self.detail_body(t, task, cx));
        v_flex()
            .w(layout::DETAIL_W)
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(t.border)
            .p_4()
            .gap_3()
            .when_some(body, |this, body| this.child(body))
    }

    fn detail_body(&self, t: &Tokens, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let size = task.size.map(bytes).unwrap_or_else(|| tr("size unknown").into());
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

        v_flex()
            .gap_3()
            .child(div().font_semibold().child(task.name.clone()))
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(format!("{size} · {host}")),
            )
            .when_some(task.error.clone(), |this, error| {
                this.child(div().text_xs().text_color(t.danger).child(error))
            })
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_xs().text_color(t.text_tertiary).child(tr("Segments")))
                    .child(h_flex().gap_0p5().children((0..cells).map(move |i| {
                        div()
                            .flex_1()
                            .h(px(14.))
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
            .child(field(
                t,
                tr("Connection"),
                if task.status.is_active() {
                    format!("{} / {}", task.connections, task.connections_max)
                } else {
                    "—".to_string()
                },
            ))
            .child(field(
                t,
                tr("Speed"),
                if task.status.is_active() {
                    rate(task.rate)
                } else {
                    "—".to_string()
                },
            ))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(fmt(
                                tr("Speed limit · {limit}"),
                                &[(
                                    "limit",
                                    &if task.speed_limit > 0 {
                                        data(format!("{} MB/s", task.speed_limit / 1_000_000))
                                    } else {
                                        tr("Follow the global limit").to_owned()
                                    },
                                )],
                            )),
                    )
                    .child(h_flex().gap_1().children(
                        [0, 1_000_000, 5_000_000, 10_000_000]
                            .into_iter()
                            .map(|bytes| self.row_limit_choice(t, task.id, bytes, cx))
                            .collect::<Vec<_>>(),
                    )),
            )
            .child(field(t, tr("Downloaded"), bytes(task.done)))
            .when(!task.checksum.is_empty(), |this| {
                this.child(field(t, tr("Checksum"), shorten(&task.checksum, 32)))
            })
            .when_some(task.extract.clone(), |this, note| {
                let color = if note.starts_with(tr("Extract failed")) {
                    t.danger
                } else {
                    t.success
                };
                this.child(
                    h_flex()
                        .justify_between()
                        .gap_3()
                        .child(div().text_xs().text_color(t.text_tertiary).child(tr("Extract")))
                        .child(div().min_w_0().truncate().text_xs().text_color(color).child(note)),
                )
            })
            .child(field(t, tr("Category"), task.category.label().to_string()))
            .child(field(
                t,
                tr("Added"),
                if task.added == 0 {
                    // Written before rows carried a date.
                    "—".to_string()
                } else {
                    ago(task.added)
                },
            ))
            .child(field(t, tr("Save to"), task.dir.display().to_string()))
            .into_any_element()
    }
}

/// A 22px square button for the row's hover actions.
fn icon_button(
    t: &Tokens,
    id: String,
    glyph: &'static str,
    action: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
    cx: &mut Context<Shell>,
) -> AnyElement {
    div()
        .id(ElementId::Name(id.into()))
        .w(px(22.))
        .h(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(layout::RADIUS_SM)
        .text_size(px(11.))
        .text_color(t.text_secondary)
        .hover(|s| s.bg(t.surface_sunken).text_color(t.accent))
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            cx.stop_propagation();
            action(this, cx);
        }))
        .child(glyph)
        .into_any_element()
}

fn status_look(t: &Tokens, status: Status) -> (&'static str, Rgba, Rgba) {
    match status {
        Status::Running => (tr("Downloading"), t.accent_soft, t.accent),
        Status::Connecting => (tr("Connecting..."), t.accent_soft, t.accent),
        Status::Done => (tr("Finished"), t.success_soft, t.success),
        Status::Queued => (tr("Queued"), t.neutral_soft, t.text_secondary),
        Status::Paused => (tr("Paused"), t.neutral_soft, t.text_secondary),
        Status::Failed => (tr("Connection lost"), t.danger_soft, t.danger),
    }
}

/// The row's second line: what it is doing, in the words the list uses.
fn row_meta(task: &Task) -> String {
    match task.status {
        Status::Running => {
            let left = task.size.map(|s| s.saturating_sub(task.done)).unwrap_or(0);
            let connections = tn(
                u64::from(task.connections),
                "{n} connection",
                "{n} connections",
            );
            match eta(left, task.rate) {
                Some(left) => fmt(
                    tr("{rate} · {left} left · {connections}"),
                    &[
                        ("rate", &data(rate(task.rate))),
                        ("left", &data(left)),
                        ("connections", &connections),
                    ],
                ),
                None => fmt(
                    tr("{rate} · {connections}"),
                    &[("rate", &data(rate(task.rate))), ("connections", &connections)],
                ),
            }
        }
        Status::Connecting => tr("Connecting...").into(),
        Status::Done => task.size.map(bytes).unwrap_or_default(),
        Status::Queued => match task.size {
            Some(size) => fmt(tr("{size} · waiting"), &[("size", &data(bytes(size)))]),
            None => tr("Waiting").into(),
        },
        Status::Paused => fmt(tr("Paused · {done}"), &[("done", &data(bytes(task.done)))]),
        Status::Failed => match &task.error {
            Some(why) => fmt(
                tr("{why} · press Space to retry"),
                &[("why", &data(shorten(why, 48)))],
            ),
            None => tr("Stopped · press Space to retry").into(),
        },
    }
}

// ---- settings (three columns) ----------------------------------------------------------

/// A segmented control's option that changes nothing yet.
pub(crate) fn pill(t: &Tokens, label: &'static str, active: bool) -> impl IntoElement {
    div()
        .px_3()
        .h(px(26.))
        .flex()
        .items_center()
        .rounded(layout::RADIUS_MD)
        .border_1()
        .when(active, |this| {
            this.border_color(t.accent)
                .bg(t.accent_soft)
                .text_color(t.accent)
        })
        .when(!active, |this| {
            this.border_color(t.border).text_color(t.text_tertiary)
        })
        .child(label)
}


// ---- small pieces ----------------------------------------------------------------------

fn nav_group(t: &Tokens, label: &'static str) -> impl IntoElement {
    h_flex()
        .h(px(28.))
        .px_2()
        .items_center()
        .text_color(t.text_secondary)
        .child(label)
}

fn divider(_t: &Tokens) -> impl IntoElement {
    gpui_kit::component::separator::Separator::horizontal()
}

pub(crate) fn field(t: &Tokens, name: &'static str, value: String) -> impl IntoElement {
    h_flex()
        .justify_between()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(name),
        )
        .child(div().min_w_0().truncate().text_xs().child(value))
}

