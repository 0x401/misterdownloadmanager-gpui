//! Shared settings helpers, settings modal dialogs and the simplified
//! settings window (`simplified`). Every method reads and writes the same
//! [`Shell`] state as the download list; settings open in their own window.

use std::path::PathBuf;

use super::{Shell, SiteRuleInputs, data};
use crate::shell::controls::ScrollableElement as _;
use crate::theme::{Tokens, layout};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::base::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use super::notify::Notification;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::Disableable as _;
use super::controls::scrollbar_overlay;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
// The look-up is `tr`, not `t`: in this crate `t` is the theme's tokens.
use mdm_core::Category;
use mdm_core::i18n::{self, fmt, t as tr};
use mdm_core::settings::ProxyMode;

mod choices;
mod simplified;
mod siterules;
pub(crate) use simplified::SimpleTab;



/// A quiet hint under a dialog's box.
fn note_line(t: &Tokens, text: &str) -> impl IntoElement {
    div().text_xs().text_color(t.text_tertiary).child(text.to_owned())
}

/// Options → File types / Save to: the two dialogs the original opens from
/// "Edit list ..." and "New / Edit...". Their fields are read when OK is
/// pressed, so no subscription is needed while they are up.
pub(crate) struct SettingsDialog {
    pub(crate) kind: SettingsDialogKind,
    pub(crate) focus: FocusHandle,
    /// The window that opened it. The settings window and the main window
    /// share this shell, so the dialog is drawn only by the one that asked
    /// for it — not a second time over the download list.
    pub(crate) window: WindowId,
}

#[allow(dead_code)] // CategoryEdit / CategoryDelete wait for the category menu's return
pub(crate) enum SettingsDialogKind {
    Addresses { input: Entity<TextareaState> },
    /// The sidebar's Properties / Add category: the original's own category
    /// dialog — name, file types and folder — instead of jumping to Options →
    /// Save to. General and Other keep their name and types, as there.
    CategoryEdit {
        /// `None` while adding; the key of the category being edited.
        key: Option<String>,
        name: Entity<InputState>,
        types: Entity<InputState>,
        sites: Entity<InputState>,
        folder: Entity<InputState>,
        /// A typed name has to re-render OK's enabled state.
        _subscription: Subscription,
    },
    /// The sidebar's Delete category: the original asks first, and offers to
    /// drop the category's downloads from the list as well.
    CategoryDelete {
        key: String,
        label: String,
        remove_downloads: bool,
    },
    /// Options → Connection → Site rules → Edit...: every rule in a sheet of
    /// its own, laid out as the new-task window's file table.
    SiteRules,
    /// Options → General → "Keys...": what a download's link may do in the
    /// browser (also take the files it would open itself).
    Keys { opened: bool },
    /// Options → General → Download panels → Edit...: the download button over
    /// videos, its size, its scale and the sites it stays off.
    Panels {
        on: bool,
        size: mdm_core::settings::VideoPanelSize,
        scale: u16,
        sites: Entity<TextareaState>,
    },
    /// Options → General → "Test browser integration...": what stands between
    /// a browser and this copy, in the order a connection needs it.
    TestBrowser { checks: Vec<BrowserCheck> },
    /// Options → Export / Import settings (#1891): what importing a text
    /// would change, with a box each for the changes to make.
    Import {
        incoming: mdm_core::settingsio::Incoming,
        changes: Vec<mdm_core::settingsio::Change>,
        ticked: Vec<bool>,
        scroll: ScrollHandle,
    },
    /// What the start check found missing (#2544): the helpers' folder, with
    /// Check again, Open folder, Help and Not now.
    StartCheck {
        text: String,
        folder: Option<PathBuf>,
        dont_show: bool,
    },
    /// Add torrent → Excluded names... (#2696): the file names whose files
    /// start unticked, one a line.
    ExcludedNames { input: Entity<TextareaState> },
    /// Torrent → Trackers → Add trackers... (#3073): what the torrent is
    /// given, one address a line.
    AddTrackers {
        id: u64,
        input: Entity<TextareaState>,
        _subs: Vec<Subscription>,
    },
    /// Trackers → Edit tracker... (#3073): the tracker's address, to change;
    /// more lines put more trackers in its place, empty removes it.
    EditTracker {
        id: u64,
        from: String,
        input: Entity<TextareaState>,
        _subs: Vec<Subscription>,
    },
    /// Trackers → Remove tracker (#3073): the question before it goes.
    RemoveTracker { id: u64, tracker: String },
    /// Peers → Add peers... (#3071): addresses and ports, one a line.
    AddPeers {
        id: u64,
        name: String,
        input: Entity<TextareaState>,
        _subs: Vec<Subscription>,
    },
    /// Options → Torrents → Banned peers... (#3071): addresses torrents never
    /// connect to, one a line.
    BannedPeers {
        input: Entity<TextareaState>,
        _subs: Vec<Subscription>,
    },
    /// Torrent → Share limits... (#2738): the torrent's own limits and what
    /// happens once one is reached.
    ShareLimits {
        row: u64,
        name: String,
        own: bool,
        ratio_on: bool,
        ratio: Entity<InputState>,
        minutes_on: bool,
        minutes: Entity<InputState>,
        idle_on: bool,
        idle: Entity<InputState>,
        then: mdm_core::torrent::ShareEnd,
        was: Option<mdm_core::torrent::OwnShare>,
        _subs: Vec<Subscription>,
    },
    /// The question before "Remove it and its files" is chosen in Share
    /// limits (#2738): nothing destructive on one click.
    ShareLimitsConfirm {
        row: u64,
        name: String,
        share: mdm_core::torrent::OwnShare,
    },
    /// Files → Rename... (#3069): part `depth` of file `index`'s path (the
    /// file or a folder holding it) becomes the name typed, also on disk.
    RenameTorrentFile {
        id: u64,
        index: usize,
        depth: usize,
        old: String,
        input: Entity<InputState>,
        _subs: Vec<Subscription>,
    },
}

/// One line of Test browser integration: what was checked, and how it went.
pub(crate) struct BrowserCheck {
    pub(crate) ok: bool,
    pub(crate) text: String,
}

/// Whether `name` belongs to another category. The original compares in any
/// script's case and checks the translated names too; the key stands for the
/// shipped one here.
fn category_name_taken(
    settings: &mdm_core::settings::Settings,
    name: &str,
    own: Option<&str>,
) -> bool {
    if name.is_empty() {
        return false;
    }
    let name = name.to_lowercase();
    save_categories(settings).iter().any(|(key, label)| {
        Some(key.as_str()) != own
            && (label.to_lowercase() == name || key.to_lowercase() == name)
    })
}

fn category_from_key(key: &str) -> Option<Category> {
    Category::ALL.into_iter().find(|c| c.key() == key)
}

/// The edit a shipped category has, making an empty one when needed.
fn builtin_entry_mut<'a>(
    settings: &'a mut mdm_core::settings::Settings,
    key: &str,
) -> &'a mut mdm_core::settings::BuiltinCategoryEdit {
    if let Some(at) = settings
        .builtin_categories
        .iter()
        .position(|e| e.category == key)
    {
        return &mut settings.builtin_categories[at];
    }
    settings
        .builtin_categories
        .push(mdm_core::settings::BuiltinCategoryEdit {
            category: key.to_owned(),
            name: None,
            types: None,
            sites: None,
            deleted: false,
        });
    settings.builtin_categories.last_mut().unwrap()
}

/// An edit that says nothing any more (shipped name, types and sites, not
/// deleted) goes, just as the original stores only what the user changed.
fn tidy_builtin(settings: &mut mdm_core::settings::Settings) {
    settings
        .builtin_categories
        .retain(|e| e.name.is_some() || e.types.is_some() || e.sites.is_some() || e.deleted);
}

/// Restore the five by-file-type categories as shipped: names, types, folders
/// and deleted flags. General, Other and the user's own are left alone.
pub(crate) fn restore_builtin_categories(settings: &mut mdm_core::settings::Settings) {
    settings.builtin_categories.retain(|e| {
        category_from_key(&e.category).is_none_or(|category| !category.editable())
    });
    settings
        .rules
        .retain(|rule| rule.category == Category::Other);
}

fn upper_types(types: &[String]) -> String {
    types
        .iter()
        .map(|t| t.to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(" ")
}

fn custom_category(
    name: &str,
    types: &str,
    sites: &str,
    folder: &str,
) -> mdm_core::custom_categories::CustomCategory {
    mdm_core::custom_categories::CustomCategory {
        name: name.to_owned(),
        types: types
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter_map(|ext| {
                let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
                (!ext.is_empty()).then_some(ext)
            })
            .collect(),
        sites: mdm_core::custom_categories::split_sites(sites).join(" "),
        folder: (!folder.trim().is_empty()).then(|| PathBuf::from(folder.trim())),
    }
}

/// The dropdown's values are stable keys; their labels follow the interface's
/// language. Custom categories use their own name as the key.
pub(crate) fn save_categories(settings: &mdm_core::settings::Settings) -> Vec<(String, String)> {
    let mut out = vec![("general".to_owned(), tr("General").to_owned())];
    out.extend(
        Category::ALL
            .into_iter()
            .filter(|c| !settings.builtin_deleted(c.key()))
            .map(|c| (c.key().to_owned(), settings.category_name(c))),
    );
    out.extend(
        settings
            .custom_categories
            .iter()
            .map(|c| (c.name.clone(), c.name.clone())),
    );
    out
}

pub(crate) fn save_category_label(settings: &mdm_core::settings::Settings, key: &str) -> String {
    if key == "general" {
        return tr("General").to_owned();
    }
    if let Some(category) = category_from_key(key) {
        return settings.category_name(category);
    }
    settings
        .custom_categories
        .iter()
        .find(|c| c.name == key)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| key.to_owned())
}

fn save_category_folder(settings: &mdm_core::settings::Settings, key: &str) -> String {
    if key == "general" {
        return settings.save_to.display().to_string();
    }
    if let Some(category) = category_from_key(key) {
        return settings
            .rules
            .iter()
            .find(|rule| rule.category == category)
            .map(|rule| rule.dir.display().to_string())
            .unwrap_or_else(|| settings.save_to.display().to_string());
    }
    settings
        .custom_categories
        .iter()
        .find(|c| c.name == key)
        .and_then(|c| c.folder.as_ref())
        .map(|folder| folder.display().to_string())
        .unwrap_or_else(|| settings.save_to.display().to_string())
}

pub(crate) fn set_save_category_folder(
    settings: &mut mdm_core::settings::Settings,
    key: &str,
    value: &str,
) {
    let typed = value.trim();
    if key == "general" {
        if !typed.is_empty() {
            settings.save_to = PathBuf::from(typed);
        }
        return;
    }
    if let Some(category) = category_from_key(key) {
        let dir = PathBuf::from(typed);
        settings.set_rule(
            category,
            (!typed.is_empty() && dir != settings.save_to).then_some(dir),
        );
        return;
    }
    if let Some(custom) = settings
        .custom_categories
        .iter_mut()
        .find(|c| c.name == key)
    {
        custom.folder = (!typed.is_empty()).then(|| PathBuf::from(typed));
    }
}

/// General and Other catch everything a named category did not, so their
/// names and types stay as shipped. The five by-file-type categories can be
/// renamed, re-typed and deleted, just like the user's own.
pub(crate) fn category_readonly(key: &str) -> bool {
    key == "general" || key == "other"
}

/// Any built-in key, for choosing a free name for a new category.
pub(crate) fn category_builtin(key: &str) -> bool {
    key == "general" || category_from_key(key).is_some() || key == "torrents"
}

/// The type string shown/edited in a category's inline fields. A built-in
/// one's shipped types are the default; the user's edit overrides them.
pub(crate) fn category_types_text(settings: &mdm_core::settings::Settings, key: &str) -> String {
    if key == "general" || key == "other" {
        return tr("The file types that are not listed in any other category").to_owned();
    }
    if let Some(custom) = settings.custom_categories.iter().find(|c| c.name == key) {
        return upper_types(&custom.types);
    }
    category_from_key(key)
        .map(|category| upper_types(&settings.category_types(category)))
        .unwrap_or_default()
}

/// Type text as stored: upper-case, whitespace separated.
fn typed_types(value: &str) -> Vec<String> {
    value
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter_map(|ext| {
            let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
            (!ext.is_empty()).then_some(ext)
        })
        .collect()
}

/// Rename a category. A built-in one keeps its stable key (only the shown
/// name changes); a custom one's key is its name, so the caller must select
/// the returned one.
pub(crate) fn rename_save_category(
    settings: &mut mdm_core::settings::Settings,
    key: &str,
    value: &str,
) -> String {
    let name = value.trim();
    if name.is_empty() {
        return key.to_owned();
    }
    if let Some(category) = category_from_key(key) {
        let shipped = category.label();
        let edit = builtin_entry_mut(settings, key);
        edit.name = (name != shipped && name != key).then(|| name.to_owned());
        tidy_builtin(settings);
        return key.to_owned();
    }
    if let Some(custom) = settings
        .custom_categories
        .iter_mut()
        .find(|c| c.name == key)
    {
        custom.name = name.to_owned();
        return name.to_owned();
    }
    key.to_owned()
}

pub(crate) fn set_save_category_types(
    settings: &mut mdm_core::settings::Settings,
    key: &str,
    value: &str,
) {
    let types = typed_types(value);
    if let Some(category) = category_from_key(key) {
        let shipped: Vec<String> = category
            .shipped_types()
            .iter()
            .map(|ext| (*ext).to_owned())
            .collect();
        let same = types.len() == shipped.len()
            && types
                .iter()
                .zip(&shipped)
                .all(|(got, want)| got.eq_ignore_ascii_case(want));
        builtin_entry_mut(settings, key).types = (!same).then(|| upper_types(&types));
        tidy_builtin(settings);
        return;
    }
    if let Some(custom) = settings
        .custom_categories
        .iter_mut()
        .find(|c| c.name == key)
    {
        custom.types = types;
    }
}

/// The sites a category is limited to, as its box shows them (#385).
pub(crate) fn category_sites_text(settings: &mdm_core::settings::Settings, key: &str) -> String {
    if key == "general" {
        return String::new();
    }
    if let Some(category) = category_from_key(key) {
        return settings.builtin_sites(category).join(" ");
    }
    settings
        .custom_categories
        .iter()
        .find(|c| c.name == key)
        .map(|c| mdm_core::custom_categories::split_sites(&c.sites).join(" "))
        .unwrap_or_default()
}

pub(crate) fn set_save_category_sites(
    settings: &mut mdm_core::settings::Settings,
    key: &str,
    value: &str,
) {
    if category_readonly(key) {
        return;
    }
    let sites = mdm_core::custom_categories::split_sites(value).join(" ");
    if let Some(category) = category_from_key(key) {
        let same = settings.builtin_sites(category).join(" ") == sites;
        builtin_entry_mut(settings, key).sites = (!same).then_some(sites);
        tidy_builtin(settings);
        return;
    }
    if let Some(custom) = settings
        .custom_categories
        .iter_mut()
        .find(|c| c.name == key)
    {
        custom.sites = sites;
    }
}

/// Add a category with a free name, then let its inline fields fill it in.
pub(crate) fn add_save_category(settings: &mut mdm_core::settings::Settings) -> String {
    let mut name = tr("Add category").to_owned();
    let mut n = 2;
    while settings
        .custom_categories
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(&name))
        || category_builtin(&name)
    {
        name = format!("{} {}", tr("Add category"), n);
        n += 1;
    }
    settings.custom_categories.push(custom_category(&name, "", "", ""));
    name
}

pub(crate) fn remove_save_category(settings: &mut mdm_core::settings::Settings, key: &str) {
    if category_from_key(key).is_some() {
        builtin_entry_mut(settings, key).deleted = true;
        return;
    }
    settings.custom_categories.retain(|c| c.name != key);
}

/// Which of the two buttons the original Helpers window shows for MDM's own
/// copy of a helper (`OwnButton` in `crates/app/src/helpers.rs`), and what it
/// says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnButton {
    /// Greyed: MDM's own copy is the one in use, or MDM has none here.
    Off,
    /// Download MDM's own copy where there is none yet ("Install yt-dlp").
    Install,
    /// In place of the system's copy ("Use MDM's own copy").
    Replace,
    /// Back from the person's own program ("Use MDM's own copy").
    Forget,
}

impl OwnButton {
    /// For a row whose program is the person's (`chosen`), else the one found
    /// (`found`: whether it is the system's copy, or the runtime MDM's own
    /// Node.js replaces), where MDM has (`has_own`) or hasn't a copy of its
    /// own for this system and processor.
    fn of(chosen: bool, found: Option<bool>, has_own: bool) -> Self {
        match found {
            _ if chosen => OwnButton::Forget,
            _ if !has_own => OwnButton::Off,
            None => OwnButton::Install,
            Some(true) => OwnButton::Replace,
            Some(false) => OwnButton::Off,
        }
    }

    /// "Install yt-dlp" where there is nothing yet, else "Use MDM's own copy".
    fn label(self, kind: mdm_core::helpers::HelperKind) -> &'static str {
        use mdm_core::helpers::HelperKind;
        match self {
            OwnButton::Install => match kind {
                HelperKind::YtDlp => tr("Install yt-dlp"),
                HelperKind::Ffmpeg => tr("Install ffmpeg"),
                HelperKind::JsRuntime => tr("Install Node.js"),
                HelperKind::GalleryDl => tr("Install gallery-dl"),
            },
            _ => tr("Use MDM's own copy"),
        }
    }
}

/// One helper's row's status line, worded as the original Helpers window
/// words it.
fn helper_status(
    kind: mdm_core::helpers::HelperKind,
    info: Option<&mdm_core::helpers::HelperInfo>,
    busy: bool,
    checking: bool,
) -> String {
    use mdm_core::helpers::HelperKind;
    if busy {
        // The original also says how far; an install here reports no progress.
        return tr("Downloading MDM's own copy...").to_owned();
    }
    if checking {
        return tr("Checking the program...").to_owned();
    }
    let Some(info) = info else {
        // Nothing in use. The original says MDM has no copy of its own only
        // where that is true (Windows' 32-bit ffmpeg upstream); it is said
        // here wherever MDM has none, since that is the only case where the
        // button beside it can do nothing.
        return if kind == HelperKind::JsRuntime {
            if mdm_core::helpers::can_install(kind) {
                tr("Not installed yet").to_owned()
            } else {
                tr("MDM has no copy for this system: install Node.js or Deno, or use another program")
                    .to_owned()
            }
        } else if mdm_core::helpers::can_install(kind) {
            tr("Not installed yet").to_owned()
        } else {
            tr("MDM has no copy for this system: install it, or use another program").to_owned()
        };
    };
    let path = data(info.path.display());
    // A gallery-dl too old to be used, still the person's (#236).
    if let Some(oldest) = info.oldest {
        return fmt(
            tr("Your own program ({version}) is too old: MDM needs {oldest} or newer"),
            &[("version", &data(&info.version)), ("oldest", oldest)],
        );
    }
    // A JavaScript runtime names itself (Node.js, Deno…), and its row says
    // where it came from.
    if let Some(runtime) = info.runtime {
        let named = if info.version.is_empty() {
            runtime.to_owned()
        } else {
            format!("{runtime} {}", data(&info.version))
        };
        return if info.chosen {
            fmt(
                tr("{runtime}, your own program: {path}"),
                &[("runtime", &named), ("path", &path)],
            )
        } else if info.system {
            fmt(
                tr("{runtime}, your system's, nothing to download: {path}"),
                &[("runtime", &named), ("path", &path)],
            )
        } else if info.earlier_copy {
            fmt(
                tr("{runtime}, MDM's earlier copy: Node.js takes its place at the next update"),
                &[("runtime", &named)],
            )
        } else {
            fmt(
                tr("{runtime}, Mister Download Manager's own copy"),
                &[("runtime", &named)],
            )
        };
    }
    if info.chosen {
        return fmt(
            tr("Your own program: {path} ({version})"),
            &[("path", &path), ("version", &data(&info.version))],
        );
    }
    if info.system {
        return fmt(tr("Your system's: {path}"), &[("path", &path)]);
    }
    fmt(
        tr("Mister Download Manager's own copy, version {version}"),
        &[("version", &data(&info.version))],
    )
}

impl Shell {
    /// File types → "Edit list ...": one whole address per line, as the
    /// original's list dialog holds it.
    pub(crate) fn open_addresses_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.settings.excluded_addresses.join("\n");
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&value, window, cx);
            state
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::Addresses { input },
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    /// The title of a dialog opened for `kind`, then focused like the others.
    /// `window` is where it is drawn: the one that opened it.
    fn show_settings_dialog(
        &mut self,
        kind: SettingsDialogKind,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind,
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    /// A multi-line dialog whose lines are checked as they are typed, so OK
    /// greys while one can't be taken (Add trackers, Edit tracker, Add peers,
    /// Banned peers; #3071, #3073).
    fn open_lines_dialog<F>(
        &mut self,
        kind: F,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(Entity<TextareaState>, Vec<Subscription>) -> SettingsDialogKind,
    {
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(value, window, cx);
            state
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |_: &mut Self, _: &Entity<TextareaState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        );
        self.show_settings_dialog(kind(input, vec![sub]), window, cx);
    }

    /// Trackers → Add trackers... (#3073).
    pub(crate) fn open_add_trackers(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_lines_dialog(
            move |input, _subs| SettingsDialogKind::AddTrackers { id, input, _subs },
            "",
            window,
            cx,
        );
        cx.notify();
    }

    /// Trackers → Edit tracker... (#3073).
    pub(crate) fn open_edit_tracker(
        &mut self,
        id: u64,
        from: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = from.to_owned();
        let value = from.clone();
        self.open_lines_dialog(
            move |input, _subs| SettingsDialogKind::EditTracker {
                id,
                from: from.clone(),
                input,
                _subs,
            },
            &value,
            window,
            cx,
        );
        cx.notify();
    }

    /// Trackers → Remove tracker (#3073): asks first, as the original does.
    pub(crate) fn open_remove_tracker(
        &mut self,
        id: u64,
        tracker: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.show_settings_dialog(
            SettingsDialogKind::RemoveTracker {
                id,
                tracker: tracker.to_owned(),
            },
            window,
            cx,
        );
    }

    /// Peers → Add peers... (#3071).
    pub(crate) fn open_add_peers(
        &mut self,
        id: u64,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = name.to_owned();
        self.open_lines_dialog(
            move |input, _subs| SettingsDialogKind::AddPeers {
                id,
                name: name.clone(),
                input,
                _subs,
            },
            "",
            window,
            cx,
        );
        cx.notify();
    }

    /// Options → Torrents → Banned peers... (#3071).
    pub(crate) fn open_banned_peers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.settings.torrent_banned.join("\n");
        self.open_lines_dialog(
            |input, _subs| SettingsDialogKind::BannedPeers { input, _subs },
            &value,
            window,
            cx,
        );
        cx.notify();
    }

    /// Torrent → Share limits... (#2738): the torrent's own limits, filled
    /// from Torrent settings' when it has none yet.
    pub(crate) fn open_share_limits(
        &mut self,
        row: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.tasks.iter().find(|task| task.id == row) else {
            return;
        };
        let name = task.name.clone();
        let share = task.torrent_share;
        let global = mdm_core::torrent::SharingLimits::of(&self.settings);
        let s = share.unwrap_or_default();
        let ratio = s
            .ratio
            .map(|r| f64::from(r.max(1)) / 100.0)
            .or(global.ratio)
            .unwrap_or(1.0);
        let minutes = s
            .minutes
            .map(u64::from)
            .or(global.secs.map(|secs| secs / 60))
            .unwrap_or(60);
        let ratio = cx.new(|cx| {
            InputState::new(window, cx).default_value(format!("{ratio:.2}"))
        });
        let minutes = cx.new(|cx| {
            InputState::new(window, cx).default_value(minutes.max(1).to_string())
        });
        let idle = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(s.idle_minutes.unwrap_or(30).max(1).to_string())
        });
        let mut subs = Vec::new();
        for input in [&ratio, &minutes, &idle] {
            subs.push(cx.subscribe_in(
                input,
                window,
                |_: &mut Self, _: &Entity<InputState>, _: &InputEvent, _: &mut Window, cx| {
                    cx.notify()
                },
            ));
        }
        self.show_settings_dialog(
            SettingsDialogKind::ShareLimits {
                row,
                name,
                own: share.is_some(),
                ratio_on: s.ratio.is_some(),
                ratio,
                minutes_on: s.minutes.is_some(),
                minutes,
                idle_on: s.idle_minutes.is_some(),
                idle,
                then: s.then,
                was: share,
                _subs: subs,
            },
            window,
            cx,
        );
        cx.notify();
    }

    /// Files → Rename... (#3069): a new name for a file or a folder inside a
    /// torrent, checked as it is typed.
    pub(crate) fn open_rename_torrent_file(
        &mut self,
        id: u64,
        index: usize,
        depth: usize,
        old: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = old.to_owned();
        let old = old.to_owned();
        let input = cx.new(|cx| {
            InputState::new(window, cx).default_value(value.clone())
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |_: &mut Self, _: &Entity<InputState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        );
        self.show_settings_dialog(
            SettingsDialogKind::RenameTorrentFile {
                id,
                index,
                depth,
                old,
                input,
                _subs: vec![sub],
            },
            window,
            cx,
        );
        cx.notify();
    }

    /// What OK of Share limits keeps: None for Torrent settings' limits, else
    /// its own (or why a box is wrong).
    fn share_limits_choice(
        own: bool,
        ratio_on: bool,
        ratio: &str,
        minutes_on: bool,
        minutes: &str,
        idle_on: bool,
        idle: &str,
        then: mdm_core::torrent::ShareEnd,
    ) -> Result<Option<mdm_core::torrent::OwnShare>, String> {
        if !own {
            return Ok(None);
        }
        let ratio = if ratio_on {
            Some(
                mdm_core::torrent::ratio_hundredths(ratio)
                    .ok_or_else(|| tr("Enter a share ratio above 0, such as 1.50").to_owned())?,
            )
        } else {
            None
        };
        let parse_minutes = |on: bool, text: &str| -> Result<Option<u32>, String> {
            if !on {
                return Ok(None);
            }
            match text.trim().parse::<u32>() {
                Ok(m) if m > 0 => Ok(Some(m)),
                _ => Err(tr("Enter a number of minutes above 0").to_owned()),
            }
        };
        let minutes_value = parse_minutes(minutes_on, minutes)?;
        let idle_value = parse_minutes(idle_on, idle)?;
        Ok(Some(mdm_core::torrent::OwnShare {
            ratio,
            minutes: minutes_value,
            idle_minutes: idle_value,
            then,
        }))
    }

    /// Keep `share` as the torrent row's own limits (#2738), telling the hub.
    fn apply_share_limits(&mut self, row: u64, share: Option<mdm_core::torrent::OwnShare>) {
        let Some(task) = self.tasks.iter_mut().find(|task| task.id == row) else {
            return;
        };
        task.torrent_share = share;
        let job = task.torrent_id;
        if let (Some(hub), Some(job)) = (&self.torrent, job) {
            hub.set_share_limits(job, share);
        }
        self.persist();
    }

    /// Options → General → "Keys...": the original's one switch, and what the
    /// Alt key does.
    /// Options → Connection → Site rules → Edit...: the rules themselves, in a
    /// sheet over the settings window. Every change saves as it is made, so the
    /// sheet's Done only closes it.
    pub(crate) fn open_site_rules_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::SiteRules,
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    pub(crate) fn open_keys_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::Keys {
                opened: self.settings.capture_opened,
            },
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    /// Options → General → Download panels → Edit...
    pub(crate) fn open_panels_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.settings.video_panel_sites.clone();
        let sites = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&value, window, cx);
            state
        });
        let focus = sites.read(cx).focus_handle(cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::Panels {
                on: self.settings.video_panel,
                size: self.settings.video_panel_size(),
                scale: self.settings.video_panel_scale,
                sites,
            },
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    /// Options → General → "Test browser integration...": the checks, read now
    /// (a few manifest files: as fast as the page's own status poll).
    pub(crate) fn open_browser_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checks = self.browser_checks();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::TestBrowser { checks },
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    /// What stands between a browser and this copy, in the order the original's
    /// Test browser integration checks it.
    fn browser_checks(&self) -> Vec<BrowserCheck> {
        let check = |ok: bool, text: String| BrowserCheck { ok, text };
        let mut out = vec![
            check(
                self.settings.advanced_integration,
                tr("Advanced browser integration is on").to_owned(),
            ),
            check(
                mdm_core::store::portable_dir().is_none(),
                tr("This is the installed copy, not a portable one").to_owned(),
            ),
            check(
                self.host_registered,
                tr("The browsers can find Mister Download Manager").to_owned(),
            ),
        ];
        let seen = mdm_core::extension_seen::browsers();
        if seen.is_empty() {
            out.push(check(
                false,
                tr("No browser's extension has connected yet").to_owned(),
            ));
        }
        for (browser, version) in seen {
            let name = if browser.is_empty() {
                tr("Your browser").to_owned()
            } else {
                browser
            };
            let text = if version.is_empty() {
                fmt(
                    tr("{browser}: the extension connected"),
                    &[("browser", &data(&name))],
                )
            } else {
                fmt(
                    tr("{browser}: the extension {version} connected"),
                    &[("browser", &data(&name)), ("version", &data(&version))],
                )
            };
            out.push(check(true, text));
        }
        out
    }

    pub(crate) fn close_settings_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(SettingsDialog {
            kind: SettingsDialogKind::StartCheck { dont_show, .. },
            ..
        }) = self.surfaces.settings_dialog.take()
        {
            if dont_show {
                if !self
                    .settings
                    .start_checks_off
                    .iter()
                    .any(|id| id == "helpers")
                {
                    self.settings.start_checks_off.push("helpers".to_owned());
                    self.persist_settings();
                }
            }
        }
        self.surfaces.settings_dialog = None;
        let focus = self
            .surfaces
            .add
            .as_ref()
            .map(|sheet| sheet.focus.clone())
            .unwrap_or_else(|| self.focus.clone());
        window.focus(&focus, cx);
        cx.notify();
    }

    fn commit_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A name that is empty or another category's keeps the dialog up: its
        // OK is greyed, but a click could still arrive while it repaints.
        if let Some(SettingsDialog {
            kind: SettingsDialogKind::CategoryEdit { key, name, .. },
            ..
        }) = &self.surfaces.settings_dialog
        {
            let value = name.read(cx).value().trim().to_owned();
            let readonly = key.as_deref().is_some_and(category_readonly);
            if !readonly
                && (value.is_empty() || category_name_taken(&self.settings, &value, key.as_deref()))
            {
                return;
            }
        }
        if let Some(SettingsDialog {
            kind: SettingsDialogKind::ExcludedNames { input },
            ..
        }) = &self.surfaces.settings_dialog
        {
            let value = input.read(cx).value().to_string();
            if value
                .lines()
                .any(|line| mdm_core::filematch::excluded_line_error(line).is_some())
            {
                return;
            }
        }
        if let Some(SettingsDialog { kind, .. }) = &self.surfaces.settings_dialog {
            let value = |input: &Entity<TextareaState>| input.read(cx).value().to_string();
            match kind {
                SettingsDialogKind::AddTrackers { input, .. } => {
                    match mdm_core::torrent::parse_tracker_lines(&value(input)) {
                        Ok(list) if !list.is_empty() => {}
                        _ => return,
                    }
                }
                SettingsDialogKind::EditTracker { input, .. } => {
                    if mdm_core::torrent::parse_tracker_lines(&value(input)).is_err() {
                        return;
                    }
                }
                SettingsDialogKind::AddPeers { input, .. } => {
                    match mdm_core::torrent::parse_peer_lines(&value(input)) {
                        Ok(list) if !list.is_empty() => {}
                        _ => return,
                    }
                }
                SettingsDialogKind::BannedPeers { input, .. } => {
                    if mdm_core::torrent::parse_banned_lines(&value(input)).is_err() {
                        return;
                    }
                }
                SettingsDialogKind::ShareLimits {
                    own,
                    ratio_on,
                    ratio,
                    minutes_on,
                    minutes,
                    idle_on,
                    idle,
                    then,
                    ..
                } => {
                    let text = |input: &Entity<InputState>| {
                        let state = input.read(cx);
                        state.value().to_string()
                    };
                    if Self::share_limits_choice(
                        *own,
                        *ratio_on,
                        &text(ratio),
                        *minutes_on,
                        &text(minutes),
                        *idle_on,
                        &text(idle),
                        *then,
                    )
                    .is_err()
                    {
                        return;
                    }
                }
                SettingsDialogKind::RenameTorrentFile {
                    id,
                    index,
                    depth,
                    input,
                    ..
                } => {
                    if self
                        .torrent
                        .as_ref()
                        .is_none_or(|hub| {
                            hub.check_rename(*id, *index, *depth, &input.read(cx).value())
                                .is_err()
                        })
                    {
                        return;
                    }
                }
                _ => {}
            }
        }
        let Some(dialog) = self.surfaces.settings_dialog.take() else {
            return;
        };
        match dialog.kind {
            SettingsDialogKind::Addresses { input } => {
                let value = input.read(cx).value().to_string();
                self.settings.excluded_addresses = value
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            SettingsDialogKind::CategoryEdit {
                key,
                name,
                types,
                sites,
                folder,
                ..
            } => {
                let value = name.read(cx).value().trim().to_owned();
                let types = types.read(cx).value().to_string();
                let sites = sites.read(cx).value().to_string();
                let folder = folder.read(cx).value().to_string();
                match key {
                    None => {
                        self.settings
                            .custom_categories
                            .push(custom_category(&value, &types, &sites, &folder));
                        self.save_category = value;
                    }
                    Some(key) => {
                        let old = key.clone();
                        let mut key = key;
                        if !category_readonly(&old) {
                            key = rename_save_category(&mut self.settings, &key, &value);
                            set_save_category_types(&mut self.settings, &key, &types);
                            set_save_category_sites(&mut self.settings, &key, &sites);
                        }
                        set_save_category_folder(&mut self.settings, &key, &folder);
                        // A custom category's key is its name: keep the open
                        // list pointed at the row that was just renamed.
                        if let super::Route::Downloads(super::View::Custom(name)) = &mut self.route
                            && *name == old
                        {
                            *name = key.clone();
                        }
                        if self.save_category == old {
                            self.save_category = key;
                        }
                    }
                }
            }
            SettingsDialogKind::CategoryDelete {
                key,
                remove_downloads,
                ..
            } => {
                let builtin = category_from_key(&key);
                if remove_downloads {
                    if let Some(category) = builtin {
                        self.tasks.retain(|task| task.category != category);
                    }
                } else if let Some(category) = builtin {
                    for task in &mut self.tasks {
                        if task.category == category {
                            task.category = Category::Other;
                        }
                    }
                }
                remove_save_category(&mut self.settings, &key);
                if self.save_category == key {
                    self.save_category = "general".to_owned();
                }
                self.persist();
            }
            SettingsDialogKind::Keys { opened } => {
                self.settings.capture_opened = opened;
            }
            SettingsDialogKind::Panels {
                on,
                size,
                scale,
                sites,
            } => {
                let sites = sites.read(cx).value().to_string();
                self.settings.video_panel = on;
                self.settings.set_video_panel_size(size);
                self.settings.video_panel_scale = mdm_ipc::capture::clean_video_panel_scale(scale);
                self.settings.video_panel_sites = sites.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            // Nothing to save: the checks are read at each opening.
            SettingsDialogKind::TestBrowser { .. } => {}
            // Nothing to save either: a rule's every field saves as it changes.
            SettingsDialogKind::SiteRules => {}
            SettingsDialogKind::Import {
                incoming,
                changes,
                ticked,
                ..
            } => {
                let (next, count) =
                    mdm_core::settingsio::apply(&self.settings, &incoming, &changes, &ticked);
                if count > 0 {
                    self.settings = next;
                }
            }
            SettingsDialogKind::StartCheck {
                folder,
                dont_show,
                ..
            } => {
                self.settings
                    .start_checks_off
                    .retain(|id| id != "helpers");
                if dont_show {
                    self.settings.start_checks_off.push("helpers".to_owned());
                }
                self.persist_settings();
                self.ask_start_check(folder, true, window, cx);
            }
            SettingsDialogKind::ExcludedNames { input } => {
                let names: Vec<String> = input
                    .read(cx)
                    .value()
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect();
                if names != self.settings.torrent_excluded {
                    self.settings.torrent_excluded = names;
                    // The torrent open in Add torrent: its files this list
                    // names stop being ticked (#2696).
                    let excluded = mdm_core::filematch::Excluded::new(
                        &self.settings.torrent_excluded,
                    );
                    if let Some(sheet) = &mut self.surfaces.add
                        && let Some(meta) = &sheet.torrent_meta
                    {
                        for (ticked, file) in
                            sheet.torrent_checked.iter_mut().zip(&meta.files)
                        {
                            *ticked = *ticked && !excluded.excludes(&file.path);
                        }
                    }
                }
            }
            SettingsDialogKind::AddTrackers { id, input, .. } => {
                if let Ok(list) =
                    mdm_core::torrent::parse_tracker_lines(&input.read(cx).value())
                    && let Some(hub) = &self.torrent
                    && let Err(why) = hub.add_trackers_to(id, &list)
                {
                    self.show_notification(
                        Notification::error(why).title(tr("Add trackers")),
                        cx,
                    );
                }
            }
            SettingsDialogKind::EditTracker {
                id, from, input, ..
            } => {
                if let Ok(list) =
                    mdm_core::torrent::parse_tracker_lines(&input.read(cx).value())
                    && let Some(hub) = &self.torrent
                    && let Err(why) = hub.edit_trackers(id, &from, &list)
                {
                    self.show_notification(
                        Notification::error(why).title(tr("Edit tracker")),
                        cx,
                    );
                }
            }
            SettingsDialogKind::RemoveTracker { id, tracker } => {
                if let Some(hub) = &self.torrent
                    && let Err(why) = hub.edit_trackers(id, &tracker, &[])
                {
                    self.show_notification(
                        Notification::error(why).title(tr("Remove tracker")),
                        cx,
                    );
                }
            }
            SettingsDialogKind::AddPeers { id, input, .. } => {
                if let Ok(list) = mdm_core::torrent::parse_peer_lines(&input.read(cx).value())
                    && let Some(hub) = &self.torrent
                    && let Err(why) = hub.add_peers(id, list)
                {
                    self.show_notification(Notification::error(why).title(tr("Add peers")), cx);
                }
            }
            SettingsDialogKind::BannedPeers { input, .. } => {
                if let Ok(list) =
                    mdm_core::torrent::parse_banned_lines(&input.read(cx).value())
                {
                    let all: Vec<std::net::IpAddr> =
                        list.iter().filter_map(|ip| ip.parse().ok()).collect();
                    let before: Vec<std::net::IpAddr> =
                        self.settings.banned_peers();
                    let newly_banned = all.iter().find(|ip| !before.contains(ip)).copied();
                    self.settings.torrent_banned = list;
                    if let Some(hub) = &self.torrent {
                        // A ban added from the list holds at once on every
                        // torrent talking to it (#3071); lifted lines follow
                        // with the settings write below.
                        if let Some(ip) = newly_banned {
                            hub.ban_peer(ip, all);
                        }
                    }
                }
            }
            SettingsDialogKind::ShareLimits {
                row,
                name,
                own,
                ratio_on,
                ratio,
                minutes_on,
                minutes,
                idle_on,
                idle,
                then,
                was,
                ..
            } => {
                let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
                if let Ok(share) = Self::share_limits_choice(
                    own,
                    ratio_on,
                    &text(&ratio),
                    minutes_on,
                    &text(&minutes),
                    idle_on,
                    &text(&idle),
                    then,
                ) {
                    let asks = share.is_some_and(|s| {
                        s.then == mdm_core::torrent::ShareEnd::RemoveWithFiles
                    }) && was.map(|w| w.then)
                        != Some(mdm_core::torrent::ShareEnd::RemoveWithFiles);
                    if asks {
                        // Ask once before the files would be deleted when a
                        // limit is reached (#2738).
                        let dialog = SettingsDialog {
                            focus: cx.focus_handle(),
                            kind: SettingsDialogKind::ShareLimitsConfirm {
                                row,
                                name,
                                share: share.unwrap(),
                            },
                            window: window.window_handle().window_id(),
                        };
                        self.surfaces.settings_dialog = Some(dialog);
                        cx.notify();
                        return;
                    }
                    self.apply_share_limits(row, share);
                }
            }
            SettingsDialogKind::ShareLimitsConfirm { row, share, .. } => {
                self.apply_share_limits(row, Some(share));
            }
            SettingsDialogKind::RenameTorrentFile {
                id,
                index,
                depth,
                input,
                ..
            } => {
                let name = input.read(cx).value().trim().to_owned();
                if let Some(hub) = &self.torrent
                    && let Err(why) = hub.rename_inside(id, index, depth, &name)
                {
                    self.show_notification(Notification::error(why).title(tr("Rename")), cx);
                }
            }
        }
        self.persist_settings();
        let focus = self
            .surfaces
            .add
            .as_ref()
            .map(|sheet| sheet.focus.clone())
            .unwrap_or_else(|| self.focus.clone());
        window.focus(&focus, cx);
        cx.notify();
    }

    /// The settings dialog, when `window` is the one that opened it: the
    /// settings window and the main window share this shell, so each draws
    /// only what was asked for from itself.
    pub(crate) fn settings_dialog_for(&self, window: &Window) -> Option<&SettingsDialog> {
        self.surfaces
            .settings_dialog
            .as_ref()
            .filter(|dialog| dialog.window == window.window_handle().window_id())
    }

    pub(crate) fn settings_dialog_view(
        &self,
        t: &Tokens,
        dialog: &SettingsDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let deleting = matches!(&dialog.kind, SettingsDialogKind::CategoryDelete { .. });
        let editing = matches!(&dialog.kind, SettingsDialogKind::CategoryEdit { .. });
        let title = match &dialog.kind {
            SettingsDialogKind::Addresses { .. } => tr("Don't start downloading automatically from the following addresses:"),
            SettingsDialogKind::CategoryEdit { key: None, .. } => tr("Add category"),
            SettingsDialogKind::CategoryEdit { key: Some(_), .. } => tr("Category properties"),
            SettingsDialogKind::CategoryDelete { .. } => tr("Delete category"),
            SettingsDialogKind::SiteRules => tr("Site rules"),
            SettingsDialogKind::Keys { .. } => tr("Keys"),
            SettingsDialogKind::Panels { .. } => tr("Download panels"),
            SettingsDialogKind::TestBrowser { .. } => tr("Test browser integration"),
            SettingsDialogKind::Import { .. } => tr("Import settings"),
            SettingsDialogKind::StartCheck { .. } => tr("Helpers' folder"),
            SettingsDialogKind::ExcludedNames { .. } => tr("Excluded file names"),
            SettingsDialogKind::AddTrackers { .. } => tr("Add trackers"),
            SettingsDialogKind::EditTracker { .. } => tr("Edit tracker"),
            SettingsDialogKind::RemoveTracker { .. } => tr("Remove tracker"),
            SettingsDialogKind::AddPeers { .. } => tr("Add peers"),
            SettingsDialogKind::BannedPeers { .. } => tr("Banned peers"),
            SettingsDialogKind::ShareLimits { .. } => tr("Share limits"),
            SettingsDialogKind::ShareLimitsConfirm { .. } => tr("Remove it and its files"),
            SettingsDialogKind::RenameTorrentFile { .. } => tr("Rename"),
        };
        let mut disabled = false;
        let mut ok_label: Option<String> = None;
        let mut cancel_label: Option<&'static str> = None;
        // The rules table needs more room than a question does.
        let width = match &dialog.kind {
            SettingsDialogKind::SiteRules => rems(36.0),
            _ => rems(if editing { 32.0 } else { 28.0 }),
        };
        let body: AnyElement = match &dialog.kind {
            SettingsDialogKind::Addresses { input } => v_flex()
                .gap_3()
                .child(Textarea::new(input).h(rems(9.0)).w_full())
                .into_any_element(),
            SettingsDialogKind::CategoryEdit {
                key,
                name,
                types,
                sites,
                folder,
                ..
            } => {
                let readonly = key.as_deref().is_some_and(category_readonly);
                let value = name.read(cx).value().trim().to_owned();
                let taken =
                    !readonly && category_name_taken(&self.settings, &value, key.as_deref());
                disabled = !readonly && (value.is_empty() || taken);
                let row = |label: &'static str, control: AnyElement| {
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(rems(5.0)).text_sm().child(tr(label)))
                        .child(div().flex_1().min_w_0().child(control))
                };
                let folder_prompt = tr("Category folder").to_owned();
                let picked_input = folder.clone();
                let prompt = folder_prompt.clone();
                v_flex()
                    .gap_2()
                    .child(row(
                        "Name:",
                        Input::new(name)
                            .w_full()
                            .disabled(readonly)
                            .into_any_element(),
                    ))
                    .when(taken, |this| {
                        this.child(
                            div()
                                .pl(rems(5.5))
                                .text_xs()
                                .text_color(t.danger)
                                .child(tr("There is already a category with this name")),
                        )
                    })
                    .child(row(
                        "File types:",
                        Input::new(types)
                            .w_full()
                            .disabled(readonly)
                            .into_any_element(),
                    ))
                    .child(
                        div()
                            .pl(rems(5.5))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr(
                                "Extensions separated by spaces, for example MP4 MKV R0*",
                            )),
                    )
                    .child(row(
                        "Sites:",
                        Input::new(sites)
                            .w_full()
                            .disabled(readonly)
                            .into_any_element(),
                    ))
                    .child(
                        div()
                            .pl(rems(5.5))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr(
                                "Addresses separated by spaces, for example a.com *.a.com; empty takes files from every site",
                            )),
                    )
                    .child(row(
                        "Folder:",
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Input::new(folder).w_full()))
                            .child(
                                Button::new("category-edit-browse")
                                    .label(tr("Browse"))
                                    .small()
                                    .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                                        let input = picked_input.clone();
                                        let prompt = prompt.clone();
                                        cx.spawn_in(window, async move |_, cx| {
                                            let picked = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    crate::shell::pick_folder(&prompt)
                                                })
                                                .await;
                                            if let Some(path) = picked {
                                                let _ = input.update_in(
                                                    cx,
                                                    |input, window, cx| {
                                                        input.set_value(&path, window, cx);
                                                    },
                                                );
                                            }
                                        })
                                        .detach();
                                    })),
                            )
                            .into_any_element(),
                    ))
                    .into_any_element()
            }
            SettingsDialogKind::CategoryDelete { label, remove_downloads, .. } => {
                v_flex()
                    .gap_3()
                    .child(
                        div().text_sm().child(fmt(
                            tr("Delete the category \"{category}\"? Its files stay where they are."),
                            &[("category", label.as_str())],
                        )),
                    )
                    .child(
                        Checkbox::new("category-delete-remove")
                            .label(tr("Remove its downloads from the list (running ones move to General)"))
                            .checked(*remove_downloads)
                            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                                if let Some(dialog) = this.surfaces.settings_dialog.as_mut()
                                    && let SettingsDialogKind::CategoryDelete { remove_downloads, .. } = &mut dialog.kind
                                {
                                    *remove_downloads = *checked;
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            }
            // The original's dialog: one sentence and one box, OK keeping it.
            SettingsDialogKind::SiteRules => {
                ok_label = Some(tr("Done").to_owned());
                cancel_label = Some(tr("Close"));
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .max_h(rems(22.0))
                            .overflow_y_scrollbar()
                            .child(self.site_rules_table(t, cx)),
                    )
                    .child(
                        h_flex().w_full().justify_end().child(
                            Button::new("site-rules-add")
                                .label(tr("Add a rule"))
                                .small()
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| {
                                        this.add_site_rule(window, cx);
                                    },
                                )),
                        ),
                    )
                    .into_any_element()
            }
            SettingsDialogKind::Keys { opened } => v_flex()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .child(tr(
                            "Hold Alt while clicking a link to let the browser download it instead of Mister Download Manager.",
                        )),
                )
                .child(
                    Checkbox::new("keys-opened")
                        .label(tr(
                            "Also take files the browser would open (PDF, music, video)",
                        ))
                        .checked(*opened)
                        .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                            if let Some(dialog) = this.surfaces.settings_dialog.as_mut()
                                && let SettingsDialogKind::Keys { opened } = &mut dialog.kind
                            {
                                *opened = *checked;
                            }
                            cx.notify();
                        })),
                )
                .into_any_element(),
            // The button, its size and scale (as the original's combo beside
            // the label), the sites it stays off and their hint.
            SettingsDialogKind::Panels {
                on,
                size,
                scale,
                sites,
            } => {
                let sizes = [
                    mdm_core::settings::VideoPanelSize::Automatic,
                    mdm_core::settings::VideoPanelSize::Full,
                    mdm_core::settings::VideoPanelSize::Compact,
                ];
                let size_ix = sizes.iter().position(|s| s == size).unwrap_or(0);
                let scales = mdm_ipc::capture::VIDEO_PANEL_SCALES;
                let scale_ix = scales.iter().position(|s| s == scale).unwrap_or(1);
                let scale_labels: Vec<String> = scales
                    .iter()
                    .map(|s| i18n::percent(f64::from(*s) / 100.0, 0))
                    .collect();
                v_flex()
                    .gap_3()
                    .child(
                        Checkbox::new("panels-on")
                            .label(tr("Show a download button over videos in browsers"))
                            .checked(*on)
                            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                                if let Some(dialog) = this.surfaces.settings_dialog.as_mut()
                                    && let SettingsDialogKind::Panels { on, .. } = &mut dialog.kind
                                {
                                    *on = *checked;
                                }
                                cx.notify();
                            })),
                    )
                    // The size and the scale on a row each, their labels
                    // aligned: in a long language the five choices in one row
                    // wrapped into a jumble.
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(div().w(rems(6.5)).text_sm().child(tr("Button size:")))
                            .child(
                                RadioGroup::horizontal("panels-size")
                                    .selected_index(Some(size_ix))
                                    .disabled(!*on)
                                    .children(sizes.map(|s| Radio::new(s.caption()).label(tr(s.caption()))))
                                    .on_click(cx.listener(
                                        |this, ix: &usize, _window, cx| {
                                            let sizes = [
                                                mdm_core::settings::VideoPanelSize::Automatic,
                                                mdm_core::settings::VideoPanelSize::Full,
                                                mdm_core::settings::VideoPanelSize::Compact,
                                            ];
                                            if let Some(dialog) =
                                                this.surfaces.settings_dialog.as_mut()
                                                && let SettingsDialogKind::Panels { size, .. } =
                                                    &mut dialog.kind
                                                && let Some(chosen) = sizes.get(*ix)
                                            {
                                                *size = *chosen;
                                            }
                                            cx.notify();
                                        },
                                    )),
                            )
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(div().w(rems(6.5)).text_sm().child(tr("Scale:")))
                            .child(
                                // The percentages, as the original's combo
                                // beside the size has them.
                                RadioGroup::horizontal("panels-scale")
                                    .selected_index(Some(scale_ix))
                                    .disabled(!*on)
                                    .children(scales.iter().zip(scale_labels).map(|(_value, label)| {
                                        Radio::new(label.clone()).label(label)
                                    }))
                                    .on_click(cx.listener(
                                        |this, ix: &usize, _window, cx| {
                                            if let Some(dialog) =
                                                this.surfaces.settings_dialog.as_mut()
                                                && let SettingsDialogKind::Panels { scale, .. } =
                                                    &mut dialog.kind
                                                && let Some(value) =
                                                    mdm_ipc::capture::VIDEO_PANEL_SCALES.get(*ix)
                                            {
                                                *scale = *value;
                                            }
                                            cx.notify();
                                        },
                                    )),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .child(tr("Never show it on these sites:")),
                            )
                            .child(Textarea::new(sites).h(rems(3.5)).w_full().disabled(!*on))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_tertiary)
                                    .child(tr("(separate by spaces; * matches anything)")),
                            ),
                    )
                    .into_any_element()
            }
            // The checks in the order a connection needs them; a failed one
            // says what to fix.
            SettingsDialogKind::TestBrowser { checks } => v_flex()
                .gap_2()
                .children(checks.iter().map(|check| {
                    h_flex()
                        .gap_2()
                        .items_start()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_sm()
                                .text_color(if check.ok { t.success } else { t.danger })
                                .child(if check.ok { "✓" } else { "✕" }),
                        )
                        .child(div().flex_1().min_w_0().text_sm().child(check.text.clone()))
                }))
                .into_any_element(),
            SettingsDialogKind::Import {
                changes,
                ticked,
                scroll,
                ..
            } => {
                let total = changes.len();
                let count = ticked.iter().filter(|on| **on).count();
                disabled = count == 0;
                ok_label = Some(fmt(
                    tr("Apply {n} of {total}"),
                    &[("n", &count.to_string()), ("total", &total.to_string())],
                ));
                let mut rows: Vec<AnyElement> = Vec::with_capacity(changes.len());
                for (ix, change) in changes.iter().enumerate() {
                    let on = ticked.get(ix).copied().unwrap_or(false);
                    let mut row = v_flex().gap_0p5().child(
                        Checkbox::new(("import-change", ix as u32))
                            .label(change.label.clone())
                            .checked(on)
                            .disabled(change.unreadable)
                            .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
                                if let Some(dialog) = this.surfaces.settings_dialog.as_mut()
                                    && let SettingsDialogKind::Import { ticked, .. } = &mut dialog.kind
                                    && let Some(slot) = ticked.get_mut(ix)
                                {
                                    *slot = *checked;
                                }
                                cx.notify();
                            })),
                    );
                    let mut detail = format!(
                        "{}  →  {}",
                        i18n::ltr(&change.before),
                        i18n::ltr(&change.after)
                    );
                    if change.unreadable {
                        detail.push_str(" · ");
                        detail.push_str(tr("Can't be read here: left as it is"));
                    }
                    row = row.child(
                        div()
                            .pl(rems(1.5))
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child(detail),
                    );
                    rows.push(row.into_any_element());
                }
                let list = div()
                    .relative()
                    .w_full()
                    .max_h(rems(18.0))
                    .child(
                        v_flex()
                            .id("settings-import-scroll")
                            .w_full()
                            .max_h(rems(18.0))
                            .gap_2()
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .children(rows),
                    )
                    .child(scrollbar_overlay(
                        SharedString::from("settings-import-scrollbar"),
                        scroll,
                    ));
                v_flex()
                    .gap_3()
                    .child(
                        div().text_sm().child(i18n::tn(
                            count as u64,
                            "This import changes {n} setting. Check it, then choose Apply.",
                            "This import changes {n} settings. Check them, then choose Apply.",
                        )),
                    )
                    .when(
                        matches!(&dialog.kind, SettingsDialogKind::Import { incoming, .. } if incoming.newer()),
                        |this| {
                            this.child(
                                div().text_xs().text_color(t.text_secondary).child(tr(
                                    "They come from a newer Mister Download Manager: what this version doesn't know is kept for when it is updated.",
                                )),
                            )
                        },
                    )
                    .child(list)
                    .into_any_element()
            }
            SettingsDialogKind::StartCheck {
                text,
                folder,
                dont_show,
            } => {
                ok_label = Some(tr("Check again").to_owned());
                cancel_label = Some(tr("Not now"));
                let opened = folder.clone();
                v_flex()
                    .gap_3()
                    .child(div().text_sm().child(text.clone()))
                    .child(
                        Checkbox::new("start-check-dont-show")
                            .label(tr("Don't show this again"))
                            .checked(*dont_show)
                            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                                if let Some(dialog) = this.surfaces.settings_dialog.as_mut()
                                    && let SettingsDialogKind::StartCheck { dont_show, .. } =
                                        &mut dialog.kind
                                {
                                    *dont_show = *checked;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .when_some(opened, |this, folder| {
                                this.child(
                                    Button::new("start-check-open-folder")
                                        .label(tr("Open folder"))
                                        .small()
                                        .on_click(cx.listener(move |_this, _: &ClickEvent, _w, _cx| {
                                            let mut path = folder.as_path();
                                            while !path.exists() {
                                                match path.parent() {
                                                    Some(parent) if parent != path => path = parent,
                                                    _ => break,
                                                }
                                            }
                                            crate::shell::open_with(path, false);
                                        })),
                                )
                            })
                            .child(
                                Button::new("start-check-help")
                                    .label(tr("Help"))
                                    .small()
                                    .on_click(cx.listener(|_this, _: &ClickEvent, _w, _cx| {
                                        crate::shell::open_url(mdm_core::startcheck::HELP_URL);
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            SettingsDialogKind::ExcludedNames { input } => {
                let value = input.read(cx).value().to_string();
                let problems: Vec<String> = value
                    .lines()
                    .filter_map(mdm_core::filematch::excluded_line_error)
                    .collect();
                disabled = !problems.is_empty();
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child(tr(
                                "Files named like these start unticked (*.lnk, *.exe), one a line:",
                            )),
                    )
                    .child(Textarea::new(input).h(rems(9.0)).w_full())
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr(
                                "For every torrent added from now on; RSS rules leave these files out.",
                            )),
                    )
                    .children(
                        problems
                            .into_iter()
                            .take(1)
                            .map(|problem| div().text_xs().text_color(t.danger).child(problem)),
                    )
                    .into_any_element()
            }
            SettingsDialogKind::AddTrackers { input, .. } => {
                let value = input.read(cx).value().to_string();
                let parsed = mdm_core::torrent::parse_tracker_lines(&value);
                let problem = match &parsed {
                    Ok(list) if list.is_empty() => {
                        Some(tr("Enter a tracker's address, one a line").to_owned())
                    }
                    Err(why) => Some(why.clone()),
                    _ => None,
                };
                disabled = problem.is_some();
                v_flex()
                    .gap_2()
                    .child(Textarea::new(input).h(rems(9.0)).w_full())
                    .child(note_line(t, tr("Kept with the torrent, after the trackers it has.")))
                    .when_some(problem, |this, why| {
                        this.child(div().text_xs().text_color(t.danger).child(why))
                    })
                    .into_any_element()
            }
            SettingsDialogKind::EditTracker { from, input, .. } => {
                let value = input.read(cx).value().to_string();
                let problem = mdm_core::torrent::parse_tracker_lines(&value).err();
                disabled = problem.is_some();
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child(tr("The tracker's address (more lines put more trackers in its place):")),
                    )
                    .child(Textarea::new(input).h(rems(7.0)).w_full())
                    .child(note_line(
                        t,
                        tr("Kept with the torrent, in the tracker's place. Empty, it is removed."),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(i18n::ltr(&crate::shell::shorten(from, 80))),
                    )
                    .when_some(problem, |this, why| {
                        this.child(div().text_xs().text_color(t.danger).child(why))
                    })
                    .into_any_element()
            }
            SettingsDialogKind::RemoveTracker { tracker, .. } => {
                let text = fmt(
                    tr("Remove the tracker {tracker} from this torrent? Add trackers can put it back."),
                    &[("tracker", &i18n::ltr(&crate::shell::shorten(tracker, 80)))],
                );
                v_flex()
                    .gap_2()
                    .child(div().text_sm().child(text))
                    .into_any_element()
            }
            SettingsDialogKind::AddPeers { name, input, .. } => {
                let value = input.read(cx).value().to_string();
                let parsed = mdm_core::torrent::parse_peer_lines(&value);
                let problem = match &parsed {
                    Ok(list) if list.is_empty() => {
                        Some(tr("Enter a peer's address and port, one a line").to_owned())
                    }
                    Err(why) => Some(why.clone()),
                    _ => None,
                };
                disabled = problem.is_some();
                let prompt = fmt(
                    tr("Peers to connect to for {name}, one address and port a line:"),
                    &[("name", &i18n::isolate(name))],
                );
                v_flex()
                    .gap_2()
                    .child(div().text_xs().text_color(t.text_secondary).child(prompt))
                    .child(Textarea::new(input).h(rems(8.0)).w_full())
                    .child(note_line(
                        t,
                        tr("Asked at once; forgotten once the torrent engine stops."),
                    ))
                    .when_some(problem, |this, why| {
                        this.child(div().text_xs().text_color(t.danger).child(why))
                    })
                    .into_any_element()
            }
            SettingsDialogKind::BannedPeers { input, .. } => {
                let value = input.read(cx).value().to_string();
                let problem = mdm_core::torrent::parse_banned_lines(&value).err();
                disabled = problem.is_some();
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child(tr("Addresses torrents never connect to, one a line:")),
                    )
                    .child(Textarea::new(input).h(rems(9.0)).w_full())
                    .child(note_line(
                        t,
                        tr("Ban this peer in a torrent's Peers tab adds one. A line taken away is lifted when no torrent is running."),
                    ))
                    .when_some(problem, |this, why| {
                        this.child(div().text_xs().text_color(t.danger).child(why))
                    })
                    .into_any_element()
            }
            SettingsDialogKind::ShareLimits {
                name,
                own,
                ratio_on,
                ratio,
                minutes_on,
                minutes,
                idle_on,
                idle,
                then,
                ..
            } => {
                let own = *own;
                let then_value = *then;
                let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
                let choice = Self::share_limits_choice(
                    own,
                    *ratio_on,
                    &text(ratio),
                    *minutes_on,
                    &text(minutes),
                    *idle_on,
                    &text(idle),
                    then_value,
                );
                let problem = choice.err();
                disabled = problem.is_some();
                let radio = |value: bool, label: String, set: fn(&mut SettingsDialogKind, bool)| {
                    Radio::new(if value {
                        "share-own-true"
                    } else {
                        "share-own-false"
                    })
                        .label(label)
                        .checked(own == value)
                        .on_click(cx.listener(move |this, _: &bool, _window, cx| {
                            if let Some(dialog) = this.surfaces.settings_dialog.as_mut() {
                                set(&mut dialog.kind, value);
                            }
                            cx.notify();
                        }))
                };
                let limit_row = |on: bool,
                                 input: &Entity<InputState>,
                                 label: &'static str,
                                 unit: Option<&'static str>,
                                 icon: fn(&mut SettingsDialogKind, bool)| {
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Checkbox::new(label)
                                .label(tr(label))
                                .checked(on)
                                .disabled(!own)
                                .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
                                    if let Some(dialog) = this.surfaces.settings_dialog.as_mut() {
                                        icon(&mut dialog.kind, *checked);
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Input::new(input)
                                .small()
                                .w(rems(5.0))
                                .disabled(!own || !on),
                        )
                        .when_some(unit, |this, unit| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(if own && on {
                                        t.text_secondary
                                    } else {
                                        t.text_tertiary
                                    })
                                    .child(tr(unit)),
                            )
                        })
                };
                use mdm_core::torrent::ShareEnd;
                let ends = [
                    (ShareEnd::Stop, tr("Stop sharing")),
                    (ShareEnd::Remove, tr("Remove it from the list")),
                    (ShareEnd::RemoveWithFiles, tr("Remove it and its files")),
                ];
                let prompt = fmt(
                    tr("When {name} stops being shared once finished:"),
                    &[("name", &i18n::isolate(name))],
                );
                v_flex()
                    .gap_3()
                    .child(div().text_xs().text_color(t.text_secondary).child(prompt))
                    .child(radio(false, tr("Use the limits in Torrent settings").to_owned(), |kind, v| {
                        if let SettingsDialogKind::ShareLimits { own, .. } = kind {
                            *own = v;
                        }
                    }))
                    .child(radio(true, tr("Its own limits:").to_owned(), |kind, v| {
                        if let SettingsDialogKind::ShareLimits { own, .. } = kind {
                            *own = v;
                        }
                    }))
                    .child(
                        div().pl(rems(1.5)).child(limit_row(
                            *ratio_on,
                            ratio,
                            "Stop at a share ratio of",
                            None,
                            |kind, v| {
                                if let SettingsDialogKind::ShareLimits { ratio_on, .. } = kind {
                                    *ratio_on = v;
                                }
                            },
                        )),
                    )
                    .child(
                        div().pl(rems(1.5)).child(limit_row(
                            *minutes_on,
                            minutes,
                            "Stop after sharing for",
                            Some("minutes"),
                            |kind, v| {
                                if let SettingsDialogKind::ShareLimits { minutes_on, .. } = kind {
                                    *minutes_on = v;
                                }
                            },
                        )),
                    )
                    .child(
                        div().pl(rems(1.5)).child(limit_row(
                            *idle_on,
                            idle,
                            "Stop after sending nothing for",
                            Some("minutes"),
                            |kind, v| {
                                if let SettingsDialogKind::ShareLimits { idle_on, .. } = kind {
                                    *idle_on = v;
                                }
                            },
                        )),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if own { t.text_secondary } else { t.text_tertiary })
                                    .child(tr("When a limit is reached:")),
                            )
                            .child(
                                RadioGroup::horizontal("share-limits-then")
                                    .selected_index(Some(
                                        ends.iter()
                                            .position(|(end, _)| *end == then_value)
                                            .unwrap_or(0),
                                    ))
                                    .disabled(!own)
                                    .children(ends.iter().map(|(_, label)| {
                                        Radio::new(label.to_owned()).label(*label)
                                    }))
                                    .on_click(cx.listener(
                                        |this, ix: &usize, _window, cx| {
                                            let ends = [
                                                ShareEnd::Stop,
                                                ShareEnd::Remove,
                                                ShareEnd::RemoveWithFiles,
                                            ];
                                            if let Some(dialog) =
                                                this.surfaces.settings_dialog.as_mut()
                                                && let SettingsDialogKind::ShareLimits {
                                                    then, ..
                                                } = &mut dialog.kind
                                                && let Some(chosen) = ends.get(*ix)
                                            {
                                                *then = *chosen;
                                            }
                                            cx.notify();
                                        },
                                    )),
                            ),
                    )
                    .when_some(problem, |this, why| {
                        this.child(div().text_xs().text_color(t.danger).child(why))
                    })
                    .into_any_element()
            }
            SettingsDialogKind::ShareLimitsConfirm { name, .. } => {
                let text = fmt(
                    tr("When {name} reaches a share limit, it will be taken off the list and the files MDM made for it deleted from the disk. Files that were already there stay. Do that?"),
                    &[("name", &i18n::isolate(name))],
                );
                v_flex().gap_2().child(div().text_sm().child(text)).into_any_element()
            }
            SettingsDialogKind::RenameTorrentFile {
                id,
                index,
                depth,
                old,
                input,
                ..
            } => {
                let value = input.read(cx).value().to_string();
                let problem = self.torrent.as_ref().and_then(|hub| {
                    hub.check_rename(*id, *index, *depth, &value).err()
                });
                disabled = self.torrent.is_none() || problem.is_some();
                let prompt = fmt(
                    tr("New name for {name}:"),
                    &[("name", &i18n::isolate(old))],
                );
                v_flex()
                    .gap_2()
                    .child(div().text_sm().child(prompt))
                    .child(Input::new(input).w_full())
                    .child(match &problem {
                        Some(why) => div()
                            .text_xs()
                            .text_color(t.danger)
                            .child(why.clone())
                            .into_any_element(),
                        None => note_line(
                            t,
                            tr("Renamed on the disk too; the torrent goes on sharing it under the new name."),
                        )
                        .into_any_element(),
                    })
                    .into_any_element()
            }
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
                    .bg(t.scrim)
                    .id("settings-dialog-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_settings_dialog(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(width)
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("settings-dialog", &dialog.focus)
                    .child(div().text_sm().font_semibold().child(title))
                    .child(body)
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("settings-dialog-cancel")
                                    .label(cancel_label.unwrap_or_else(|| tr("Cancel")))
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.close_settings_dialog(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("settings-dialog-ok")
                                    .label(ok_label.unwrap_or_else(|| {
                                        if deleting { tr("Delete") } else { tr("OK") }.to_owned()
                                    }))
                                    .primary()
                                    .disabled(disabled)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.commit_settings_dialog(window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The start check (#2544): asks the helpers' folder off the window's
    /// thread, then shows what is missing. Turned off with "Don't show this
    /// again", it isn't asked.
    pub(crate) fn start_start_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .settings
            .start_checks_off
            .iter()
            .any(|id| id == "helpers")
        {
            return;
        }
        self.ask_start_check(None, false, window, cx);
    }

    fn ask_start_check(
        &mut self,
        folder: Option<PathBuf>,
        still: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let (found, dir) = cx
                .background_executor()
                .spawn(async { mdm_core::startcheck::check_helpers() })
                .await;
            let _ = this.update_in(cx, |shell, window, cx| {
                let folder = dir.or(folder);
                match found {
                    mdm_core::startcheck::Found::Ok(_) | mdm_core::startcheck::Found::Skipped(_) => {
                        if still {
                            shell.close_settings_dialog(window, cx);
                        }
                    }
                    mdm_core::startcheck::Found::Missing(lack) => {
                        let Some((_, text)) =
                            mdm_core::startcheck::explain_helpers(&lack, folder.as_deref())
                        else {
                            return;
                        };
                        let text = if still {
                            format!("{}\n\n{}", text, tr("MDM checked again: it is still so."))
                        } else {
                            text
                        };
                        let kept = matches!(
                            shell.surfaces.settings_dialog.as_ref().map(|d| &d.kind),
                            Some(SettingsDialogKind::StartCheck { dont_show: true, .. })
                        );
                        let focus = cx.focus_handle();
                        window.focus(&focus, cx);
                        shell.surfaces.settings_dialog = Some(SettingsDialog {
                            kind: SettingsDialogKind::StartCheck {
                                text,
                                folder,
                                dont_show: kept,
                            },
                            focus,
                            window: window.window_handle().window_id(),
                        });
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Options → General → "Export to a file...": saves the settings as text
    /// in the file picked (#1891).
    pub(crate) fn export_settings_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = tr("Export settings").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    crate::shell::pick_save_path(&prompt, mdm_core::settingsio::FILE_NAME)
                })
                .await;
            let Some(path) = picked else {
                return;
            };
            let _ = this.update_in(cx, |shell, _window, cx| {
                let title = tr("Export settings");
                let text = mdm_core::settingsio::export(&shell.settings);
                match std::fs::write(&path, text) {
                    Ok(()) => {
                        let file = std::path::Path::new(&path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.clone());
                        shell.show_notification(
                            Notification::info(fmt(
                                tr("Saved to {file}."),
                                &[("file", &data(file))],
                            ))
                            .title(title),
                            cx,
                        );
                    }
                    Err(e) => shell.show_notification(
                        Notification::error(fmt(
                            tr("The settings could not be saved: {error}"),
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

    /// Options → General → "Copy as text": puts the settings on the clipboard.
    pub(crate) fn copy_settings_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let title = tr("Export settings");
        let text = mdm_core::settingsio::export(&self.settings);
        let copied = arboard::Clipboard::new()
            .ok()
            .is_some_and(|mut clipboard| clipboard.set_text(text).is_ok());
        if copied {
            self.show_notification(
                Notification::info(tr(
                    "Copied. Paste them in the other MDM with Paste text.",
                ))
                .title(title),
                cx,
            );
        } else {
            self.show_notification(
                Notification::error(tr("The clipboard is busy: try again.")).title(title),
                cx,
            );
        }
        let _ = cx;
    }

    /// Options → General → "Import from a file...": reads the file picked and
    /// shows what it would change (#1891).
    pub(crate) fn import_settings_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = tr("Import settings").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let path = crate::shell::pick_import_file(&prompt)?;
                    Some(mdm_core::settingsio::read_file(std::path::Path::new(&path)))
                })
                .await;
            let Some(result) = picked else {
                return;
            };
            let _ = this.update_in(cx, |shell, window, cx| {
                let title = tr("Import settings");
                match result {
                    Ok(text) => shell.start_import_text(text, window, cx),
                    Err(e) => shell.show_notification(
                        Notification::error(fmt(
                            tr("The file could not be read: {error}"),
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

    /// Options → General → "Paste text": reads settings copied from another
    /// MDM on the clipboard.
    pub(crate) fn paste_settings_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match crate::shell::read_clipboard() {
            Some(text) if !text.trim().is_empty() => self.start_import_text(text, window, cx),
            _ => {
                let title = tr("Import settings");
                self.show_notification(
                    Notification::error(tr(
                        "The clipboard holds no text. Copy the settings first.",
                    ))
                    .title(title),
                    cx,
                );
            }
        }
    }

    /// Takes the text an import came from, works out what it changes and shows
    /// the review; says so when nothing would or the text isn't settings.
    pub(crate) fn start_import_text(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = tr("Import settings");
        let incoming = match mdm_core::settingsio::read(&text) {
            Ok(incoming) => incoming,
            Err(refused) => {
                self.show_notification(
                    Notification::error(refused.text()).title(title),
                    cx,
                );
                return;
            }
        };
        let review = mdm_core::settingsio::review(&self.settings, &incoming);
        if review.is_empty() {
            self.show_notification(
                Notification::info(tr("These settings are already the same here.")).title(title),
                cx,
            );
            return;
        }
        let ticked = review.changes.iter().map(|c| !c.unreadable).collect();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::Import {
                incoming,
                changes: review.changes,
                ticked,
                scroll: ScrollHandle::default(),
            },
            focus,
            window: window.window_handle().window_id(),
        });
        cx.notify();
    }

    /// What one helper's card on the Helpers page holds, as the original
    /// window has it: the row's status line, its error when there is one, and
    /// its two buttons — "Use another program..." and the copy MDM downloads.
    /// The card itself (its title and border) is the setting item's around
    /// this, so nothing here draws a second one.
    pub(crate) fn helper_group(
        &self,
        t: &Tokens,
        kind: mdm_core::helpers::HelperKind,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let name = kind.label();
        let info = mdm_core::helpers::status(kind);
        let busy = self.helper_busy == Some(kind);
        let checking = self.helper_checking == Some(kind);
        // Whether MDM downloads a copy of its own here: yt-dlp almost
        // everywhere, Node.js on the systems it builds for, gallery-dl not on
        // macOS nor Linux on ARM, ffmpeg on Windows only. Elsewhere the
        // person's package manager installs it, and "Use another program..."
        // takes that copy.
        let has_own = mdm_core::helpers::can_install(kind);
        // What MDM's own copy is to this row: the button says "Install yt-dlp"
        // only where there is no program at all.
        let own = OwnButton::of(
            info.as_ref().is_some_and(|info| info.chosen),
            info.as_ref().map(|info| match kind {
                mdm_core::helpers::HelperKind::JsRuntime => info.earlier_copy,
                _ => info.system,
            }),
            has_own,
        );
        let status = helper_status(kind, info.as_ref(), busy, checking);
        let error = self
            .helper_error
            .as_ref()
            .filter(|(which, _)| *which == kind)
            .map(|(_, text)| text.clone());
        v_flex()
            .gap_2()
            .child(div().text_xs().child(status))
            .when_some(error, |this, text| {
                this.child(div().text_xs().text_color(t.danger).child(text))
            })
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .px_3()
                            .h(rems(1.625))
                            .flex()
                            .items_center()
                            .rounded(layout::RADIUS_MD)
                            .border_1()
                            .border_color(t.border)
                            .text_xs()
                            .text_color(if busy || checking {
                                t.text_tertiary
                            } else {
                                t.text_secondary
                            })
                            .id(ElementId::Name(format!("helper-pick-{name}").into()))
                            .when(!busy && !checking, |this| {
                                this.on_click(cx.listener(
                                    move |_this, _: &ClickEvent, window, cx| {
                                        // The system's own dialog, then the check
                                        // that the program picked answers as this
                                        // helper: both start programs, so neither
                                        // runs on the window's thread (yt-dlp's
                                        // own build takes a moment to print its
                                        // version).
                                        let prompt =
                                            fmt(tr("Choose {name}"), &[("name", tr(name))]);
                                        cx.spawn_in(window, async move |this, cx| {
                                            let picked = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    crate::shell::pick_program_file(&prompt)
                                                })
                                                .await;
                                            let Some(path) = picked else {
                                                // Cancelled: nothing to say.
                                                this.update_in(cx, |shell, _window, cx| {
                                                    shell.helper_checking = None;
                                                    cx.notify();
                                                })
                                                .ok();
                                                return;
                                            };
                                            this.update_in(cx, |shell, _window, cx| {
                                                shell.helper_checking = Some(kind);
                                                shell.helper_error = None;
                                                cx.notify();
                                            })
                                            .ok();
                                            let result = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    mdm_core::helpers::choose_program(
                                                        kind,
                                                        std::path::Path::new(&path),
                                                    )
                                                })
                                                .await;
                                            this.update_in(cx, |shell, _window, cx| {
                                                shell.helper_checking = None;
                                                // Its version is what the row
                                                // then shows: the original says
                                                // nothing else.
                                                shell.helper_error =
                                                    result.err().map(|why| (kind, why));
                                                cx.notify();
                                            })
                                            .ok();
                                        })
                                        .detach();
                                    },
                                ))
                            })
                            .child(tr("Use another program...")),
                    )
                    .child(
                        div()
                            .px_3()
                            .h(rems(1.625))
                            .flex()
                            .items_center()
                            .rounded(layout::RADIUS_MD)
                            .bg(if own == OwnButton::Off || busy || checking {
                                t.neutral_soft
                            } else {
                                t.accent
                            })
                            .text_color(if own == OwnButton::Off || busy || checking {
                                t.text_tertiary
                            } else {
                                t.accent_fg
                            })
                            .id(ElementId::Name(format!("helper-own-{name}").into()))
                            .when(own != OwnButton::Off && !busy && !checking, |this| {
                                this.on_click(cx.listener(
                                    move |this, _: &ClickEvent, _window, cx| {
                                        let Some(hub) = &this.video else { return };
                                        this.helper_error = None;
                                        match own {
                                            // Back from the person's own program:
                                            // MDM's own comes where nothing is
                                            // left, as the button said.
                                            OwnButton::Forget => {
                                                match hub.forget_helper(kind) {
                                                    Ok(()) => {
                                                        if has_own
                                                            && mdm_core::helpers::status(kind)
                                                                .is_none()
                                                        {
                                                            this.helper_busy = Some(kind);
                                                            hub.install_helper(
                                                                kind,
                                                                &this.settings.proxy,
                                                            );
                                                        }
                                                    }
                                                    Err(why) => {
                                                        this.helper_error = Some((kind, why))
                                                    }
                                                }
                                            }
                                            OwnButton::Install | OwnButton::Replace => {
                                                this.helper_busy = Some(kind);
                                                hub.install_helper(kind, &this.settings.proxy);
                                            }
                                            OwnButton::Off => {}
                                        }
                                        cx.notify();
                                    },
                                ))
                            })
                            .child(own.label(kind)),
                    ),
            )
    }

    fn persist_debrid(&mut self) {
        self.debrid
            .set_accounts(&self.settings.debrid_accounts, &self.settings.proxy);
        self.persist_settings();
    }

    fn add_site_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let site = self.login_site.read(cx).value().to_string();
        let user = self.login_user.read(cx).value().to_string();
        let password = self.login_password.read(cx).value().to_string();
        if site.trim().is_empty() || user.is_empty() {
            self.general_note = tr("Fill in the site and user.").to_string();
            cx.notify();
            return;
        }
        self.settings
            .site_logins
            .push(mdm_core::credentials::SiteLogin {
                site,
                user,
                password,
            });
        self.login_site
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.login_user
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.login_password
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.persist_settings();
        cx.notify();
    }

    fn remove_site_login(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.settings.site_logins.len() {
            self.settings.site_logins.remove(ix);
            self.persist_settings();
            cx.notify();
        }
    }

    fn toggle_debrid(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(account) = self.settings.debrid_accounts.get_mut(ix) {
            account.enabled = !account.enabled;
            self.persist_debrid();
            cx.notify();
        }
    }

    fn remove_debrid(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.settings.debrid_accounts.len() {
            self.settings.debrid_accounts.remove(ix);
            self.persist_debrid();
            cx.notify();
        }
    }

    fn add_debrid_key(&mut self, cx: &mut Context<Self>) {
        use mdm_core::debrid::{Credential, ServiceKind};
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        let secret = self.debrid_secret.read(cx).value().to_string();
        let credential = if service.signs_in_with_password() {
            let (user, password) = secret.split_once(':').unwrap_or((&secret, ""));
            Credential::Login {
                user: user.into(),
                password: password.into(),
            }
        } else {
            Credential::Token { token: secret }
        };
        let id = self.settings.next_debrid_id();
        self.debrid.check_pasted(id, service, credential);
        self.debrid_note = tr("Asking the service...").to_string();
        cx.notify();
    }

    fn debrid_by_code(&mut self, cx: &mut Context<Self>) {
        use mdm_core::debrid::ServiceKind;
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        if !service.signs_in_by_code() {
            self.debrid_note = tr("This service signs in with its API key.").to_string();
            cx.notify();
            return;
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.debrid
            .sign_in_by_code(self.settings.next_debrid_id(), service, stop);
        cx.notify();
    }
}


#[cfg(test)]
mod tests {
    use super::category_name_taken;

    #[test]
    fn a_name_another_category_has_is_taken() {
        let settings = mdm_core::settings::Settings::default();
        assert!(category_name_taken(&settings, "video", None));
        // The category being edited may keep its own name.
        assert!(!category_name_taken(&settings, "video", Some("video")));
        assert!(!category_name_taken(&settings, "", None));
        assert!(!category_name_taken(&settings, "a name nobody has", None));
    }
}

