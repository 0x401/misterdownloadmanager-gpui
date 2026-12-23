//! The shell: one window, one sidebar, a route inside it.
//!
//! Nothing here opens a second window. Downloads, the settings (three columns:
//! sidebar, sections, content — PLAN.md §2.2) and statistics all swap the same
//! content area; the speed and scheduled-task tools sit in the bottom-right.
//!
//! The rows come from [`mdm_core`]; this file paints them and turns clicks into
//! [`Pick`]s. No rule about what a download *is* lives here.
//!
//! This module keeps the window's state and the frame around it; the work is
//! split by capability:
//!
//! | Module       | What it owns                                                    |
//! | ------------ | --------------------------------------------------------------- |
//! | [`chrome`]   | the title bar, the sidebar, and the content area's route switch  |
//! | [`downloads`]| the list's page, the properties strip, and the queue behind them  |
//! | [`settings`] | the three-column preferences pages and their controls            |
//! | [`bottom_tools`] | the bottom-right speed limit and scheduled task tools        |
//! | [`overlays`] | the Add sheet and the two dialogs                           |
//! | [`browser`]  | the extension's native host, its quality menu, and its links     |
//! | [`files`]    | sizes, ages, file names, and the system's open / trash calls     |
//! | [`widgets`]  | the key/value line, the status chip, the sidebar's rule          |
//!
//! [`Shell`] groups its state along the same lines: navigation, the download
//! engine, preferences, the browser/video helpers, and one [`OverlayState`]
//! for everything that floats above the list.

use crate::theme::{self, Tokens};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::base::input::{InputEvent, InputState, TextareaState};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::components::scroll::ScrollableElement as _;
use gpui_kit_modern::components::toast::{ToastCard, ToastKind as ModernToastKind};
use gpui_kit_modern::components::tooltip::{HoverTip, tooltip_overlay};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
// The look-up is `tr`, not `t`: in this crate `t` is the theme's tokens.
use mdm_core::i18n::{fmt, t as tr, tc};
use mdm_core::settings::ProxyMode;
use mdm_core::{Category, Pick, Selection, Settings, Status, Task};
use mdm_jobs::{Job, Runner};
use std::sync::Arc;

mod aria2;
mod automation;
mod browser;
mod chrome;
mod context_menu;
mod controls;
pub(crate) use context_menu::{ContextMenuItem, ContextMenuRow};
mod downloads;
mod drops;
mod files;
mod notify;
mod bottom_tools;
mod overlays;
mod search;
mod sendto;
mod settings;
mod stats;
mod widgets;

// What the window itself reaches for, from the modules that own it.
use browser::{BrowserLookup, PlaylistState};
pub(crate) use browser::query_host_status;
pub(crate) use files::*;
use overlays::OverlayState;
pub(crate) use widgets::*;

/// Which downloads the list shows: the sidebar's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    All,
    Unfinished,
    Done,
    Failed,
    /// Thunder's 回收站 tab: rows put in the software recycle bin, still in
    /// the list and restorable, with their files untouched.
    Trash,
    /// One of the six built-in categories, with the user's name if renamed.
    Category(Category),
    /// A category created in Options → Save to, by its stable name.
    Custom(String),
}

impl View {
    pub fn label(&self) -> String {
        match self {
            View::All => tr("All Downloads").to_owned(),
            View::Unfinished => tr("Unfinished").to_owned(),
            View::Done => tr("Finished").to_owned(),
            View::Failed => tc("extension", "Failed").to_owned(),
            View::Trash => tr("Recycle bin").to_owned(),
            View::Category(category) => category.label().to_owned(),
            View::Custom(name) => name.clone(),
        }
    }

    /// Does `task` belong in this view? Rows keep a built-in category; a
    /// custom one is for the sidebar's own list, so it matches nothing here.
    pub fn matches(&self, task: &Task) -> bool {
        match self {
            View::All => !task.trashed,
            View::Unfinished => !task.trashed && task.status != Status::Done,
            View::Done => !task.trashed && task.status == Status::Done,
            View::Failed => !task.trashed && task.status == Status::Failed,
            View::Trash => task.trashed,
            View::Category(category) => !task.trashed && task.category == *category,
            View::Custom(_) => false,
        }
    }

    /// What the list says when this view has nothing.
    pub fn empty_hint(&self) -> &'static str {
        match self {
            View::All => tr("Paste a link, or press “＋ New” at the top right"),
            View::Trash => tr("The recycle bin is empty"),
            _ => tr("This category or queue holds no downloads yet."),
        }
    }

    /// The row's stable element id: a translated label is not an identity, it
    /// changes with the language. A custom name is already user-owned.
    fn key(&self) -> String {
        match self {
            View::All => "nav-view-all".to_owned(),
            View::Unfinished => "nav-view-unfinished".to_owned(),
            View::Done => "nav-view-done".to_owned(),
            View::Failed => "nav-view-failed".to_owned(),
            View::Trash => "nav-view-trash".to_owned(),
            View::Category(Category::Video) => "nav-category-video".to_owned(),
            View::Category(Category::Music) => "nav-category-music".to_owned(),
            View::Category(Category::Documents) => "nav-category-documents".to_owned(),
            View::Category(Category::Programs) => "nav-category-programs".to_owned(),
            View::Category(Category::Compressed) => "nav-category-compressed".to_owned(),
            View::Category(Category::Other) => "nav-category-other".to_owned(),
            View::Custom(name) => format!("nav-category-custom-{name}"),
        }
    }
}

/// The 已完成 tab's 全部 filter: Thunder's funnel menu (全部 / 视频 / 软件 /
/// 种子 / 音乐 / 文档 / 压缩包).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DoneFilter {
    #[default]
    All,
    Video,
    Programs,
    Torrents,
    Music,
    Documents,
    Archives,
}

impl DoneFilter {
    pub const ALL: [DoneFilter; 7] = [
        DoneFilter::All,
        DoneFilter::Video,
        DoneFilter::Programs,
        DoneFilter::Torrents,
        DoneFilter::Music,
        DoneFilter::Documents,
        DoneFilter::Archives,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DoneFilter::All => tr("All"),
            DoneFilter::Video => Category::Video.label(),
            DoneFilter::Programs => tr("Software"),
            DoneFilter::Torrents => tr("Torrents"),
            DoneFilter::Music => Category::Music.label(),
            DoneFilter::Documents => Category::Documents.label(),
            DoneFilter::Archives => tr("Archives"),
        }
    }

    pub fn matches(self, task: &Task) -> bool {
        match self {
            DoneFilter::All => true,
            DoneFilter::Video => task.category == Category::Video,
            DoneFilter::Programs => task.category == Category::Programs,
            DoneFilter::Torrents => task.torrent_id.is_some() || task.torrent_hash.is_some(),
            DoneFilter::Music => task.category == Category::Music,
            DoneFilter::Documents => task.category == Category::Documents,
            DoneFilter::Archives => task.category == Category::Compressed,
        }
    }
}

/// What the content area shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Route {
    Downloads(View),
    Settings(Section),
    Statistics,
}

/// The settings sections: the pages the egui program had, plus the ones this
/// interface added (tools, torrents).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    General,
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
    Torrents,
    Remote,
}

impl Section {
    pub const ALL: [Section; 14] = [
        Section::General,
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
        Section::Torrents,
        Section::Remote,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::General => tr("General"),
            Section::FileTypes => tr("File types"),
            Section::SaveTo => tr("Save to"),
            Section::Downloads => tr("Downloads"),
            Section::Connection => tr("Connection"),
            Section::Proxy => tr("Proxy / Socks"),
            Section::Logins => tr("Sites Logins"),
            Section::Accounts => tr("Accounts"),
            Section::Sounds => tr("Sounds"),
            Section::Regional => tr("Regional"),
            Section::Archives => tr("Archives"),
            Section::Helpers => tr("Helpers"),
            Section::Torrents => tr("Torrents"),
            Section::Remote => tr("Remote control"),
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
        rule: &mdm_ipc::siterules::SiteRule,
        rule_connections: u32,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let site = cx.new(|cx| InputState::new(window, cx).default_value(rule.site.clone()));
        let connections =
            cx.new(|cx| InputState::new(window, cx).default_value(rule_connections.to_string()));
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

        subs.push(cx.subscribe_in(
            &site,
            window,
            move |this, state, _event: &InputEvent, _window, cx| {
                let value = state.read(cx).value().to_string();
                if let Some(rule) = this.settings.site_rules.get_mut(at) {
                    let old = std::mem::replace(&mut rule.site, value.clone());
                    // Connections live in the shared `conn_exceptions` list
                    // beside the rule, under the same pattern.
                    for (site, _) in this.settings.conn_exceptions.iter_mut() {
                        if *site == old {
                            *site = value.clone();
                        }
                    }
                    this.persist_settings();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &connections,
            window,
            move |this, state, _event: &InputEvent, _window, cx| {
                let value = state
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(0)
                    .clamp(
                        mdm_core::settings::MIN_CONNECTIONS,
                        mdm_core::settings::MAX_CONNECTIONS,
                    );
                let Some(site) = this.settings.site_rules.get(at).map(|r| r.site.clone()) else {
                    return;
                };
                match this
                    .settings
                    .conn_exceptions
                    .iter_mut()
                    .find(|(pattern, _)| *pattern == site)
                {
                    Some((_, n)) => *n = value,
                    None => this.settings.conn_exceptions.push((site, value)),
                }
                this.persist_settings();
                cx.notify();
            },
        ));
        subs.push(cx.subscribe_in(
            &agent,
            window,
            move |this, state, _event: &InputEvent, _window, cx| {
                let value = state.read(cx).value().trim().to_string();
                if let Some(rule) = this.settings.site_rules.get_mut(at) {
                    rule.user_agent = value;
                    this.persist_settings();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &headers,
            window,
            move |this, state, _event: &InputEvent, _window, cx| {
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
            },
        ));
        Self {
            site,
            connections,
            agent,
            headers,
            _subs: subs,
        }
    }
}

/// Which proxy field an input box edits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProxyField {
    Url,
    User,
    Password,
    Script,
}

/// How the list is ordered.
#[allow(dead_code)] // the Thunder-style button sorts by time; the other keys stay for core/tests
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SortKey {
    /// Newest first: the order the list is read in.
    #[default]
    Added,
    Name,
    Size,
    Progress,
    Status,
    Duration,
    /// What came in over the active time (#2782).
    AverageSpeed,
}

/// Thunder's top-centre toast: a white rounded pill with a status glyph.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Success,
    Failure,
}

#[derive(Clone)]
pub(crate) struct ToastState {
    pub(crate) text: String,
    pub(crate) kind: ToastKind,
    pub(crate) seq: u64,
}

pub struct Shell {
    // Navigation and window chrome — what route is on screen and how it looks.
    pub(crate) route: Route,
    pub(crate) dark: bool,
    /// The person picked a mode with the title bar's toggle: the system's
    /// appearance no longer changes it while this window runs (#2529).
    pub(crate) dark_pinned: bool,
    /// The system's appearance, watched so a change applies at once — the
    /// frame that wakes on it. Only the toggle stops it.
    _appearance: Subscription,
    /// Minimize-to-notification-area: AppKit hides occlusion as "minimized"
    /// too, so the observer asks AppKit whether it was the yellow button.
    _minimize_to_tray: Subscription,
    pub(crate) focus: FocusHandle,
    pub(crate) bounds_dirty: bool,
    pub(crate) bounds_saved: std::time::Instant,

    // Floating surfaces — the Add sheet and the two dialogs.
    // Their fields and subscriptions move together as one unit.
    pub(crate) surfaces: OverlayState,

    // The download engine — borrowed from the process-wide engines so closing
    // this window does not stop the downloads. `table_data` is the snapshot
    // the delegate reads each frame.
    pub(crate) runner: Arc<Runner>,
    pub(crate) jobs: Arc<std::sync::Mutex<Vec<Job>>>,
    pub(crate) next_id: u64,
    pub(crate) tasks: Vec<Task>,
    /// When each running row's current active interval began, for the
    /// Download duration column. Not saved: only the totals are.
    pub(crate) active_since: std::collections::HashMap<u64, std::time::Instant>,
    pub(crate) selection: Selection,
    pub(crate) sort: SortKey,
    pub(crate) descending: bool,
    pub(crate) sort_menu_open: bool,
    /// The 按时间排序 button's window bounds, captured at prepaint so its
    /// dropdown can match the button's width and sit 6px below it.
    pub(crate) sort_button_bounds: controls::AnchorBounds,
    /// The + button's dropdown (添加链接 / 添加 BT / 批量添加任务) and the
    /// button bounds its card aligns to.
    pub(crate) plus_menu_open: bool,
    pub(crate) plus_button_bounds: controls::AnchorBounds,
    /// 已完成 tab: the funnel filter and whether its menu is open.
    pub(crate) done_filter: DoneFilter,
    pub(crate) done_filter_open: bool,
    /// The 已完成 filter pill's window bounds, captured like the sort pill so
    /// its menu sits 6px below and right-aligns to it.
    pub(crate) done_filter_button_bounds: controls::AnchorBounds,
    /// Bottom-right 限速下载 tool and its menu.
    pub(crate) speed_menu_open: bool,
    pub(crate) speed_button_bounds: controls::AnchorBounds,
    /// Bottom-right 计划任务 tool and its small time popover.
    pub(crate) schedule_popover_open: bool,
    pub(crate) schedule_button_bounds: controls::AnchorBounds,
    pub(crate) schedule_time: Entity<InputState>,
    pub(crate) _schedule_time_subscription: Subscription,
    pub(crate) schedule_error: Option<String>,
    /// Last countdown second pushed to the view, so ticks only redraw on change.
    pub(crate) schedule_remaining: Option<u64>,
    /// The row action (or search locate) button under the pointer, drawn as a
    /// small dark bubble above that button with a fixed gap.
    pub(crate) hover_tip: Option<HoverTip>,
    /// The same bubble for the sidebar footer's theme and settings buttons.
    pub(crate) sidebar_tip: Option<HoverTip>,
    /// Thunder-style toast shown briefly under the tab row.
    pub(crate) toast: Option<ToastState>,
    pub(crate) toast_seq: u64,
    /// The row under the pointer: its size lane swaps to the action buttons.
    pub(crate) hover_row: Option<u64>,
    /// The task whose right-hand properties panel is open (任务详情 / 文件数 link).
    pub(crate) detail_panel: Option<u64>,
    /// The row's right-click menu, drawn in Thunder's compact style.
    pub(crate) row_menu: Option<RowMenuState>,
    /// Context menus opened from the details panel or dialog file lists.
    pub(crate) context_menu: Option<context_menu::ContextMenuState>,
    /// Self-opened pop-ups held while this window was full-screen (#1773).
    pub(crate) held_popups: Vec<String>,
    /// Preview links made for running videos (#3124), by row and final file:
    /// removed once the video is done so the hidden folder doesn't linger.
    pub(crate) previews: Vec<(u64, std::path::PathBuf)>,
    /// A download finished since anything last started: Options → Downloads →
    /// "Exit MDM when all downloads finish" waits for one of these (#2487).
    pub(crate) all_done_pending: bool,
    /// Anything is downloading or queued to start: the "Queue processing
    /// started / stopped" sound events follow this state's transitions.
    pub(crate) queue_active: bool,
    /// The ten-second countdown before "Exit MDM when all downloads finish"
    /// exits (#2487): a Cancel keeps MDM open.
    pub(crate) exit_when: mdm_core::exitwhen::ExitWhen,
    /// Seconds left on the exit countdown, as the dialog shows them; `None`
    /// while the dialog is closed.
    pub(crate) exit_left: Option<u64>,
    /// The exit countdown dialog's handle, for its focus trap and Escape.
    pub(crate) exit_focus: FocusHandle,
    /// Archives still being unpacked or tested: the same setting waits for
    /// them, like the original's "nothing extracted or tested" (#2487).
    pub(crate) extracts_running: usize,

    // Preferences — the saved settings plus the live inputs and subscriptions
    // that edit them: the two searches, the proxy fields, and the site rules.
    pub(crate) settings: Settings,
    /// Options → Save to: the category whose folder the page is editing.
    pub(crate) save_category: String,
    /// Thunder-style simplified settings: the selected top tab and its scroll.
    pub(crate) simple_tab: settings::SimpleTab,
    pub(crate) simple_scroll: ScrollHandle,
    pub(crate) save_to_dir: Entity<InputState>,
    pub(crate) _save_to_dir_subscription: Subscription,
    pub(crate) save_cat_name_input: Entity<InputState>,
    pub(crate) _save_cat_name_subscription: Subscription,
    pub(crate) save_cat_types_input: Entity<InputState>,
    pub(crate) _save_cat_types_subscription: Subscription,
    pub(crate) save_cat_sites_input: Entity<InputState>,
    pub(crate) _save_cat_sites_subscription: Subscription,
    pub(crate) general_note: String,
    pub(crate) search: Entity<InputState>,
    pub(crate) search_open: bool,
    pub(crate) search_tab: search::SearchTab,
    pub(crate) query: String,
    pub(crate) _search_subscription: Subscription,
    /// The download list's scroll position, so a search result can jump to its
    /// row even when it is off screen.
    pub(crate) list_scroll: UniformListScrollHandle,
    /// The download list's viewport in window coordinates, captured while it paints.
    pub(crate) list_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// A left-button drag over the list that paints a selection box and picks
    /// the rows it touches.
    pub(crate) marquee: Option<MarqueeState>,
    pub(crate) section_search: Entity<InputState>,
    pub(crate) section_query: String,
    pub(crate) _section_search_subscription: Subscription,
    pub(crate) proxy_url: Entity<InputState>,
    pub(crate) proxy_user: Entity<InputState>,
    pub(crate) proxy_password: Entity<InputState>,
    pub(crate) proxy_script: Entity<InputState>,
    pub(crate) _proxy_subscriptions: Vec<Subscription>,
    /// Options → Downloads → User-Agent: the box always shows an agent (the
    /// automatic one while the "custom" switch is off), and only a custom one
    /// is written to the settings.
    pub(crate) user_agent_input: Entity<InputState>,
    pub(crate) _user_agent_subscription: Subscription,
    pub(crate) site_inputs: Vec<SiteRuleInputs>,
    // Sites Logins + Debrid accounts (Options → Site logins / Accounts).
    pub(crate) login_site: Entity<InputState>,
    pub(crate) login_user: Entity<InputState>,
    pub(crate) login_password: Entity<InputState>,
    /// Options → Sites Logins → Cookies for video sites (#229, #2691): the
    /// browser's profile and the person's own cookie file, as typed.
    pub(crate) video_cookie_profile: Entity<InputState>,
    pub(crate) video_cookie_file: Entity<InputState>,
    pub(crate) _video_cookie_subscriptions: Vec<Subscription>,
    pub(crate) debrid_service: usize,
    pub(crate) debrid_secret: Entity<InputState>,
    pub(crate) debrid_user: Entity<InputState>,
    pub(crate) debrid_note: String,
    pub(crate) debrid_signin: Option<mdm_core::debrid::SignInState>,
    pub(crate) debrid: mdm_core::debrid::DebridHub,
    // Remote control: the server lives in core; these are the values the page
    // draws, refreshed on the shell's tick.
    pub(crate) remote_status: String,
    pub(crate) remote_port: Entity<InputState>,
    pub(crate) remote_listen: Entity<InputState>,
    pub(crate) _remote_subscriptions: Vec<Subscription>,
    pub(crate) remote_urls: Vec<String>,
    pub(crate) remote_fingerprint: Option<String>,
    pub(crate) remote_devices: Vec<mdm_core::remote::Device>,
    pub(crate) pair_code: Option<(String, u32)>,
    pub(crate) pair_note: String,
    // Send to device: MDMs we send to, transfers in flight, and the UI's fields.
    pub(crate) send_jobs: Vec<mdm_remote::Job>,
    pub(crate) send_after: Vec<(u64, String)>,
    pub(crate) cli_pairing: Option<sendto::PairSlot>,
    pub(crate) cli_paired: Option<String>,
    pub(crate) sendto_address: Entity<InputState>,
    pub(crate) sendto_code: Entity<InputState>,
    pub(crate) sendto_device: Entity<InputState>,
    pub(crate) sendto_link: Entity<InputState>,
    pub(crate) torrent_trackers: Entity<InputState>,
    /// Options → Torrents → watched folder for .torrent files (#2738).
    pub(crate) torrent_watch_dir: Entity<InputState>,
    pub(crate) _torrent_watch_dir_subscription: Subscription,
    /// The watched folder's .torrent files already handled.
    pub(crate) torrent_watch: mdm_core::torrentwatch::Watch,
    /// The start check (#2544) runs once per window, beside the window's thread.
    pub(crate) start_check_started: bool,
    /// Its files being looked up to add without asking.
    pub(crate) watch_probes: Vec<(std::path::PathBuf, mdm_core::torrent::Probe)>,
    pub(crate) torrent_ratio: Entity<InputState>,
    pub(crate) torrent_blocklist: Entity<InputState>,
    pub(crate) torrent_port: Entity<InputState>,
    pub(crate) torrent_upload: Entity<InputState>,
    /// What registering magnet links and .torrent files said, when it failed.
    pub(crate) torrent_note: String,
    pub(crate) torrent_minutes: Entity<InputState>,
    /// Options → Torrents → "Stop sharing once other seeds reach" (#2746).
    pub(crate) torrent_seeds: Entity<InputState>,
    pub(crate) _torrent_limit_subscriptions: Vec<Subscription>,
    pub(crate) _torrent_trackers_subscription: Subscription,
    pub(crate) seven_zip_path: Entity<InputState>,
    pub(crate) _seven_zip_subscription: Subscription,
    /// What checking the chosen 7-Zip said, when it isn't 7-Zip's command line
    /// program (#2895); empty once it answered as one.
    pub(crate) seven_zip_fault: String,
    /// The path last sent to that check, so typing doesn't start it twice.
    pub(crate) seven_zip_checked: Option<String>,
    pub(crate) archive_passwords: Entity<TextareaState>,
    pub(crate) _archive_passwords_subscription: Subscription,
    // Options → File types: the two lists typed straight into the page.
    pub(crate) auto_types: Entity<TextareaState>,
    pub(crate) _auto_types_subscription: Subscription,
    pub(crate) excluded_sites: Entity<TextareaState>,
    pub(crate) _excluded_sites_subscription: Subscription,
    /// Options → File types → "Don't take files smaller than (KB)".
    pub(crate) capture_min_kb_input: Entity<InputState>,
    pub(crate) _capture_min_kb_subscription: Subscription,
    // aria2's RPC: questions arrive from the process-wide listener and are
    // answered here, where the one list lives. Removed results and look-ups
    // are in-memory, as in aria2 itself.
    pub(crate) aria2_removed: std::collections::VecDeque<mdm_ipc::aria2::Row>,
    pub(crate) aria2_failed: std::collections::VecDeque<mdm_ipc::aria2::Row>,
    pub(crate) aria2_pending: Vec<aria2::Pending>,
    pub(crate) aria2_hidden: std::collections::HashSet<u64>,
    pub(crate) aria2_port: Entity<InputState>,
    pub(crate) aria2_token: Entity<InputState>,
    pub(crate) _aria2_subscriptions: Vec<Subscription>,

    // Browser extension, video hub, and helper tools — everything reached
    // through another process or the native-messaging host.
    pub(crate) video: Option<Arc<mdm_core::video::VideoHub>>,
    pub(crate) video_lookup: Option<mdm_core::video::Lookup>,
    pub(crate) video_state: String,
    pub(crate) video_install: bool,
    /// The look-up said the site needs a JavaScript runtime (#852), so the
    /// Add sheet offers to install one and to look the page up again.
    pub(crate) video_runtime_missing: bool,
    /// The look-up failed with words meaning yt-dlp is out of date while MDM
    /// ran the system's copy (#2973), so the Add sheet offers MDM's own copy
    /// and looks the page up again once it is in.
    pub(crate) video_outdated: bool,
    /// A playlist being listed for the Add sheet, with the entries ticked to
    /// download. None for a single video or a plain link.
    pub(crate) video_list: Option<PlaylistState>,
    pub(crate) gallery: Option<Arc<mdm_core::gallery::GalleryHub>>,
    pub(crate) torrent: Option<Arc<mdm_core::torrent::TorrentHub>>,
    /// The tabs under the properties strip for the selected torrent. Held on
    /// the shell so switching rows or settings does not lose the open tab.
    pub(crate) torrent_details: downloads::TorrentDetails,
    pub(crate) browser_lookup: Option<BrowserLookup>,
    pub(crate) link_batches: std::collections::HashMap<String, (usize, usize, Vec<String>)>,
    /// The helper whose own copy MDM is downloading (the Helpers page).
    pub(crate) helper_busy: Option<mdm_core::helpers::HelperKind>,
    /// The helper whose chosen program is being checked (`--version`).
    pub(crate) helper_checking: Option<mdm_core::helpers::HelperKind>,
    /// Why the last install or check on one helper failed, said on its row.
    pub(crate) helper_error: Option<(mdm_core::helpers::HelperKind, String)>,
    pub(crate) host_registered: bool,
    pub(crate) extension_browsers: Vec<(String, String)>,
    pub(crate) extension_poll: u32,
    /// Options → General → the shortcut box is waiting for a combination.
    pub(crate) recording_hotkey: bool,
    /// The box the keys of a shortcut are recorded into: it takes the focus
    /// while it waits, so no text field swallows them.
    pub(crate) hotkey_focus: FocusHandle,
    /// The last text the clipboard watch saw, so only a newly copied link is
    /// offered (Options → General, "Offer to download links copied to the
    /// clipboard").
    pub(crate) clipboard_seen: Option<String>,
    /// Ticks between two looks at the clipboard: about one a second, as the
    /// original looks.
    pub(crate) clipboard_poll: u32,
    /// The last answer of the global shortcut's registration: another program
    /// holding the combination is said on the General page.
    pub(crate) hotkey_taken_seen: bool,
    /// Statistics page (#2434): the record as last read, why it couldn't be,
    /// the reset's note, the period and tab chosen, and whether Reset
    /// statistics... is asking.
    pub(crate) stats: mdm_core::stats::Record,
    pub(crate) stats_error: Option<String>,
    pub(crate) stats_note: Option<String>,
    pub(crate) stats_period: mdm_core::stats::Period,
    pub(crate) stats_tab: usize,
    pub(crate) stats_reset_ask: bool,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens();
        let window_size = window.bounds().size;
        let confirm_dialog = self
            .surfaces
            .confirm_dialog
            .as_ref()
            .map(|dialog| self.confirm_dialog_view(&t, dialog, cx));
        let checksum_dialog = self
            .surfaces
            .checksum_dialog
            .as_ref()
            .map(|dialog| self.checksum_dialog_view(&t, dialog, cx));
        let connections_dialog = self
            .surfaces
            .connections_dialog
            .as_ref()
            .map(|dialog| self.connections_dialog_view(&t, dialog, cx));
        let request_dialog = self
            .surfaces
            .request_dialog
            .as_ref()
            .map(|dialog| self.request_dialog_view(&t, dialog, cx));
        let refresh_dialog = self
            .surfaces
            .refresh_dialog
            .as_ref()
            .map(|dialog| self.refresh_dialog_view(&t, dialog, cx));
        let share_ask = self
            .surfaces
            .share_ask
            .as_ref()
            .map(|ask| self.share_ask_view(&t, ask, cx));
        let clipboard_import = self
            .surfaces
            .clipboard_import
            .as_ref()
            .map(|dialog| self.clipboard_import_view(&t, dialog, cx));
        let list_import = self
            .surfaces
            .list_import
            .as_ref()
            .map(|dialog| self.list_import_view(&t, dialog, cx));
        let unfinished_export = self
            .surfaces
            .unfinished_export
            .as_ref()
            .map(|dialog| self.unfinished_export_view(&t, dialog, cx));
        let unfinished_import = self
            .surfaces
            .unfinished_import
            .as_ref()
            .map(|dialog| self.unfinished_import_view(&t, dialog, cx));
        let settings_dialog = self
            .surfaces
            .settings_dialog
            .as_ref()
            .map(|dialog| self.settings_dialog_view(&t, dialog, cx));
        let exit_dialog = self
            .exit_left
            .map(|left| self.exit_dialog_view(&t, left, cx));
        let toast = self
            .toast
            .as_ref()
            .map(|toast| self.toast_view(&t, toast));
        let context_menu = self.context_menu.as_ref().map(|_| {
            self.context_menu_view(&t, window, cx, window_size.width, window_size.height)
        });
        let search_popup = self.search_open.then(|| self.search_popup_view(&t, cx));
        let search_tip = if self.search_open {
            self.hover_tip
                .as_ref()
                .map(|tip| tooltip_overlay(tip, &t, window_size.width))
        } else {
            None
        };
        let sidebar_tip = self
            .sidebar_tip
            .as_ref()
            .map(|tip| tooltip_overlay(tip, &t, window_size.width));
        v_flex()
            .relative()
            .size_full()
            .text_color(t.text_primary)
            .text_size(rems(0.8125))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.search_open {
                    this.close_search(window, cx);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if event.keystroke.key == "escape" && this.context_menu.is_some() {
                    this.context_menu = None;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if event.keystroke.key == "escape"
                    && (this.speed_menu_open || this.schedule_popover_open)
                {
                    this.speed_menu_open = false;
                    this.schedule_popover_open = false;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                // Options → General → the shortcut box: the next combination is
                // the shortcut. Every key is taken here while it waits, so it
                // can't also delete a row or tick a switch.
                if this.recording_hotkey {
                    let keys = &event.keystroke;
                    let ctrl = keys.modifiers.control;
                    let alt = keys.modifiers.alt;
                    let shift = keys.modifiers.shift;
                    let cmd = keys.modifiers.platform;
                    let key = keys.key.as_str();
                    cx.stop_propagation();
                    if !(ctrl || alt || shift || cmd) {
                        match key {
                            "escape" => this.recording_hotkey = false,
                            "backspace" | "delete" => {
                                this.settings.show_hide_hotkey.clear();
                                this.recording_hotkey = false;
                                this.persist_settings();
                            }
                            _ => {}
                        }
                        cx.notify();
                        return;
                    }
                    let Some(code) = mdm_core::hotkey::KeyCode::from_keystroke(key) else {
                        return;
                    };
                    let shortcut = mdm_core::hotkey::Shortcut {
                        ctrl,
                        alt,
                        shift,
                        cmd,
                        key: code,
                    };
                    if shortcut.is_allowed() {
                        this.settings.show_hide_hotkey = shortcut.canonical();
                        this.recording_hotkey = false;
                        this.persist_settings();
                        cx.notify();
                    }
                    return;
                }
                let key = event.keystroke.key.as_str();
                let with_cmd =
                    event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if key == "f" && with_cmd && matches!(&this.route, Route::Settings(_)) {
                    let focus = this.section_search.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }))
            // A click anywhere but the shortcut box stops the recording; the
            // box's own click comes after this (mouse up) and starts it again.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    if this.recording_hotkey {
                        this.recording_hotkey = false;
                        cx.notify();
                    }
                }),
            )
            // Files dropped on the window (#2684): shortcuts, lists, torrents,
            // links.
            .on_drop(cx.listener(
                |this, paths: &ExternalPaths, window, cx| {
                    this.drop_paths(paths.clone(), window, cx);
                },
            ))
            // Thunder's frame: the sidebar runs the full height of the window
            // (its top carries the traffic lights) and the content sits beside it.
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .child(self.sidebar(&t, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(t.canvas)
                            .child(self.content(&t, window, cx)),
                    ),
            )
            .when_some(sidebar_tip, |this, tip| this.child(tip))
            .when_some(search_popup, |this, popup| this.child(popup))
            .when_some(search_tip, |this, tip| this.child(tip))
            .when_some(toast, |this, toast| this.child(toast))
            .when_some(checksum_dialog, |this, dialog| this.child(dialog))
            .when_some(settings_dialog, |this, dialog| this.child(dialog))
            .when_some(confirm_dialog, |this, dialog| this.child(dialog))
            .when_some(connections_dialog, |this, dialog| {
                this.child(dialog)
            })
            .when_some(request_dialog, |this, dialog| this.child(dialog))
            .when_some(exit_dialog, |this, dialog| this.child(dialog))
            .when_some(refresh_dialog, |this, dialog| this.child(dialog))
            .when_some(clipboard_import, |this, dialog| this.child(dialog))
            .when_some(list_import, |this, dialog| this.child(dialog))
            .when_some(unfinished_export, |this, dialog| this.child(dialog))
            .when_some(unfinished_import, |this, dialog| this.child(dialog))
            .when_some(share_ask, |this, dialog| this.child(dialog))
            .when_some(context_menu, |this, menu| this.child(menu))
    }
}

/// Which torrent box a typed number belongs to.
#[derive(Clone, Copy)]
enum TorrentField {
    Ratio,
    Minutes,
    Seeds,
    Port,
    Upload,
}

/// Where the window starts. The screenshot harness (PLAN.md §7) and quick
/// hands-on checks pick a route with `MDM_START_ROUTE=settings:connection`
/// and a mode with `MDM_DARK=1`; a normal launch starts on the downloads.
fn start_route() -> Route {
    // Simplified settings open in their own window; the env harness route is
    // for the transitional advanced pages in the main content area only.
    if mdm_core::settings::load().map(|s| s.simple_settings).unwrap_or(true) {
        return Route::Downloads(View::Unfinished);
    }
    let Ok(value) = std::env::var("MDM_START_ROUTE") else {
        return Route::Downloads(View::Unfinished);
    };
    let Some((page, name)) = value.split_once(':') else {
        return Route::Downloads(View::Unfinished);
    };
    if page != "settings" {
        return Route::Downloads(View::Unfinished);
    }
    Section::ALL
        .into_iter()
        .find(|s| format!("{s:?}").eq_ignore_ascii_case(name))
        .map(Route::Settings)
        .unwrap_or(Route::Downloads(View::Unfinished))
}

/// What a row menu can do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuAction {
    Start,
    Pause,
    /// 还原任务: take a row out of the software recycle bin.
    Restore,
    /// 删除任务 in the recycle bin: remove the row and optionally its files.
    DeleteForever,
    Open,
    Reveal,
    CopyLink,
    Redownload,
    /// Verify checksum...
    VerifyChecksum,
    /// Number of connections... (#2687): a file download's own number, applied
    /// at once while it runs.
    Connections,
    /// Connection... (#1778, #2429): one download's own User-Agent, headers,
    /// connections, proxy and mirrors, edited in its Connection settings window.
    RequestSettings,
    /// Refresh download address (#1744): wait for a fresh address from the
    /// browser or the clipboard, check it is the same file, and go on.
    RefreshAddress,
    /// Tasks → Export → To clipboard (#2913): every download's address, one
    /// per line.
    CopyAllAddresses,
    /// Tasks → Import → From clipboard (#2913): links or `.ef2` blocks copied
    /// into the clipboard, shown to check before adding.
    ImportClipboard,
    /// Tasks → Export → Download list backup... (#3051): the list, its
    /// categories and the settings to one file.
    ExportListBackup,
    /// Tasks → Import → Download list backup... (#3051): a backup file read
    /// into the list, shown before anything is added.
    ImportListBackup,
    /// Preview (#2541, #3124): plays a running stream's part so far, or a
    /// torrent's playable file, with the system's player.
    Preview,
    /// Export unfinished download... (#2698, #3117): a stopped download's
    /// data so far, to go on with it on another computer.
    ExportUnfinished,
    /// Import unfinished download... (#2698, #3117): a package written into
    /// a folder here and added to the list stopped.
    ImportUnfinished,
    /// Torrent → Save .torrent file as... (#2813): the `.torrent` MDM keeps for
    /// this torrent written where the user chooses.
    SaveTorrent,
    /// Torrent → Share limits... (#2738): its own share limits and what happens
    /// once one is reached.
    ShareLimits,
    /// Delete Missing (#2586): finished downloads whose files are gone leave
    /// the list; nothing on disk is deleted.
    DeleteMissing,
    Trash,
    Remove,
    /// 任务详情: open the right-hand properties panel on 属性详情.
    TaskDetails,
}

/// One entry of the custom Thunder-style row menu; `None` is a separator.
#[derive(Clone)]
pub(crate) struct RowMenuEntry {
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) action: MenuAction,
}

/// The live rubber-band selection over the download list. `origin` is where
/// the left button went down; `dragging` turns true only after the pointer
/// moves past the click threshold, so an ordinary click still reaches the row.
#[derive(Clone, Copy)]
pub(crate) struct MarqueeState {
    pub(crate) origin: Point<Pixels>,
    pub(crate) current: Point<Pixels>,
    pub(crate) dragging: bool,
    pub(crate) add: bool,
}

#[derive(Clone)]
pub(crate) struct RowMenuState {
    pub(crate) targets: Vec<u64>,
    pub(crate) position: Point<Pixels>,
    pub(crate) entries: Vec<Option<RowMenuEntry>>,
}

/// What the sidebar's category menu can do (the original's Categories
/// right-click: Browse, Properties, Add category, Delete).
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // category menus return with the category filter in a later pass
pub(crate) enum CategoryAction {
    Browse,
    Properties,
    Add,
    Delete,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The list comes back from the last run: what was moving is paused now.
        let mut tasks = mdm_core::store::load().unwrap_or_else(|why| {
            eprintln!("the download list could not be read: {why}");
            Vec::new()
        });
        let startup_notice = mdm_core::store::take_trouble().map(|trouble| trouble.said());
        let has_startup_notice = startup_notice.is_some();
        // Before the engine starts (and restores librqbit's saved session),
        // drop saved torrents whose rows are gone: a Delete while the engine
        // was idle used to leave them behind, and they could start again or
        // hijack the next Add of the same hash (#2800 regression).
        let keep_torrents: std::collections::HashSet<String> = tasks
            .iter()
            .filter_map(|task| task.torrent_hash.as_ref())
            .map(|hash| hash.to_ascii_lowercase())
            .collect();
        mdm_core::torrent::prune_saved_session(&keep_torrents);
        // A video job lives only in the engine while the app runs. After a
        // process restart there is no job to poll, so mark it stopped. On a
        // window reopen the process-wide hub is still running: leave those
        // rows alone and let the next tick read their real progress.
        let engines = crate::engine::engine();
        let video_live = |id: u64| {
            engines
                .video
                .as_ref()
                .is_some_and(|hub| hub.progress(id).is_some())
        };
        let gallery_live = |id: u64| {
            engines
                .gallery
                .as_ref()
                .is_some_and(|hub| hub.progress(id).is_some())
        };
        for task in &mut tasks {
            let group_live = task
                .video_files
                .iter()
                .filter_map(|part| part.hub_id)
                .any(video_live);
            if task.video_id.is_some_and(video_live)
                || group_live
                || task.gallery_id.is_some_and(gallery_live)
            {
                continue;
            }
            if task.video_id.is_some() && task.status.is_active() {
                task.status = Status::Paused;
                task.rate = 0;
                task.error = Some(tr("Choose the quality again after a restart").into());
            }
            if task.is_video_group() && task.status.is_active() {
                task.status = Status::Paused;
                task.rate = 0;
                task.error = Some(tr("Choose the quality again after a restart").into());
            }
            if task.gallery_id.is_some() && task.status.is_active() {
                task.status = Status::Paused;
                task.rate = 0;
                task.error = Some(tr("Start the gallery again after a restart").into());
            }
        }
        // Nothing is selected at start-up: the list opens with no row marked,
        // and the properties strip under it stays out of the way until one is.
        let selection = Selection::default();
        let next_id = tasks.iter().map(|t| t.id).max().unwrap_or(0);
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tc("extension", "Search downloads"))
        });
        // Typing has to re-run the filter, so the field's changes wake the shell.
        let subscription = cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );
        // A route can be picked from the environment for screenshots; the
        // same trick starts the settings search with a term already in it.
        let initial_query = std::env::var("MDM_SETTINGS_QUERY").unwrap_or_default();
        let section_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Search..."))
                .clean_on_escape()
                .default_value(initial_query.clone())
        });
        let section_search_subscription = cx.subscribe_in(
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
        mdm_core::settings::share_helpers(&settings);
        let agent_shown = if settings.user_agent.trim().is_empty() {
            mdm_engine::agent::automatic()
        } else {
            settings.user_agent.clone()
        };
        let user_agent_input = cx.new(|cx| {
            InputState::new(window, cx).default_value(agent_shown)
        });
        let _user_agent_subscription = cx.subscribe_in(
            &user_agent_input,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                // With the switch off the box is disabled and shows the
                // automatic agent; a change is then only ours, not a choice.
                if matches!(event, InputEvent::Change) && !this.settings.user_agent.trim().is_empty()
                {
                    this.settings.user_agent = state.read(cx).value().to_string();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let proxy_url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://127.0.0.1:8080")
                .default_value(settings.proxy.url.clone())
        });
        let proxy_user = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Username (optional)"))
                .default_value(settings.proxy.user.clone())
        });
        let proxy_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Password (optional)"))
                .default_value(settings.proxy.password.clone())
        });
        let proxy_script = cx.new(|cx| {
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
            proxy_subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.set_proxy_field(field, state.read(cx).value().to_string(), cx);
                    }
                },
            ));
        }
        let remote_port = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.remote_port.to_string())
        });
        let remote_listen = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Every local network address"))
                .default_value(settings.remote_listen.clone())
        });
        let mut remote_subscriptions = Vec::new();
        for (is_port, input) in [(true, &remote_port), (false, &remote_listen)] {
            remote_subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, _window, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let value = state.read(cx).value().trim().to_string();
                    if is_port {
                        if let Ok(port) = value.parse::<u16>()
                            && port > 0
                        {
                            this.settings.remote_port = port;
                            this.persist_settings();
                        }
                    } else {
                        this.settings.remote_listen = value;
                        this.persist_settings();
                    }
                },
            ));
        }
        let aria2_port = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.aria2_port.to_string())
        });
        let aria2_token = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("A secret of at least 16 characters"))
                .default_value(settings.aria2_token.clone())
        });
        let mut aria2_subscriptions = Vec::new();
        for (is_port, input) in [(true, &aria2_port), (false, &aria2_token)] {
            aria2_subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, _window, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let value = state.read(cx).value().trim().to_string();
                    if is_port {
                        if let Ok(port) = value.parse::<u16>()
                            && port > 0
                        {
                            this.settings.aria2_port = port;
                            this.persist_settings();
                        }
                    } else {
                        this.settings.aria2_token = value;
                        this.persist_settings();
                    }
                },
            ));
        }
        let sendto_address = cx.new(|cx| {
            InputState::new(window, cx).placeholder("192.168.1.20  or  https://192.168.1.20:8463")
        });
        let sendto_code = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Pairing code")));
        let sendto_device = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("A paired device's name or id"))
        });
        let sendto_link = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://example.com/file")
        });
        let torrent_blocklist = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://example.org/blocklist.gz")
                .default_value(settings.torrent_blocklist.clone())
        });
        let torrent_blocklist_subscription = cx.subscribe_in(
            &torrent_blocklist,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.torrent_blocklist = state.read(cx).value().trim().to_owned();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let torrent_port = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.torrent_port.to_string())
        });
        let torrent_upload = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.torrent_upload_kb.to_string())
        });
        let torrent_ratio = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(format!("{:.2}", f64::from(settings.torrent_stop_ratio) / 100.0))
        });
        let torrent_minutes = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.torrent_stop_minutes.to_string())
        });
        let torrent_seeds = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.torrent_stop_seeds.to_string())
        });
        let mut torrent_limit_subscriptions = Vec::new();
        for (field, input) in [
            (TorrentField::Ratio, &torrent_ratio),
            (TorrentField::Minutes, &torrent_minutes),
            (TorrentField::Seeds, &torrent_seeds),
            (TorrentField::Port, &torrent_port),
            (TorrentField::Upload, &torrent_upload),
        ] {
            torrent_limit_subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, _window, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let value = state.read(cx).value().trim().to_owned();
                    match field {
                        TorrentField::Ratio => {
                            if let Some(hundredths) = ratio_hundredths(&value) {
                                this.settings.torrent_stop_ratio = hundredths;
                                this.persist_settings();
                            }
                        }
                        TorrentField::Minutes => {
                            if let Ok(minutes) = value.parse::<u32>() {
                                this.settings.torrent_stop_minutes = minutes.clamp(1, 100_800);
                                this.persist_settings();
                            }
                        }
                        TorrentField::Seeds => {
                            if let Ok(seeds) = value.parse::<u32>() {
                                this.settings.torrent_stop_seeds = seeds.clamp(1, 10_000);
                                this.persist_settings();
                            }
                        }
                        TorrentField::Port => {
                            if let Ok(port) = value.parse::<u16>() {
                                this.settings.torrent_port = port;
                                this.persist_settings();
                            }
                        }
                        TorrentField::Upload => {
                            if let Ok(kb) = value.parse::<u32>() {
                                this.settings.torrent_upload_kb = kb.clamp(1, 1_000_000);
                                this.persist_settings();
                            }
                        }
                    }
                },
            ));
        }
        let torrent_watch_dir = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("None"))
                .default_value(settings.torrent_watch_dir.clone())
        });
        let torrent_watch_dir_subscription = cx.subscribe_in(
            &torrent_watch_dir,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.torrent_watch_dir =
                        state.read(cx).value().trim().to_owned();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let torrent_trackers = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("udp://tracker.example.org:6969/announce, one per line")
                .default_value(settings.torrent_extra_trackers.join("\n"))
        });
        let torrent_trackers_subscription = cx.subscribe_in(
            &torrent_trackers,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.torrent_extra_trackers = state
                        .read(cx)
                        .value()
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .map(str::to_owned)
                        .collect();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let seven_zip_path = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("7z")
                .default_value(settings.seven_zip_path.clone())
        });
        let seven_zip_subscription = cx.subscribe_in(
            &seven_zip_path,
            window,
            |this: &mut Self, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let typed = state.read(cx).value().trim().to_owned();
                    this.settings.seven_zip_path = typed.clone();
                    this.persist_settings();
                    // #2895: a program typed in answers for itself — run with
                    // nothing to do it lists its commands, and only 7-Zip's
                    // command line has the one extraction uses. Off the UI
                    // thread: a program that hangs is ended after a minute.
                    let path = std::path::PathBuf::from(&typed);
                    if !typed.is_empty()
                        && path.is_file()
                        && this.seven_zip_checked.as_deref() != Some(typed.as_str())
                    {
                        this.seven_zip_checked = Some(typed.clone());
                        cx.spawn_in(window, async move |this, cx| {
                            let answers = cx
                                .background_executor()
                                .spawn(async move { mdm_core::extract::answers_as_7zip(&path) })
                                .await;
                            let _ = this.update_in(cx, |this, _window, cx| {
                                this.seven_zip_fault = if answers {
                                    String::new()
                                } else {
                                    tr("That isn't 7-Zip's command line program (7z.exe).")
                                        .to_owned()
                                };
                                cx.notify();
                            });
                        })
                        .detach();
                    } else if typed.is_empty() || !path.is_file() {
                        // A path that isn't a program is nothing to judge yet.
                        this.seven_zip_checked = None;
                        this.seven_zip_fault.clear();
                    }
                    cx.notify();
                }
            },
        );
        let archive_passwords = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&settings.archive_passwords, window, cx);
            state
        });
        let archive_passwords_subscription = cx.subscribe_in(
            &archive_passwords,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.archive_passwords = state.read(cx).value().to_string();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let auto_types = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&settings.auto_types, window, cx);
            state
        });
        let auto_types_subscription = cx.subscribe_in(
            &auto_types,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.auto_types = state.read(cx).value().to_string();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let excluded_sites = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&settings.excluded_sites, window, cx);
            state
        });
        let excluded_sites_subscription = cx.subscribe_in(
            &excluded_sites,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.excluded_sites = state.read(cx).value().to_string();
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let capture_min_kb_input = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.capture_min_kb.to_string())
        });
        let capture_min_kb_subscription = cx.subscribe_in(
            &capture_min_kb_input,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.capture_min_kb =
                        state.read(cx).value().trim().parse().unwrap_or(0);
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let save_to_dir = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.save_to.display().to_string())
        });
        let save_to_dir_subscription = cx.subscribe_in(
            &save_to_dir,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    let key = this.save_category.clone();
                    settings::set_save_category_folder(&mut this.settings, &key, &value);
                    this.persist_settings();
                    cx.notify();
                }
            },
        );
        let save_cat_name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings::save_category_label(&settings, "general"))
        });
        let save_cat_name_subscription = cx.subscribe_in(
            &save_cat_name,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    let key = this.save_category.clone();
                    if value != settings::save_category_label(&this.settings, &key) {
                        this.save_category =
                            settings::rename_save_category(&mut this.settings, &key, &value);
                        this.persist_settings();
                        cx.notify();
                    }
                }
            },
        );
        let save_cat_types = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings::category_types_text(&settings, "general"))
        });
        let save_cat_types_subscription = cx.subscribe_in(
            &save_cat_types,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    let key = this.save_category.clone();
                    if value != settings::category_types_text(&this.settings, &key) {
                        settings::set_save_category_types(&mut this.settings, &key, &value);
                        this.persist_settings();
                        cx.notify();
                    }
                }
            },
        );
        let save_cat_sites = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings::category_sites_text(&settings, "general"))
        });
        let save_cat_sites_subscription = cx.subscribe_in(
            &save_cat_sites,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    let key = this.save_category.clone();
                    if value != settings::category_sites_text(&this.settings, &key) {
                        settings::set_save_category_sites(&mut this.settings, &key, &value);
                        this.persist_settings();
                        cx.notify();
                    }
                }
            },
        );
        let login_site = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("example.com or *.example.com/path"))
        });
        let login_user = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Username")));
        let login_password = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Password or access token")));
        let video_cookie_profile = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Profile (optional):"))
                .default_value(settings.video_cookies_profile.clone())
        });
        let video_cookie_file = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Choose the cookie file"))
                .default_value(settings.video_cookies_file.clone())
        });
        let mut video_cookie_subscriptions = Vec::new();
        for (is_profile, input) in [
            (true, &video_cookie_profile),
            (false, &video_cookie_file),
        ] {
            video_cookie_subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, state, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = state.read(cx).value().to_string();
                        if is_profile {
                            this.settings.video_cookies_profile = value;
                        } else {
                            this.settings.video_cookies_file = value;
                        }
                        this.persist_settings();
                        cx.notify();
                    }
                },
            ));
        }
        let debrid_secret = cx.new(|cx| InputState::new(window, cx).placeholder(tr("API key, or user:password")));
        let debrid_user = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Account name (optional)")));
        let mut debrid = mdm_core::debrid::DebridHub::new();
        debrid.set_accounts(&settings.debrid_accounts, &settings.proxy);
        let site_inputs = settings
            .site_rules
            .iter()
            .enumerate()
            .map(|(at, rule)| {
                let connections = settings
                    .conn_exceptions
                    .iter()
                    .find(|(site, _)| *site == rule.site)
                    .map_or(0, |(_, n)| *n);
                SiteRuleInputs::new(rule, connections, at, window, cx)
            })
            .collect();
        // A saved choice from the sidebar's theme button (or a forced
        // `MDM_DARK`) pins the appearance across restarts; without one the
        // window follows the system.
        let (dark, dark_pinned) = theme::start_dark(window, settings.dark_mode);
        let schedule_time = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("23:00")
                .default_value("23:00")
        });
        let schedule_time_subscription = cx.subscribe_in(
            &schedule_time,
            window,
            |this: &mut Self, _state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.apply_schedule_input(window, cx);
                }
            },
        );
        let minimize_to_tray = cx.observe_window_visibility(
            window,
            |this, visibility, window, _cx| {
                if visibility.is_visible()
                    || !this.settings.minimize_to_tray
                    || crate::is_main_window_hidden()
                {
                    return;
                }
                #[cfg(target_os = "macos")]
                if crate::macos_window::is_minimized(window) {
                    // Order it out while minimized: the shell stays alive in
                    // the menu bar and show_main_window deminiaturizes it.
                    crate::close_main_window_to_tray(window);
                }
            },
        );
        // The traffic light with "Keep running when closing the window" on:
        // order the window out instead of closing it, so the shell keeps its
        // clipboard watch and downloads while hidden in the menu bar.
        window.on_window_should_close(cx, |window, _cx| {
            let close_to_tray = mdm_core::settings::load()
                .map(|s| s.close_to_tray)
                .unwrap_or(true);
            if close_to_tray {
                crate::close_main_window_to_tray(window);
                false
            } else {
                true
            }
        });
        let mut shell = Self {
            route: start_route(),
            dark,
            dark_pinned,
            // The system's look, applied as it changes (#2529): while the
            // person has not picked a mode, AppKit's or the desktop's change
            // of Dark Mode repaints in the frame that reports it.
            _appearance: {
                let this = cx.entity().downgrade();
                window.observe_window_appearance(move |window, cx| {
                    let dark = theme::appearance_dark(window.appearance());
                    this.update(cx, |this, cx| {
                        if this.dark_pinned || this.dark == dark {
                            return;
                        }
                        this.dark = dark;
                        theme::apply(cx, dark);
                        cx.notify();
                    })
                    .ok();
                })
            },
            _minimize_to_tray: minimize_to_tray,
            focus: cx.focus_handle(),
            runner: crate::engine::engine().runner.clone(),
            jobs: crate::engine::engine().jobs.clone(),
            next_id,
            held_popups: Vec::new(),
            previews: Vec::new(),
            all_done_pending: false,
            queue_active: false,
            exit_when: mdm_core::exitwhen::ExitWhen::new(),
            exit_left: None,
            exit_focus: cx.focus_handle(),
            extracts_running: 0,
            surfaces: OverlayState {
                pending_add_url: None,
                pending_add_context: None,
                add: None,
                video_or_playlist: None,
                duplicate: None,
                _add_subscription: None,
                _add_filename_subscription: None,
                _add_dir_subscription: None,
                _add_query_subscription: None,
                checksum_dialog: None,
                connections_dialog: None,
                request_dialog: None,
                refresh_dialog: None,
                share_ask: None,
                clipboard_import: None,
                list_import: None,
                unfinished_export: None,
                unfinished_import: None,
                pending_add_queue: std::collections::VecDeque::new(),
                confirm_dialog: None,
                settings_dialog: None,
            },
            save_category: "general".to_owned(),
            simple_tab: settings::SimpleTab::General,
            simple_scroll: ScrollHandle::default(),
            save_to_dir,
            _save_to_dir_subscription: save_to_dir_subscription,
            save_cat_name_input: save_cat_name,
            _save_cat_name_subscription: save_cat_name_subscription,
            save_cat_types_input: save_cat_types,
            _save_cat_types_subscription: save_cat_types_subscription,
            save_cat_sites_input: save_cat_sites,
            _save_cat_sites_subscription: save_cat_sites_subscription,
            general_note: String::new(),
            search,
            search_open: false,
            search_tab: search::SearchTab::default(),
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
            user_agent_input,
            _user_agent_subscription,
            site_inputs,
            login_site,
            login_user,
            login_password,
            video_cookie_profile,
            video_cookie_file,
            _video_cookie_subscriptions: video_cookie_subscriptions,
            debrid_service: 0,
            debrid_secret,
            debrid_user,
            debrid_note: String::new(),
            debrid_signin: None,
            debrid,
            remote_status: tr("Off: nothing on the network can reach MDM.").to_string(),
            remote_port,
            remote_listen,
            _remote_subscriptions: remote_subscriptions,
            remote_urls: Vec::new(),
            remote_fingerprint: None,
            remote_devices: Vec::new(),
            pair_code: None,
            pair_note: String::new(),
            send_jobs: Vec::new(),
            send_after: Vec::new(),
            cli_pairing: None,
            cli_paired: None,
            sendto_address,
            sendto_code,
            sendto_device,
            sendto_link,
            torrent_trackers,
            _torrent_trackers_subscription: torrent_trackers_subscription,
            torrent_watch_dir,
            _torrent_watch_dir_subscription: torrent_watch_dir_subscription,
            torrent_watch: Default::default(),
            watch_probes: Vec::new(),
            start_check_started: false,
            torrent_ratio,
            torrent_blocklist,
            torrent_port,
            torrent_upload,
            torrent_note: String::new(),
            torrent_minutes,
            torrent_seeds,
            _torrent_limit_subscriptions: {
                let mut subs = torrent_limit_subscriptions;
                subs.push(torrent_blocklist_subscription);
                subs
            },
            seven_zip_path,
            _seven_zip_subscription: seven_zip_subscription,
            seven_zip_fault: String::new(),
            seven_zip_checked: None,
            archive_passwords,
            _archive_passwords_subscription: archive_passwords_subscription,
            auto_types,
            _auto_types_subscription: auto_types_subscription,
            excluded_sites,
            _excluded_sites_subscription: excluded_sites_subscription,
            capture_min_kb_input,
            _capture_min_kb_subscription: capture_min_kb_subscription,
            aria2_removed: std::collections::VecDeque::new(),
            aria2_failed: std::collections::VecDeque::new(),
            aria2_pending: Vec::new(),
            aria2_hidden: std::collections::HashSet::new(),
            aria2_port,
            aria2_token,
            _aria2_subscriptions: aria2_subscriptions,
            video: crate::engine::engine().video.clone(),
            gallery: crate::engine::engine().gallery.clone(),
            torrent: crate::engine::engine().torrent.clone(),
            torrent_details: downloads::TorrentDetails::default(),
            video_lookup: None,
            video_state: String::new(),
            video_install: false,
            video_runtime_missing: false,
            video_outdated: false,
            video_list: None,
            browser_lookup: None,
            link_batches: std::collections::HashMap::new(),
            helper_busy: None,
            helper_checking: None,
            helper_error: None,
            host_registered: query_host_status(),
            extension_browsers: mdm_core::extension_seen::browsers(),
            extension_poll: 0,
            recording_hotkey: false,
            hotkey_focus: cx.focus_handle(),
            clipboard_seen: None,
            clipboard_poll: 0,
            hotkey_taken_seen: false,
            stats: mdm_core::stats::Record::default(),
            stats_error: None,
            stats_note: None,
            stats_period: mdm_core::stats::Period::Month,
            stats_tab: 0,
            stats_reset_ask: false,
            settings,
            sort: SortKey::Added,
            descending: true,
            sort_menu_open: false,
            sort_button_bounds: controls::anchor_bounds(),
            plus_menu_open: false,
            plus_button_bounds: controls::anchor_bounds(),
            done_filter: DoneFilter::All,
            done_filter_open: false,
            done_filter_button_bounds: controls::anchor_bounds(),
            speed_menu_open: false,
            speed_button_bounds: controls::anchor_bounds(),
            schedule_popover_open: false,
            schedule_button_bounds: controls::anchor_bounds(),
            schedule_time,
            _schedule_time_subscription: schedule_time_subscription,
            schedule_error: None,
            schedule_remaining: None,
            hover_tip: None,
            sidebar_tip: None,
            toast: startup_notice.map(|text| ToastState {
                text,
                kind: ToastKind::Failure,
                seq: 1,
            }),
            toast_seq: if has_startup_notice { 1 } else { 0 },
            hover_row: None,
            detail_panel: None,
            row_menu: None,
            context_menu: None,
            bounds_dirty: false,
            bounds_saved: std::time::Instant::now(),
            tasks,
            list_scroll: UniformListScrollHandle::new(),
            list_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            marquee: None,
            active_since: std::collections::HashMap::new(),
            selection,
        };

        // The kit's components paint from its own theme: the mode this window
        // opens in (the system's, or the forced one) goes in before the first
        // frame, so nothing flashes the library's greys (#2529).
        theme::apply(cx, shell.dark);

        // The session loads librqbit's saved torrents itself; bridge each
        // restored row to its torrent so its progress keeps updating.
        if let Some(hub) = &shell.torrent {
            for task in &mut shell.tasks {
                let Some(hash) = task.torrent_hash.clone() else {
                    continue;
                };
                // A reopened window finds the job already in the process
                // session. Re-bridging would add a second job and leave the
                // old progress unpolled.
                if task.torrent_id.and_then(|id| hub.progress(id)).is_none() {
                    let job = if hub.has(&hash) {
                        hub.restore(
                            hash.clone(),
                            task.name.clone(),
                            task.status == Status::Paused,
                            task.dir.clone(),
                        )
                    } else {
                        // Finished and not shared, or stopped, and the saved
                        // session doesn't hold it (#2800): the row still gets
                        // a job, whose details come from the kept .torrent
                        // and piece map, and whose Resume adds it again.
                        hub.restore_kept(
                            hash.clone(),
                            task.name.clone(),
                            task.status == Status::Done,
                            task.dir.clone(),
                            task.torrent_files.clone(),
                            task.torrent_priorities.clone(),
                        )
                    };
                    task.torrent_id = Some(job);
                }
                if let Some(job) = task.torrent_id {
                    // The files' choice and priorities are the session's for
                    // this run (#2738, #2800): hand last run's back before a
                    // piece is asked for, or before Resume adds it again.
                    hub.set_files(job, task.torrent_files.clone());
                    if !task.torrent_priorities.is_empty() {
                        hub.set_priorities(job, task.torrent_priorities.clone());
                    }
                    // Its own share limits (#2738) outlive a restart too.
                    hub.set_share_limits(job, task.torrent_share);
                }
                if hub.has(&hash) {
                    task.error = None;
                } else if task.status == Status::Running
                    || task.status == Status::Connecting
                    || task.status == Status::Queued
                {
                    task.status = Status::Paused;
                    task.rate = 0;
                }
            }
            // Also clear any orphan from the live session (window reopen).
            hub.retain_torrents(&keep_torrents);
        }

        let _bounds = cx.observe_window_bounds(window, |this, window, cx| {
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

        if has_startup_notice {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(6000))
                    .await;
                let _ = this.update(cx, |shell, cx| {
                    if shell.toast.as_ref().is_some_and(|toast| toast.seq == 1) {
                        shell.toast = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }

        // The rows the engine drives are refreshed on this loop; nothing else
        // wakes the window while a download runs.
        cx.spawn(async move |this, cx| {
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
                        // The CLI, MCP, paired devices and automation programs
                        // all arrive on the same channel.
                        shell.take_commands(window, cx);
                        shell.take_tray_actions(window, cx);
                        shell.open_pending_add(window, cx);
                        shell.poll_remote(cx);
                        if !shell.start_check_started {
                            shell.start_check_started = true;
                            shell.start_start_check(window, cx);
                        }
                        shell.take_video_events(window, cx);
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
                            if matches!(&shell.route, Route::Settings(_)) {
                                let seen = mdm_core::extension_seen::browsers();
                                if seen != shell.extension_browsers {
                                    shell.extension_browsers = seen;
                                    cx.notify();
                                }
                            }
                        }
                        shell.poll_videos(window, cx);
                        shell.poll_galleries(window, cx);
                        shell.poll_torrent_probe(window, cx);
                        shell.poll_gallery_probe(window, cx);
                        shell.watch_tick(window, cx);
                        shell.poll_aria2(cx);
                        shell.poll_torrents(window, cx);
                        // Options → Torrent settings: with nothing running, the
                        // engine lets go of its DHT and its listening port.
                        if let Some(hub) = &shell.torrent {
                            hub.stop_if_idle();
                        }
                        shell.poll_debrid(cx);
                        shell.poll_sends();
                        shell.poll_jobs(window, cx);
                        shell.poll_refresh_dialog(window, cx);
                        // A download that failed for a reason that may pass
                        // starts again by itself when its wait is over (#2694).
                        shell.retry_due(cx);
                        shell.flush_held_popups(window, cx);
                        shell.tick_durations();
                        shell.publish_snapshot();
                        shell.tick_schedule(cx);
                        shell.update_queue_sounds();
                        shell.exit_if_all_done(window, cx);
                        // Options → General: a link copied to the clipboard is
                        // offered for download, about once a second. Only a
                        // changed text is looked at.
                        shell.clipboard_poll += 1;
                        if shell.clipboard_poll >= 8 {
                            shell.clipboard_poll = 0;
                            let refresh_open = shell.surfaces.refresh_dialog.is_some();
                            if shell.settings.clipboard_autostart || refresh_open {
                                let text = crate::shell::read_clipboard();
                                // While Refresh download address is open, a
                                // copied link that may be the same file starts
                                // checking by itself (#1744).
                                let taken = refresh_open
                                    && shell.refresh_clipboard(text.clone(), cx);
                                if !taken && shell.settings.clipboard_autostart {
                                    shell.take_copied_link(text, window, cx);
                                }
                            }
                            // Options → General's shortcut box: the program
                            // that registers it reports a combination another
                            // one holds, and the page says so.
                            if matches!(shell.route, Route::Settings(Section::General)) {
                                let taken = mdm_core::hotkey::taken();
                                if taken != shell.hotkey_taken_seen {
                                    shell.hotkey_taken_seen = taken;
                                    cx.notify();
                                }
                            }
                        }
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
            shell.start_download(url, checksum, cx);
        }
        // Rows that were waiting when the program closed keep waiting only
        // until there is a slot for them.
        shell.pump(cx);
        // The screenshot harness (PLAN.md §7) opens one of Options → General's
        // dialogs on start: `MDM_SETTINGS_DIALOG=keys|panels|test`.
        match std::env::var("MDM_SETTINGS_DIALOG").as_deref() {
            Ok("keys") => shell.open_keys_dialog(window, cx),
            Ok("panels") => shell.open_panels_dialog(window, cx),
            Ok("test") => shell.open_browser_test(window, cx),
            _ => {}
        }
        shell
    }
    pub(crate) fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        // Simplified settings live in their own Thunder-style window: any
        // request for a settings section opens/focuses that window on the big
        // tab holding the section instead of changing the main window's route.
        if let Route::Settings(section) = route {
            if self.settings.simple_settings {
                self.simple_tab = settings::SimpleTab::from_section(section);
                self.simple_scroll = ScrollHandle::default();
                crate::settings_window::open(cx.entity(), cx);
                cx.notify();
                return;
            }
        }
        if matches!(route, Route::Statistics) {
            self.load_stats();
        }
        self.sort_menu_open = false;
        self.done_filter_open = false;
        self.speed_menu_open = false;
        self.schedule_popover_open = false;
        self.row_menu = None;
        self.context_menu = None;
        self.detail_panel = None;
        self.hover_tip = None;
        self.hover_row = None;
        self.route = route;
        self.sync_selection();
        cx.notify();
    }
    /// Keeps the selection inside what the list shows: a filter or a query can
    /// leave it on a row that is no longer there.
    pub(crate) fn sync_selection(&mut self) {
        let visible = self.visible();
        let focus_shown = self
            .selection
            .focus()
            .is_some_and(|id| visible.iter().any(|ix| self.tasks[*ix].id == id));
        if !focus_shown && !self.selection.ids().is_empty() {
            match visible.first() {
                Some(ix) => self.selection.set(self.tasks[*ix].id),
                None => self.selection = Selection::default(),
            }
        }
    }
    /// Short locked access to the process-wide job handles. Never hold the
    /// guard while calling back into the shell.
    pub(crate) fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes the list where the next run finds it. Cheap enough to do on every
    /// change: a few rows of JSON.
    pub(crate) fn persist(&self) {
        // Quitting from the menu or the Dock writes the tray snapshot, so keep
        // it in step with every list change, not only with the periodic tick.
        self.publish_snapshot();
        // A private window's downloads stay in memory unless asked to keep
        // them; their cookies are never written either way.
        let to_save: Vec<Task> = if self.settings.keep_private_downloads {
            self.tasks.clone()
        } else {
            self.tasks
                .iter()
                .filter(|task| !task.private)
                .cloned()
                .collect()
        };
        if let Err(why) = mdm_core::store::save(&to_save) {
            eprintln!("the download list could not be written: {why}");
        }
    }
    /// Give the process-wide menu-bar icon the figures it draws.
    pub(crate) fn publish_snapshot(&self) {
        crate::publish_tray_snapshot(&self.tasks, &self.settings);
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
        if let Some(job) = self.jobs().iter().find(|job| job.id() == id) {
            job.set_limit(limit);
        }
        self.persist();
        cx.notify();
    }
    /// Runs the one-shot scheduled task: a single deadline set from the
    /// bottom-right tool (or the tray menu). The tick keeps the visible
    /// countdown in step and starts every waiting download when it reaches 0.
    pub(crate) fn tick_schedule(&mut self, cx: &mut Context<Self>) {
        let now = chrono::Local::now().timestamp().max(0) as u64;
        let Some(deadline) = self.settings.schedule_at else {
            if self.schedule_remaining.take().is_some() {
                cx.notify();
            }
            return;
        };
        if now >= deadline {
            self.settings.schedule_at = None;
            self.schedule_remaining = None;
            self.schedule_error = None;
            self.persist_settings();
            self.start_all_tasks(cx);
            self.show_toast(tr("Scheduled task started all downloads"), ToastKind::Success, cx);
            cx.notify();
            return;
        }
        let remaining = deadline - now;
        if self.schedule_remaining != Some(remaining) {
            self.schedule_remaining = Some(remaining);
            cx.notify();
        }
    }
    /// Options → Downloads → "Exit MDM when all downloads finish" (#2487).
    /// Looked at once a tick: a download has just finished and nothing is left
    /// — no row bringing bytes in, no archive still being unpacked or tested,
    /// and no scheduled start still to come with something to start — so MDM
    /// exits the way the tray's Exit does. A finished torrent that only shares
    /// doesn't keep it open, and exiting stops its sharing.
    pub(crate) fn exit_if_all_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let armed = self.settings.exit_when_all_done && self.all_done_pending;
        if !armed {
            self.exit_when.cancel();
            if self.exit_left.take().is_some() {
                cx.notify();
            }
            return;
        }
        // Something started again after the finish that raised the flag: that
        // was not the last download after all.
        if !self.jobs().is_empty() || self.tasks.iter().any(Task::is_downloading) {
            self.all_done_pending = false;
            self.exit_when.cancel();
            self.exit_left = None;
            return;
        }
        if self.extracts_running > 0 {
            return;
        }
        let scheduled = self.settings.schedule_at.is_some()
            && self
                .tasks
                .iter()
                .any(|task| !task.trashed && task.status != Status::Done);
        let clear = !self.tasks.iter().any(Task::is_pending) && !scheduled;
        // #2487: ten seconds once nothing runs, with a Cancel that keeps MDM
        // open; "Exit now" skips the rest.
        match self
            .exit_when
            .tick(std::time::Instant::now(), armed, clear)
        {
            mdm_core::exitwhen::ExitStep::Idle => {
                if self.exit_left.take().is_some() {
                    cx.notify();
                }
            }
            mdm_core::exitwhen::ExitStep::Counting(left) => {
                let secs = mdm_core::exitwhen::seconds_left(left);
                if self.exit_left != Some(secs) {
                    let opening = self.exit_left.is_none();
                    self.exit_left = Some(secs);
                    if opening {
                        self.exit_focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }
            mdm_core::exitwhen::ExitStep::Act => {
                self.exit_now(cx);
            }
        }
    }
    /// The exit countdown's "Exit now": MDM exits at once.
    pub(crate) fn exit_now(&mut self, cx: &mut Context<Self>) {
        self.exit_left = None;
        self.exit_when.cancel();
        self.all_done_pending = false;
        self.persist();
        cx.quit();
    }
    /// The exit countdown's "Cancel" (or Escape): MDM stays open until another
    /// download finishes.
    pub(crate) fn cancel_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.exit_left = None;
        self.exit_when.cancel();
        self.all_done_pending = false;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }
    /// Options → Sounds: plays the file chosen for `event`, when it is on.
    pub(crate) fn play_event_sound(&self, event: mdm_core::settings::SoundEvent) {
        if let Some(file) = self.settings.sound(event) {
            play_sound(file);
        }
    }

    /// Options → Sounds' queue events: "Queue processing started" when work
    /// begins, "Queue processing stopped/finished" when nothing is left
    /// downloading, waiting to start or being unpacked. Held queue-only rows
    /// (`manual_queue`) don't count as started.
    pub(crate) fn update_queue_sounds(&mut self) {
        let running = self.extracts_running > 0
            || self.tasks.iter().any(|task| {
                !task.trashed
                    && (task.is_downloading()
                        || (task.status == Status::Queued && !task.manual_queue)
                        || task.retry.is_some())
            });
        if running == self.queue_active {
            return;
        }
        self.queue_active = running;
        self.play_event_sound(if running {
            mdm_core::settings::SoundEvent::QueueStarted
        } else {
            mdm_core::settings::SoundEvent::QueueStopped
        });
    }

    /// Writes the window's place at most every couple of seconds: a drag sends
    /// an event per pixel, and the file is not worth that many writes.
    pub(crate) fn save_bounds_if_dirty(&mut self) {
        if !self.bounds_dirty || self.bounds_saved.elapsed().as_secs() < 2 {
            return;
        }
        self.bounds_dirty = false;
        self.bounds_saved = std::time::Instant::now();
        self.persist_settings();
    }
    pub(crate) fn persist_settings(&self) {
        // yt-dlp reads the proxy from a process-wide setting, not from the
        // Options we give the engine: share it as soon as the UI changes it.
        mdm_core::settings::share_helpers(&self.settings);
        if let Some(hub) = &self.torrent {
            hub.update_settings(&self.settings);
        }
        self.sync_remote();
        mdm_core::aria2::apply(&self.settings);
        if let Err(why) = mdm_core::settings::save(&self.settings) {
            eprintln!("the settings could not be written: {why}");
        }
    }
    /// Take the Debrid sign-in events: show the state, and on success save the
    /// account and refresh the engine's routing.
    pub(crate) fn poll_debrid(&mut self, cx: &mut Context<Self>) {
        use mdm_core::debrid::{Event, SignInState};
        let events = self.debrid.take_events();
        if events.is_empty() {
            return;
        }
        let mut changed = false;
        for event in events {
            match event {
                Event::Started(_) => {}
                Event::State(_, state) => {
                    if let SignInState::Done { user, state, secret } = state.clone() {
                        let id = self.settings.next_debrid_id();
                        let service = mdm_core::debrid::ServiceKind::ALL[self.debrid_service.min(4)];
                        self.settings.debrid_accounts.push(mdm_core::credentials::DebridAccount {
                            id,
                            service,
                            enabled: true,
                            user,
                            state,
                            secret,
                        });
                        self.debrid_note = tr("Account added.").to_string();
                        changed = true;
                    }
                    self.debrid_signin = Some(state);
                }
            }
        }
        if changed {
            self.debrid
                .set_accounts(&self.settings.debrid_accounts, &self.settings.proxy);
            self.persist_settings();
        }
        cx.notify();
    }

    /// A proxy input changed: keep the setting and the file in step.
    pub(crate) fn set_proxy_field(
        &mut self,
        field: ProxyField,
        value: String,
        cx: &mut Context<Self>,
    ) {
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
    /// Show Thunder's top-centre toast for a while, replacing any older one.
    pub(crate) fn show_toast(
        &mut self,
        text: impl Into<String>,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.toast = Some(ToastState {
            text: text.into(),
            kind,
            seq,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(2600))
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.toast.as_ref().is_some_and(|toast| toast.seq == seq) {
                    shell.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn toast_view(&self, _t: &Tokens, toast: &ToastState) -> AnyElement {
        let kind = match toast.kind {
            ToastKind::Success => ModernToastKind::Success,
            ToastKind::Failure => ModernToastKind::Failure,
        };
        div()
            .absolute()
            .top(px(82.))
            .left(px(0.))
            .right(px(0.))
            .flex()
            .justify_center()
            .child(ToastCard::new(toast.text.clone(), kind))
            .into_any_element()
    }

    pub(crate) fn tokens(&self) -> Tokens {
        theme::of(self.dark)
    }
    /// The view the content area is on, when it is the downloads list.
    pub(crate) fn view(&self) -> View {
        match &self.route {
            Route::Downloads(view) => view.clone(),
            _ => View::All,
        }
    }
    /// Indices, into `tasks`, of the rows this view shows.
    pub(crate) fn visible(&self) -> Vec<usize> {
        let view = self.view();
        let done_filter = self.done_filter;
        let is_done = matches!(view, View::Done);
        let mut rows: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| view.matches(task))
            .filter(|(_, task)| !is_done || done_filter.matches(task))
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
                SortKey::Duration => match (a.active_ms, b.active_ms) {
                    (0, 0) => std::cmp::Ordering::Equal,
                    (0, _) => std::cmp::Ordering::Greater,
                    (_, 0) => std::cmp::Ordering::Less,
                    (x, y) if self.descending => y.cmp(&x),
                    (x, y) => x.cmp(&y),
                },
                // An unmeasured average (#2782) sorts to the bottom either
                // way: nothing came in over no time at all.
                SortKey::AverageSpeed => match (a.average_rate(), b.average_rate()) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, _) => std::cmp::Ordering::Greater,
                    (_, None) => std::cmp::Ordering::Less,
                    (Some(x), Some(y)) if self.descending => {
                        y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal)
                    }
                    (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                },
            }
        });
        if self.descending && !matches!(self.sort, SortKey::Duration | SortKey::AverageSpeed) {
            rows.reverse();
        }
        rows
    }
    /// The row ids as the list shows them: the selection keeps its ids by these.
    pub(crate) fn row_ids(&self) -> Vec<u64> {
        self.visible()
            .into_iter()
            .map(|ix| self.tasks[ix].id)
            .collect()
    }
    pub(crate) fn select(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let rows = self.row_ids();
        self.selection.apply(pick, &rows);
        cx.notify();
    }
    /// The task the detail panel describes: the focused row when it is in the
    /// view, else the first row that is.
    /// The row the properties strip describes: the one the selection has
    /// focused, and nothing when no row is marked — the strip is for a download
    /// the user picked, not for whatever happens to be first.
    pub(crate) fn shown(&self) -> Option<&Task> {
        let visible = self.visible();
        let focus = self.selection.focus()?;
        visible
            .iter()
            .find(|ix| self.tasks[**ix].id == focus)
            .map(|ix| &self.tasks[*ix])
    }
    pub(crate) fn total_rate(&self) -> u64 {
        self.tasks
            .iter()
            .filter(|t| !t.trashed && t.status.is_active())
            .map(|t| t.rate)
            .sum()
    }
    /// The list's focus handle, for the window to hand it the keys at startup.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    // `use super::*;` is deliberately avoided: it imports gpui's own `#[test]`
    // macro, which recurses forever when expanded. Name only what we need.
    use super::View;
    use mdm_core::{Category, Status, Task};

    /// A row of a given status; the category comes from the file name the same
    /// way it does in the real list.
    fn row(id: u64, name: &str, status: Status) -> Task {
        let mut task = Task::new(id, name, std::path::PathBuf::from("/tmp"));
        task.status = status;
        task
    }

    fn ids(rows: &[Task], view: View) -> Vec<u64> {
        let mut out = Vec::new();
        for task in rows {
            if view.matches(task) {
                out.push(task.id);
            }
        }
        out
    }

    #[test]
    fn views_filter_by_status_and_category() {
        let rows = [
            row(1, "clip.mp4", Status::Done),
            row(2, "song.mp3", Status::Running),
            row(3, "paper.pdf", Status::Failed),
        ];
        assert_eq!(ids(&rows, View::All), vec![1, 2, 3]);
        assert_eq!(
            ids(&rows, View::Unfinished),
            vec![2, 3],
            "done rows stay out"
        );
        assert_eq!(ids(&rows, View::Done), vec![1]);
        assert_eq!(ids(&rows, View::Failed), vec![3]);
        assert_eq!(ids(&rows, View::Category(Category::Video)), vec![1]);
        assert_eq!(ids(&rows, View::Category(Category::Music)), vec![2]);
    }

    #[test]
    fn every_view_has_a_distinct_stable_key() {
        // The sidebar's element id must not depend on the translated label:
        // changing the language must not change a row's identity.
        let mut keys = std::collections::HashSet::new();
        let mut views = vec![
            View::All,
            View::Unfinished,
            View::Done,
            View::Failed,
            View::Trash,
        ];
        views.extend(Category::ALL.into_iter().map(View::Category));
        for view in views {
            assert!(keys.insert(view.key()), "duplicate key for {view:?}");
        }
        assert_eq!(keys.len(), 11);
    }
}
