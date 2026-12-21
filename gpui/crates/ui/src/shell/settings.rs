//! The settings views: three columns (sections, page, content) and every
//! page's controls. A submodule of the shell, so it reads and writes the same
//! [`Shell`] state as the list without owning a second window.
//!
//! Methods here are `impl Shell` in another module of the same crate; they
//! read and write the same Shell fields as the ones left behind.

use std::path::PathBuf;

use super::{Route, Section, Shell, SiteRuleInputs, data, field};
use crate::theme::{Tokens, layout};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::base::input::{InputEvent, InputState, TextareaState};
use gpui_kit_modern::components::button::Button;
use gpui_kit_modern::components::checkbox::Checkbox;
use gpui_kit_modern::components::input::{TextArea as Textarea, TextInput as Input};
use super::notify::Notification;
use gpui_kit_modern::components::radio::{Radio, RadioGroup};
use gpui_kit_modern::components::settings::{
    SelectIndex, SettingGroup, SettingItem, SettingPage, Settings as ModernSettings,
};
use gpui_kit_modern::components::scroll::scrollbar_overlay;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
// The look-up is `tr`, not `t`: in this crate `t` is the theme's tokens.
use mdm_core::Category;
use mdm_core::i18n::{self, fmt, t as tr, tc};
use mdm_core::settings::ProxyMode;

mod choices;
mod items;
mod simplified;
mod siterules;
pub(crate) use simplified::SimpleTab;

// The page's own building blocks, for the pages that stayed here.
pub(crate) use items::*;

/// A quiet hint under a dialog's box.
fn note_line(t: &Tokens, text: &str) -> impl IntoElement {
    div().text_xs().text_color(t.text_tertiary).child(text.to_owned())
}

pub(crate) fn setting_group(
    t: &Tokens,
    title: &'static str,
    control: impl IntoElement,
) -> impl IntoElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .p_4()
        .rounded(layout::RADIUS_XL)
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .child(div().font_semibold().child(title))
        .child(div().w_full().min_w_0().child(control))
}

/// Options → File types / Save to: the two dialogs the original opens from
/// "Edit list ..." and "New / Edit...". Their fields are read when OK is
/// pressed, so no subscription is needed while they are up.
pub(crate) struct SettingsDialog {
    pub(crate) kind: SettingsDialogKind,
    pub(crate) focus: FocusHandle,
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
    /// The sidebar's category right-click, as the original's Categories menu.
    #[allow(dead_code)]
    pub(crate) fn category_menu_do(
        &mut self,
        action: super::CategoryAction,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            super::CategoryAction::Browse => {
                let folder = save_category_folder(&self.settings, &key);
                crate::shell::open_with(std::path::Path::new(&folder), false);
            }
            super::CategoryAction::Properties => self.open_category_edit(&key, window, cx),
            super::CategoryAction::Add => self.open_category_edit("", window, cx),
            super::CategoryAction::Delete => self.open_category_delete(&key, window, cx),
        }
        cx.notify();
    }

    /// Properties (`key` is a category) and Add category (`key` empty): the
    /// original's category dialog, fields filled from `key`.
    #[allow(dead_code)]
    pub(crate) fn open_category_edit(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editing = (!key.is_empty()).then(|| key.to_owned());
        let name = editing
            .as_deref()
            .map(|key| save_category_label(&self.settings, key))
            .unwrap_or_default();
        let types = editing
            .as_deref()
            .map(|key| category_types_text(&self.settings, key))
            .unwrap_or_default();
        let sites = editing
            .as_deref()
            .map(|key| category_sites_text(&self.settings, key))
            .unwrap_or_default();
        let folder = editing
            .as_deref()
            .map(|key| save_category_folder(&self.settings, key))
            .unwrap_or_else(|| self.settings.save_to.display().to_string());

        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let types = cx.new(|cx| InputState::new(window, cx).default_value(types));
        let sites = cx.new(|cx| InputState::new(window, cx).default_value(sites));
        let folder = cx.new(|cx| InputState::new(window, cx).default_value(folder));

        // OK greys while the name is empty or another category's, so typing
        // has to repaint the dialog.
        let subscription = cx.subscribe_in(
            &name,
            window,
            |_: &mut Self, _: &Entity<InputState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        );
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::CategoryEdit {
                key: editing,
                name,
                types,
                sites,
                folder,
                _subscription: subscription,
            },
            focus,
        });
        cx.notify();
    }

    /// Ask before deleting a category, as the original does.
    #[allow(dead_code)]
    pub(crate) fn open_category_delete(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = save_category_label(&self.settings, key);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::CategoryDelete {
                key: key.to_owned(),
                label,
                remove_downloads: false,
            },
            focus,
        });
        cx.notify();
    }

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
        });
        cx.notify();
    }

    /// The title of a dialog opened for `kind`, then focused like the others.
    fn show_settings_dialog(&mut self, kind: SettingsDialogKind, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        self.surfaces.settings_dialog = Some(SettingsDialog { kind, focus });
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
        self.show_settings_dialog(kind(input, vec![sub]), cx);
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
        cx: &mut Context<Self>,
    ) {
        self.show_settings_dialog(
            SettingsDialogKind::RemoveTracker {
                id,
                tracker: tracker.to_owned(),
            },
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

    /// Add torrent → Excluded names... (#2696): the file names whose files
    /// start unticked in every torrent added from now on.
    pub(crate) fn open_excluded_names(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.settings.torrent_excluded.join("\n");
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&value, window, cx);
            state
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::ExcludedNames { input },
            focus,
        });
        cx.notify();
    }

    /// Options → General → "Keys...": the original's one switch, and what the
    /// Alt key does.
    pub(crate) fn open_keys_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.surfaces.settings_dialog = Some(SettingsDialog {
            kind: SettingsDialogKind::Keys {
                opened: self.settings.capture_opened,
            },
            focus,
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
                    .w(rems(if editing { 32.0 } else { 28.0 }))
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
        });
        cx.notify();
    }

    /// The settings window: gpui-kit's Settings component supplies the
    /// section sidebar, search and group framing. Each Section is one page;
    /// its existing view is rendered through the Shell entity so every button
    /// and field keeps its listener.
    pub(crate) fn settings(
        &self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.settings.simple_settings {
            return self.simplified_settings(cx);
        }
        let shell = cx.entity();
        let select_shell = cx.entity();
        let selected = Section::ALL.iter().position(|s| *s == section).unwrap_or(0);
        let proxy_mode = self.settings.proxy.mode;
        let pages = Section::ALL.into_iter().map(|which| {
            let entity = shell.clone();
            let items = if which == Section::General {
                general_items(entity.clone())
            } else {
                let mut all = simple_items(which, entity.clone());
                all.extend(complex_items(
                    which,
                    entity.clone(),
                    proxy_mode,
                    save_category_label(&self.settings, &self.save_category),
                    &self.save_category,
                ));
                all
            };
            if !items.is_empty() {
                return SettingPage::new(which.label())
                    .groups(items.into_iter().map(|item| SettingGroup::new().item(item)));
            }
            let fallback_entity = entity.clone();
            SettingPage::new(which.label()).group(
                SettingGroup::new().item(
                    SettingItem::render(move |_options, _window, app| {
                        app.update_entity(&fallback_entity, |shell, cx| {
                            let t = shell.tokens();
                            shell.page(&t, which, cx).into_any_element()
                        })
                    })
                    .keywords(
                        std::iter::once(which.label())
                            .chain(section_keywords(which).into_iter())
                            .collect::<Vec<_>>(),
                    ),
                ),
            )
        });
        let settings = ModernSettings::new("mdm-settings")
            .pages(pages)
            .selected_index(SelectIndex {
                page_ix: selected,
                group_ix: None,
            })
            .search_input(&self.section_search)
            .query(self.section_query.clone())
            .on_select(move |ix, _window, app| {
                if let Some(section) = Section::ALL.get(ix).copied() {
                    let shell = select_shell.clone();
                    let _ = shell.update(app, |shell, cx| {
                        shell.go(Route::Settings(section), cx);
                    });
                }
            });
        gpui_kit::RenderOnce::render(settings, window, cx).into_any_element()
    }
    pub(crate) fn page(&self, t: &Tokens, section: Section, cx: &mut Context<Self>) -> AnyElement {
        // Only the pages whose view is a list (logins, accounts, remote) come
        // here: every other page is built from setting items.
        match section {
            Section::Logins => self.logins_page(t, cx),
            Section::Accounts => self.accounts_page(t, cx),
            Section::Remote => self.remote_page(t, cx),
            _ => v_flex()
                .gap_4()
                .child(setting_group(t, section.label(), div().child("")))
                .into_any_element(),
        }
    }
    /// Remote control and the automation API. Both are off by default: the
    /// first opens a local-network listener, the second lets local programs
    /// list and change downloads.
    pub(crate) fn remote_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let api = self.on_off_choice(
            t,
            "automation-api",
            tr("Allow local programs to control downloads"),
            self.settings.automation_api,
            cx,
            |this, on| {
                this.settings.automation_api = on;
                this.persist_settings();
            },
        );
        let remote = self.on_off_choice(
            t,
            "remote-on",
            tr("Let phones and computers on the local network control MDM"),
            self.settings.remote_on,
            cx,
            |this, on| {
                this.settings.remote_on = on;
                this.persist_settings();
            },
        );
        let mut page = v_flex().gap_4();
        page = page.child(setting_group(t, tr("Automation API"), api));
        page = page.child(setting_group(
            t,
            tr("Remote control"),
            v_flex()
                .gap_2()
                .child(remote)
                .child(self.text_field(t, tr("Port"), &self.remote_port))
                .child(self.text_field(t, tr("Listen on:"), &self.remote_listen))
                .child(field(t, tr("Status"), self.remote_status.clone()))
                .child(field(
                    t,
                    tr("Address"),
                    if self.remote_urls.is_empty() {
                        tr("Not listening").to_string()
                    } else {
                        self.remote_urls.join("\n")
                    },
                ))
                .when_some(self.remote_fingerprint.clone(), |this, fp| {
                    this.child(field(t, tr("Certificate (SHA-256)"), fp))
                }),
        ));
        let pair_enabled = self.settings.remote_on;
        let mut pair_group = v_flex().gap_2().child(
            Button::new("remote-pair")
                .label(tr("Pair a device"))
                .small()
                .disabled(!pair_enabled)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    mdm_core::remote::start_pairing();
                    this.poll_pair(cx);
                })),
        );
        if let Some((code, minutes)) = &self.pair_code {
            pair_group = pair_group
                .child(div().text_2xl().font_semibold().child(data(code)))
                .child(div().text_xs().text_color(t.text_tertiary).child(fmt(
                    tr("Waiting for the device. The code works for {time}."),
                    &[("time", &format!("{minutes}:00"))],
                )));
        }
        if !self.pair_note.is_empty() {
            pair_group = pair_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(self.pair_note.clone()),
            );
        }
        for device in &self.remote_devices {
            let id = device.id.clone();
            pair_group = pair_group
                .child(field(
                    t,
                    tr("Device"),
                    format!("{} · {}", device.name, id),
                ))
                .child(
                    Button::new(ElementId::Name(format!("remote-forget-{id}").into()))
                        .label(tc("extension", "Forget"))
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            mdm_core::remote::remove_device(&id);
                            this.pair_note = tr("Device forgotten.").to_string();
                            cx.notify();
                        })),
                );
        }
        page = page.child(setting_group(t, tr("Paired devices"), pair_group));
        // Send to device: another MDM we give downloads to, and the ones
        // announced on the local network waiting to be paired with.
        let mut send_group = v_flex().gap_2();
        let peers = mdm_core::remote::peers();
        if peers.is_empty() {
            send_group = send_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("No paired device to send to.")),
            );
        }
        for peer in peers {
            let id = peer.id.clone();
            let name = peer.name.clone();
            let url = peer.url.clone();
            send_group = send_group
                .child(field(t, tr("Device"), format!("{name} · {url}")))
                .child(
                    Button::new(ElementId::Name(format!("sendto-forget-{id}").into()))
                        .label(tc("extension", "Forget"))
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            mdm_core::remote::forget_peer(&id);
                            this.pair_note = tr("Device forgotten.").to_string();
                            cx.notify();
                        })),
                );
        }
        for device in mdm_core::remote::found() {
            let address = device.urls.into_iter().next().unwrap_or_default();
            if address.is_empty() {
                continue;
            }
            let name = device.name;
            let fill = address.clone();
            send_group = send_group.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().text_xs().child(name))
                    .child(
                        Button::new(ElementId::Name(format!("sendto-use-{address}").into()))
                            .label(tr("Use address"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.sendto_address.update(cx, |input, cx| {
                                    input.set_value(&fill, window, cx);
                                });
                                cx.notify();
                            })),
                    ),
            );
        }
        send_group = send_group
            .child(self.text_field(t, tr("Address"), &self.sendto_address))
            .child(self.text_field(t, tr("Pairing code"), &self.sendto_code))
            .child(
                Button::new("sendto-pair")
                    .label(tr("Pair with this device"))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        let address = this.sendto_address.read(cx).value().to_string();
                        let code = this.sendto_code.read(cx).value().to_string();
                        if !address.trim().is_empty() && !code.trim().is_empty() {
                            this.cli_pairing = mdm_core::remote::pair_with(&address, &code);
                            this.cli_paired = Some(tr("Pairing...").to_string());
                        }
                        cx.notify();
                    })),
            )
            .child(self.text_field(t, tr("Send to device"), &self.sendto_device))
            .child(self.text_field(t, tr("Address to send"), &self.sendto_link))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("sendto-selected")
                            .label(tr("Send selected downloads"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                let device = this.sendto_device.read(cx).value().to_string();
                                this.send_selection(&device, cx);
                            })),
                    )
                    .child(
                        Button::new("sendto-link")
                            .label(tr("Send this link"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                let device = this.sendto_device.read(cx).value().to_string();
                                let url = this.sendto_link.read(cx).value().to_string();
                                if device.trim().is_empty() || url.trim().is_empty() {
                                    return;
                                }
                                if let Some(peer) =
                                    mdm_core::remote::peers().into_iter().find(|p| {
                                        p.id == device || p.name.eq_ignore_ascii_case(&device)
                                    })
                                {
                                    this.send_task_to_url(&url, &peer.id);
                                }
                                cx.notify();
                            })),
                    ),
            );
        if let Some(note) = &self.cli_paired {
            send_group = send_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(note.clone()),
            );
        }
        if !self.pair_note.is_empty() {
            send_group = send_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(self.pair_note.clone()),
            );
        }
        page = page.child(setting_group(t, tr("Send to device"), send_group));
        let (aria2_state, aria2_ok) = mdm_core::aria2::status();
        let aria2_on = self.on_off_choice(
            t,
            "aria2-on",
            tr("Answer aria2 RPC calls"),
            self.settings.aria2_on,
            cx,
            |this, on| {
                this.settings.aria2_on = on;
                this.persist_settings();
            },
        );
        let aria2_network = self.on_off_choice(
            t,
            "aria2-network",
            tr("Also listen on the local network"),
            self.settings.aria2_network,
            cx,
            |this, on| {
                this.settings.aria2_network = on;
                this.persist_settings();
            },
        );
        let aria2_pages = self.on_off_choice(
            t,
            "aria2-pages",
            tr("Allow web pages to call it"),
            self.settings.aria2_pages,
            cx,
            |this, on| {
                this.settings.aria2_pages = on;
                this.persist_settings();
            },
        );
        page.child(setting_group(
            t,
            tr("aria2 RPC"),
            v_flex()
                .gap_2()
                .child(aria2_on)
                .child(self.text_field(t, tr("Port"), &self.aria2_port))
                .child(self.text_field(t, tr("Secret token"), &self.aria2_token))
                .child(
                    Button::new("aria2-new-secret")
                        .label(tr("New secret"))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            let secret = mdm_core::aria2::new_secret();
                            this.settings.aria2_token = secret.clone();
                            this.aria2_token.update(cx, |input, cx| {
                                input.set_value(&secret, window, cx);
                            });
                            this.persist_settings();
                            cx.notify();
                        })),
                )
                .child(aria2_network)
                .child(aria2_pages)
                .child(
                    div()
                        .text_xs()
                        .text_color(if aria2_ok { t.text_tertiary } else { t.danger })
                        .child(aria2_state),
                )
                .child(field(t, tr("Address"), mdm_core::aria2::url())),
        ))
        .into_any_element()
    }

    /// One labelled text field on a settings page.
    fn text_field(
        &self,
        t: &Tokens,
        label: &'static str,
        input: &Entity<InputState>,
    ) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(div().text_xs().text_color(t.text_tertiary).child(label))
            .child(Input::new(input).small().w_full())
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

    /// Sites Logins: saved site→user/password entries, and a row to add one.
    pub(crate) fn logins_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = self
            .settings
            .site_logins
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().text_xs().child(entry.site.clone()))
                    .child(
                        div()
                            .w(rems(7.0))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(entry.user.clone()),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("login-del-{ix}").into()))
                            .label(tr("Remove"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_site_login(ix, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        // Options → Sites Logins → Cookies for video sites (#229, #2691): Off,
        // one browser's cookies (with an optional profile), or the person's
        // own cookie file. The helpers read them when the browser's extension
        // passed none; the file is only ever read.
        let browsers = mdm_tools::proc::cookie_browsers();
        let choice = self.settings.video_cookies.clone();
        let from_file = choice == mdm_core::settings::VIDEO_COOKIES_FILE;
        let mut cookie_choice = h_flex().gap_1().flex_wrap();
        cookie_choice = cookie_choice.child(
            Button::new("cookie-off")
                .small()
                .selected(choice.is_empty())
                .label(tr("Off"))
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.settings.video_cookies.clear();
                    this.persist_settings();
                    cx.notify();
                })),
        );
        for browser in &browsers {
            let name = *browser;
            cookie_choice = cookie_choice.child(
                Button::new(ElementId::Name(format!("cookie-browser-{name}").into()))
                    .small()
                    .selected(choice == name)
                    .label(mdm_core::settings::cookie_browser_label(name))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.settings.video_cookies = name.to_owned();
                        this.persist_settings();
                        cx.notify();
                    })),
            );
        }
        cookie_choice = cookie_choice.child(
            Button::new("cookie-from-file")
                .small()
                .selected(from_file)
                .label(tr("From a file:"))
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.settings.video_cookies =
                        mdm_core::settings::VIDEO_COOKIES_FILE.to_owned();
                    this.persist_settings();
                    cx.notify();
                })),
        );
        let mut cookie_body = v_flex().gap_2().child(cookie_choice);
        if from_file {
            cookie_body = cookie_body
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().min_w_0().child(Input::new(&self.video_cookie_file).w_full()))
                        .child(
                            Button::new("cookie-file-pick")
                                .small()
                                .label(tr("Browse..."))
                                .on_click(cx.listener(
                                    |_this, _: &ClickEvent, window, cx| {
                                        let prompt = tr("Choose the cookie file").to_string();
                                        cx.spawn_in(window, async move |this, cx| {
                                            let picked = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    crate::shell::pick_cookie_file(&prompt)
                                                })
                                                .await;
                                            if let Some(path) = picked {
                                                let _ = this.update_in(cx, |shell, window, cx| {
                                                    shell.video_cookie_file.update(
                                                        cx,
                                                        |state, cx| {
                                                            state.set_value(&path, window, cx)
                                                        },
                                                    );
                                                    shell.settings.video_cookies_file = path;
                                                    shell.persist_settings();
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    },
                                )),
                        ),
                )
                .when(self.settings.video_cookies_file.trim().is_empty(), |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(t.danger)
                            .child(tr("Choose the cookie file: until then, no cookies are used.")),
                    )
                });
        } else if !choice.is_empty() {
            cookie_body = cookie_body.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("From browser:")),
                    )
                    .child(div().flex_1().min_w_0().child(Input::new(&self.video_cookie_profile).w_full())),
            );
        }
        v_flex()
            .gap_4()
            .child(setting_group(
                t,
                tr("User names and passwords for servers/sites"),
                v_flex()
                    .gap_2()
                    .children(rows)
                    .child(self.proxy_input(t, tr("Site/path"), &self.login_site))
                    .child(self.proxy_input(t, tr("User"), &self.login_user))
                    .child(self.proxy_input(t, tr("Password"), &self.login_password))
                    .child(Button::new("login-add").label(tr("New")).small().on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.add_site_login(window, cx);
                        }),
                    )),
            ))
            .child(setting_group(
                t,
                tr("Cookies for video sites"),
                cookie_body,
            ))
            .into_any_element()
    }

    /// The Debrid accounts page: a switch, the accounts, and the add form.
    pub(crate) fn accounts_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        use mdm_core::debrid::ServiceKind;
        let rows = self
            .settings
            .debrid_accounts
            .iter()
            .enumerate()
            .map(|(ix, account)| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().text_xs().child(format!(
                        "{} · {}",
                        account.service.name(),
                        account.user
                    )))
                    .child(
                        div()
                            .w(rems(9.0))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(account.state.clone()),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("debrid-toggle-{ix}").into()))
                            .label(if account.enabled {
                                tr("Turn off")
                            } else {
                                tr("Turn on")
                            })
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.toggle_debrid(ix, cx);
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("debrid-del-{ix}").into()))
                            .label(tr("Remove"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_debrid(ix, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        let state = self.debrid_signin.clone().unwrap_or_default();
        let state_text = match &state {
            mdm_core::debrid::SignInState::Idle => String::new(),
            mdm_core::debrid::SignInState::Starting => {
                tr("Asking the service...").to_string()
            }
            mdm_core::debrid::SignInState::Waiting { code, page, .. } => {
                format!("{} · {code} · {page}", tr("Type this code at:"))
            }
            mdm_core::debrid::SignInState::Checking => tr("Asking the service...").to_string(),
            mdm_core::debrid::SignInState::Done { user, state, .. } => format!("{user}: {state}"),
            mdm_core::debrid::SignInState::Failed(why) => why.clone(),
        };
        v_flex()
            .gap_4()
            .child(setting_group(
                t,
                tr("Debrid service accounts"),
                v_flex()
                    .gap_2()
                    .children(rows)
                    .child(
                        h_flex().gap_1().items_center().children(
                            ServiceKind::ALL
                                .iter()
                                .enumerate()
                                .map(|(ix, kind)| {
                                    Button::new(ElementId::Name(
                                        format!("debrid-service-{ix}").into(),
                                    ))
                                    .label(kind.name())
                                    .small()
                                    .selected(ix == self.debrid_service)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            this.debrid_service = ix;
                                            cx.notify();
                                        },
                                    ))
                                    .into_any_element()
                                })
                                .collect::<Vec<_>>(),
                        ),
                    )
                    .child(self.proxy_input(t, tr("API key or user:password"), &self.debrid_secret))
                    .child(self.proxy_input(t, tr("Account name (optional)"), &self.debrid_user))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("debrid-check")
                                    .label(tr("Check and add"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.add_debrid_key(cx);
                                    })),
                            )
                            .child(
                                Button::new("debrid-code")
                                    .label(tr("Sign in in the browser"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.debrid_by_code(cx);
                                    })),
                            ),
                    )
                    .child(div().text_xs().text_color(t.text_tertiary).child(format!(
                        "{} {}",
                        service.token_page(),
                        state_text
                    )))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(self.debrid_note.clone()),
                    ),
            ))
            .into_any_element()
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
