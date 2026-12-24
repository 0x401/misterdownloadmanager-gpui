//! Everything that floats above the window: the Add sheet, and the checksum and
//! trash dialogs.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit_modern::components::button::Button;
use gpui_kit_modern::components::checkbox::Checkbox;
use super::notify::Notification;
use gpui_kit::base::input::{InputEvent, InputState, TextareaState};
use gpui_kit_modern::components::input::{TextArea as Textarea, TextInput as Input};
use gpui_kit_modern::components::radio::{Radio, RadioGroup};
use gpui_kit_modern::components::toggle::{Toggle, ToggleGroup};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::Icon;
use gpui_kit_modern::components::input::{Input as ModernInput, Textarea as ModernTextarea};
use mdm_core::i18n::{self, fmt, t as tr, tn};

use crate::theme::{Tokens, layout};

use super::controls::*;
use super::*;

/// A playlist's title becomes one folder under Save to, made safe by the
/// engine's own name rule (`mdm_engine::naming::sanitize`), capped at 120
/// characters so a long title stays one folder component.
fn sanitize_folder(title: &str) -> String {
    if title.trim().trim_matches(['.', ' ']).is_empty() {
        return "playlist".to_owned();
    }
    let name = mdm_engine::naming::sanitize(title);
    let name: String = name.chars().take(120).collect();
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() {
        "playlist".to_owned()
    } else {
        name.to_owned()
    }
}

/// Recognise a torrent before anything is written to the download list. A
/// local path is accepted the same way as a file URL, like upstream's dialog.
fn torrent_source(url: &str) -> Option<mdm_core::torrent::Source> {
    mdm_core::torrent::Source::magnet(url)
        .or_else(|| mdm_core::torrent::TorrentHub::file_source(url))
}

pub(crate) fn is_torrent_link(url: &str) -> bool {
    torrent_source(url).is_some()
}

/// Whether a link is an image gallery's page, by the original's own list
/// (`mdm_tools::pages::is_gallery_page`: Wikimedia Commons, Flickr, DeviantArt,
/// ArtStation, Imgur, Pixiv, Pinterest, Danbooru, Tumblr, Bluesky…). gallery-dl
/// downloads its pictures, as the original's "Download a gallery" window does;
/// a picture's own address is a file, not a gallery.
pub(crate) fn is_gallery_link(url: &str) -> bool {
    mdm_core::address::parse_address(url).is_ok_and(|url| mdm_tools::pages::is_gallery_page(&url))
}

/// The links in the new-task textarea: one per line (or separated by
/// spaces), only the tokens that look like addresses. With no address at all
/// the trimmed text is kept as one token so a typed bad link reaches the
/// engine's own refusal instead of being silently dropped.
pub(crate) fn add_link_list(text: &str) -> Vec<String> {
    let mut links: Vec<String> = text
        .split_whitespace()
        .filter(|token| looks_like_link(token))
        .map(str::to_owned)
        .collect();
    if links.is_empty() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            links.push(trimmed.to_owned());
        }
    }
    links
}

/// The tiny file-type label the new-task table prints next to a file name.
pub(crate) fn preview_type(name: &str) -> String {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.trim())
        .filter(|ext| !ext.is_empty() && ext.len() <= 6 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("");
    if ext.is_empty() {
        "-".to_owned()
    } else {
        ext.to_ascii_lowercase()
    }
}

/// The file-kind chip a torrent's file belongs to in the BT file list.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TorrentKind {
    #[default]
    All,
    Video,
    Music,
    Image,
    Other,
}

impl TorrentKind {
    fn of(path: &str) -> Self {
        let ext = path
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "rmvb" | "rm" | "ts" | "m2ts" | "3gp" | "m3u8" | "vob" => TorrentKind::Video,
            "mp3" | "flac" | "wav" | "aac" | "m4a" | "ogg" | "opus" | "wma" | "ape" | "alac"
            | "aiff" | "dsf" => TorrentKind::Music,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "svg" | "tif"
            | "tiff" | "ico" | "raw" | "psd" => TorrentKind::Image,
            _ => TorrentKind::Other,
        }
    }

    fn matches(self, path: &str) -> bool {
        self == TorrentKind::All || TorrentKind::of(path) == self
    }
}

/// Thunder's byte labels in the new-task dialogs: two decimals in KB and
/// above (1.56 GB, 313.01 GB), "0 KB" for nothing.
fn thunder_size(bytes: u64) -> String {
    if bytes == 0 {
        return "0 KB".to_owned();
    }
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    // Thunder counts KB/MB/GB in decimal hundreds, not 1024s (a 1.56 GB
    // row is the same file as our binary 1.45 GiB).
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// The Thunder fic_* icon for a torrent file path (same mapping as the list).
fn torrent_file_icon(path: &str) -> &'static str {
    super::downloads::list::icon_for_name(path).unwrap_or(crate::assets::icon::FIC_UNKNOWN)
}

/// The square tick Thunder's new-task / BT dialogs draw: blue filled with a
/// white check, outlined when active and unchecked, grey when disabled.
fn thunder_check_square(checked: bool, enabled: bool, t: &Tokens) -> AnyElement {
    let mut square = div()
        .w(px(18.))
        .h(px(18.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .justify_center();
    if checked {
        square = square.bg(t.dialog_accent).child(
            Icon::new(IconName::Check)
                .with_size(px(12.))
                .text_color(t.accent_fg),
        );
    } else if enabled {
        square = square
            .bg(t.surface)
            .border_1()
            .border_color(t.dialog_border);
    } else {
        square = square.bg(t.dialog_disabled_field);
    }
    square.into_any_element()
}

fn torrent_status(_status: &mdm_core::torrent::LookupStatus) -> String {
    // Upstream shows one line while a magnet's file list is looked up; the
    // peer counts it keeps for the Peers tab are not part of it.
    tr("Looking for peers...").to_owned()
}

/// Upstream's sentence when its torrent session can't start, with the
/// engine's reason (or "unknown" when there is none to quote).
pub(crate) fn torrent_start_failure(hub: Option<&mdm_core::torrent::TorrentHub>) -> String {
    let why = hub
        .and_then(|hub| hub.start_error())
        .unwrap_or_else(|| tr("unknown").to_owned());
    fmt(
        tr("torrents could not start: {error}"),
        &[("error", &why)],
    )
}

/// The type a video's file gets here (#2667): the choice's own, or `mkv`
/// when the MKV is chosen and can be one (a video, with the ffmpeg that moves
/// its streams).
pub(crate) fn saved_ext_for(
    q: &mdm_core::video::Quality,
    container: mdm_core::video::VideoContainer,
) -> String {
    let ffmpeg = mdm_core::helpers::status(mdm_core::helpers::HelperKind::Ffmpeg).is_some();
    mdm_core::video::saved_ext(q, mdm_core::video::container_for(q, container, ffmpeg))
}

/// The video lookup's ticked quality indexes. A sheet whose ticks were not
/// filled yet stands for the best quality the lookup picked.
pub(crate) fn selected_video_indices(
    lookup: &mdm_core::video::Lookup,
    sheet: &AddSheet,
) -> Vec<usize> {
    if lookup.qualities.is_empty() {
        return Vec::new();
    }
    if sheet.video_checked.len() != lookup.qualities.len() {
        let index = sheet
            .quality_index
            .unwrap_or(0)
            .min(lookup.qualities.len() - 1);
        return vec![index];
    }
    lookup
        .qualities
        .iter()
        .enumerate()
        .filter(|(index, _)| sheet.video_checked.get(*index).copied().unwrap_or(false))
        .map(|(index, _)| index)
        .collect()
}

/// One row of the video picker's file table: one of the page's streams, its
/// picture, or one subtitle language.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum VideoRow {
    Quality(usize),
    Cover,
    Subtitle(usize),
}

/// Whether a row of the video picker's table is ticked. Ticks not filled yet
/// stand for the best quality the lookup picked.
pub(crate) fn video_row_checked(
    sheet: &AddSheet,
    lookup: &mdm_core::video::Lookup,
    row: VideoRow,
) -> bool {
    match row {
        VideoRow::Quality(index) => {
            if sheet.video_checked.len() != lookup.qualities.len() {
                return sheet.quality_index.unwrap_or(0) == index;
            }
            sheet.video_checked.get(index).copied().unwrap_or(false)
        }
        VideoRow::Cover => sheet.thumb_checked,
        VideoRow::Subtitle(index) => sheet.subs_checked.get(index).copied().unwrap_or(false),
    }
}

/// Tick or untick a row of the video picker's table, filling ticks that were
/// not filled yet from the best quality the lookup picked.
pub(crate) fn set_video_row(
    sheet: &mut AddSheet,
    lookup: &mdm_core::video::Lookup,
    row: VideoRow,
    on: bool,
) {
    match row {
        VideoRow::Quality(index) => {
            if sheet.video_checked.len() != lookup.qualities.len() {
                sheet.video_checked = vec![false; lookup.qualities.len()];
                let best = sheet
                    .quality_index
                    .unwrap_or(0)
                    .min(lookup.qualities.len().saturating_sub(1));
                if let Some(tick) = sheet.video_checked.get_mut(best) {
                    *tick = true;
                }
            }
            if let Some(tick) = sheet.video_checked.get_mut(index) {
                *tick = on;
            }
        }
        VideoRow::Cover => sheet.thumb_checked = on,
        VideoRow::Subtitle(index) => {
            if sheet.subs_checked.len() != lookup.subtitles.len() {
                sheet.subs_checked = vec![false; lookup.subtitles.len()];
            }
            if let Some(tick) = sheet.subs_checked.get_mut(index) {
                *tick = on;
            }
        }
    }
}

/// The top name after the picker's ticks change: one ticked file is named for
/// its own type (a stream's, the picture's `jpg`, subtitles' `srt`); several
/// are a folder named after the stem, without a type.
pub(crate) fn video_picker_name(
    qualities: &[mdm_core::video::Quality],
    selected: &[usize],
    cover: bool,
    subs: usize,
    current: &str,
    container: mdm_core::video::VideoContainer,
) -> Option<String> {
    let stem = if current.trim().is_empty() {
        "download".to_owned()
    } else {
        file_stem(current)
    };
    match selected.len() + usize::from(cover) + subs {
        0 => None,
        1 => {
            let ext = if let Some(index) = selected.first() {
                let quality = qualities.get(*index)?;
                saved_ext_for(quality, container)
            } else if cover {
                "jpg".to_owned()
            } else {
                "srt".to_owned()
            };
            Some(format!("{stem}.{ext}"))
        }
        _ => Some(stem),
    }
}

/// The Add sheet: the link, editable, and where it will land.
pub(crate) struct AddSheet {
    pub(crate) input: Entity<TextareaState>,
    /// The URL field's handle: the panel traps the keyboard around it while
    /// the sheet is up, so Tab cannot wander into the list behind.
    pub(crate) focus: FocusHandle,
    pub(crate) url: String,
    pub(crate) filename: String,
    pub(crate) filename_input: Entity<InputState>,
    /// The last name filled in from the link (not typed by the person): a
    /// changed URL may replace it, a typed name stays.
    pub(crate) filename_auto: String,
    pub(crate) filename_dirty: bool,
    pub(crate) dir: std::path::PathBuf,
    /// The Save to box, editable (#3127): its text sets `dir`.
    pub(crate) dir_input: Entity<InputState>,
    pub(crate) error: Option<String>,
    /// The same words as `error`, in a read-only box so they can be selected
    /// and copied (a plain label can't be); kept in step when the sheet draws.
    pub(crate) error_text: Entity<TextareaState>,
    pub(crate) quality_index: Option<usize>,
    /// Which quality rows of the video lookup are ticked, parallel to its
    /// `qualities`. One tick downloads one file; several download several
    /// files into a folder named after the top name.
    pub(crate) video_checked: Vec<bool>,
    /// The page's picture, ticked as a file of its own (#3524): shown in the
    /// list only when the page names one.
    pub(crate) thumb_checked: bool,
    /// Which subtitle rows of the video lookup are ticked, parallel to its
    /// `subtitles`: each language is a file of its own (#2542).
    pub(crate) subs_checked: Vec<bool>,
    /// A playlist's Subtitle choice: 0 = none, 1 = all uploader languages, 2+
    /// the language at `index - 2` in its `subtitles`. A single video's
    /// subtitles are rows of its own list instead.
    pub(crate) subtitle_index: usize,
    /// Put the subtitles into the video file rather than beside it. Offered
    /// once a video and some subtitles are both ticked.
    pub(crate) embed_subs: bool,
    /// The file a video is saved in (#2667): MP4, or MKV (every stream copied
    /// as it comes, needs ffmpeg). The last choice is offered again.
    pub(crate) container: mdm_core::video::VideoContainer,
    /// The link is an image gallery's page ([`is_gallery_link`]): gallery-dl
    /// downloads its pictures into a folder of their own, as the original's
    /// "Download a gallery" window does. Recognised, never asked for.
    pub(crate) gallery: bool,
    /// Torrents are parsed in this same sheet before a row is created.
    pub(crate) torrent: bool,
    pub(crate) torrent_probe: Option<mdm_core::torrent::Probe>,
    pub(crate) torrent_meta: Option<mdm_core::torrent::Meta>,
    pub(crate) torrent_checked: Vec<bool>,
    /// Each file's priority set in Add torrent (#2908): levels by index, as
    /// saved on the row and handed to the session.
    pub(crate) torrent_priorities: Vec<u8>,
    /// The search over this torrent's files (#2814): its box, and what its
    /// text means, compiled whenever the text changes.
    pub(crate) torrent_query: Entity<InputState>,
    pub(crate) torrent_filter: Rc<mdm_core::filematch::Matcher>,
    pub(crate) torrent_subfolder: bool,
    pub(crate) torrent_status: String,
    /// An image gallery's file list being looked up, the files listed, and which are ticked.
    pub(crate) gallery_probe: Option<mdm_core::gallery::Probe>,
    pub(crate) gallery_preview: Option<mdm_core::gallery::Preview>,
    pub(crate) gallery_checked: Vec<bool>,
    pub(crate) gallery_status: String,
    /// Which rows of the main file table are ticked (parallel to the links
    /// in the textarea); unticked links are not added.
    pub(crate) link_checked: Vec<bool>,
    /// The BT header's pencil: the name is an editable box while true.
    pub(crate) name_editing: bool,
    /// The save-folder dropdown is open above the folder field.
    pub(crate) dir_menu_open: bool,
    /// When the dropdown opened: a click that opens it must not also pick
    /// the row under the pointer (the menu covers the field like Thunder's).
    pub(crate) dir_menu_opened_at: Option<std::time::Instant>,
    /// The folder field's window bounds, for placing the dropdown.
    pub(crate) dir_field_bounds:
        std::rc::Rc<std::cell::Cell<Option<gpui_kit::Bounds<gpui_kit::Pixels>>>>,
    /// Thunder's order: torrent and video links are only looked up after
    /// 立即下载 is pressed, unless Options → Downloads turns auto-parse on.
    pub(crate) parse_started: bool,
    /// A look-up is in flight (the dialog shows its status and holds 立即下载).
    pub(crate) parsing: bool,
    /// The browser's own request for the link, when it handed the download
    /// over: its cookies, Referer, User-Agent, POST body, proxy and private
    /// flag go with the row, so a site's sign-in still works once the sheet's
    /// Start download is pressed.
    pub(crate) context: Option<mdm_ipc::Command>,
    /// The row started behind this sheet by `start_immediately`, if any.
    pub(crate) early: Option<EarlyAdd>,
}

/// The "Verify checksum…" dialog on a task: paste the published hash, see
/// whether the saved file matches it.
pub(crate) struct ChecksumDialog {
    pub(crate) row: usize,
    pub(crate) input: Entity<InputState>,
    /// The input's handle: the trap and the way back to the list both use it.
    pub(crate) focus: FocusHandle,
    pub(crate) result: String,
    /// Whether the last result was a match (green) or anything else (red).
    pub(crate) result_ok: Option<bool>,
    /// The text that result belongs to: editing the field makes it stale.
    pub(crate) result_for: String,
}

/// The "Number of connections" dialog on a file download (#2687): a running
/// one takes the new number at once, and the row keeps it for its next start.
pub(crate) struct ConnectionsDialog {
    /// The task's own id: its row can move while the dialog is up.
    pub(crate) id: u64,
    pub(crate) input: Entity<InputState>,
    pub(crate) focus: FocusHandle,
    /// The most Options allows.
    pub(crate) max: u32,
}

/// A download's Connection settings window (#1778, #2429): its own
/// User-Agent, request headers, number of connections, proxy and mirrors.
/// While it runs the fields are read-only, as upstream shows them.
pub(crate) struct RequestDialog {
    /// The task's own id: its row can move while the dialog is up.
    pub(crate) id: u64,
    pub(crate) user_agent: Entity<InputState>,
    pub(crate) headers: Entity<TextareaState>,
    pub(crate) own_conns: bool,
    pub(crate) conns: Entity<InputState>,
    /// `mdm_core::ownrequest::PROXY_CHOICES`'s index.
    pub(crate) proxy: usize,
    pub(crate) proxy_addr: Entity<InputState>,
    pub(crate) mirrors: Entity<TextareaState>,
    pub(crate) focus: FocusHandle,
    pub(crate) _subs: Vec<Subscription>,
}

/// Where a candidate fresh address came from (#1744).
#[derive(Clone)]
pub(crate) enum RefreshSource {
    /// The browser's own hand-off of the same file again.
    Browser(mdm_ipc::Command),
    /// A link copied to the clipboard, or pasted in the window.
    Clipboard,
}

/// The Refresh download address waiting window (#1744): the file it waits
/// for, the old address, and the background check of a candidate.
pub(crate) struct RefreshDialog {
    pub(crate) id: u64,
    pub(crate) file_name: String,
    pub(crate) size: Option<u64>,
    pub(crate) old_url: String,
    pub(crate) page: Option<String>,
    /// The host of the address being checked, as the status line shows it.
    pub(crate) checking: Option<String>,
    pub(crate) slot: Option<std::sync::Arc<std::sync::Mutex<Option<mdm_jobs::FreshOutcome>>>>,
    pub(crate) source: Option<RefreshSource>,
    pub(crate) abort: Option<tokio::task::AbortHandle>,
    pub(crate) error: Option<String>,
    /// The clipboard text last looked at, so one copied link is handled once.
    pub(crate) last_clip: Option<String>,
    pub(crate) focus: FocusHandle,
}

impl Drop for RefreshDialog {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
    }
}

/// A download started behind the Add sheet (Options → Downloads → Start
/// downloading immediately while displaying the New Task dialog). The sheet's
/// answer keeps, moves or drops it.
#[derive(Clone)]
pub(crate) struct EarlyAdd {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) dir: std::path::PathBuf,
}

/// Options → Downloads → "If a duplicate download link is added": the first
/// choice asks, with the four answers the original offers.
pub(crate) struct DuplicateAdd {
    pub(crate) url: String,
    pub(crate) name: Option<String>,
    pub(crate) dir: std::path::PathBuf,
    pub(crate) context: Option<mdm_ipc::Command>,
    pub(crate) paused: bool,
    pub(crate) focus: FocusHandle,
}

/// A pasted video link that also names its playlist (#2737): asked before
/// anything is looked up, as the original does.
pub(crate) struct VideoOrPlaylistDialog {
    pub(crate) page: String,
    pub(crate) playlist: String,
    pub(crate) focus: FocusHandle,
}

/// Everything that floats above the list: the Add sheet and the two dialogs,
/// plus the subscriptions that keep their fields in step with the shell. Grouped so the window's core state does not carry a
/// dozen one-off fields, and every dismissal sits next to its surface.
pub(crate) struct OverlayState {
    /// A magnet from the command line or another instance: opened by the next
    /// tick, when the window is available to own the Add sheet's focus.
    pub(crate) pending_add_url: Option<String>,
    /// The browser's request for [`Self::pending_add_url`], when the link came
    /// from it: the sheet keeps it for the row its Start download makes.
    pub(crate) pending_add_context: Option<mdm_ipc::Command>,
    pub(crate) add: Option<AddSheet>,
    /// The video-or-playlist question (#2737) above the Add sheet.
    pub(crate) video_or_playlist: Option<VideoOrPlaylistDialog>,
    pub(crate) duplicate: Option<DuplicateAdd>,
    pub(crate) _add_subscription: Option<Subscription>,
    pub(crate) _add_filename_subscription: Option<Subscription>,
    pub(crate) _add_dir_subscription: Option<Subscription>,
    pub(crate) _add_query_subscription: Option<Subscription>,
    pub(crate) checksum_dialog: Option<ChecksumDialog>,
    /// The "Number of connections" dialog (#2687).
    pub(crate) connections_dialog: Option<ConnectionsDialog>,
    /// The download's Connection settings window (#1778, #2429).
    pub(crate) request_dialog: Option<RequestDialog>,
    /// The Refresh download address waiting window (#1744).
    pub(crate) refresh_dialog: Option<RefreshDialog>,
    /// The "Keep sharing?" question (#2577).
    pub(crate) share_ask: Option<ShareAsk>,
    /// Tasks → Import → Download list backup... (#3051): what the file holds
    /// and what importing it adds, before anything is added.
    pub(crate) list_import: Option<ListImportDialog>,
    /// Export unfinished download... (#2698, #3117): what goes in the file
    /// and whether request headers and cookies go with it.
    pub(crate) unfinished_export: Option<UnfinishedExport>,
    /// Import unfinished download... (#2698, #3117): what the package holds,
    /// before it is written to a folder the person picks.
    pub(crate) unfinished_import: Option<UnfinishedImport>,
    /// Tasks → Import → From clipboard (#2913): the links found in the
    /// clipboard, shown to check before they are added.
    pub(crate) clipboard_import: Option<ClipboardImport>,
    /// Magnet links from a clipboard import waiting behind the open Add
    /// sheet, one Add sheet at a time.
    pub(crate) pending_add_queue: std::collections::VecDeque<String>,
    pub(crate) confirm_dialog: Option<ConfirmDialog>,
    /// Options → File types / Save to: the address-list and category dialogs.
    pub(crate) settings_dialog: Option<super::settings::SettingsDialog>,
}

/// Upstream's ConfirmDelete: the sentence names the rows, the file box starts
/// ticked only for a delete "with files", and how many finished files go with
/// it is said under the box. The box is never remembered (#1563): "don't show
/// again" only turns off the question for a plain delete.
/// Which question a ConfirmDialog asks. Both remove rows from the list; only a
/// delete can take the files with it, so Delete Missing has no file box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfirmKind {
    Delete,
    /// Delete Missing (#2586): finished downloads whose file is gone.
    DeleteMissing,
    /// Redownload (#1698): ask before downloading the row again from the start.
    Redownload(u64),
}

/// The "Keep sharing?" question (#2577): finished torrents wait, paused and
/// not shared, for the answer. Answered once, the choice is kept in the
/// settings; closed unanswered, they stay unshared and the question comes
/// again next time.
pub(crate) struct ShareAsk {
    pub(crate) ids: Vec<u64>,
    pub(crate) focus: FocusHandle,
}

/// The links found in the clipboard for Tasks → Import → From clipboard
/// (#2913), in a dropped list of addresses or in several dropped links
/// (#2684): shown to check before they are added to the list. `source` names
/// where they came from (a file's name, "Dropped links"); None is the
/// clipboard.
pub(crate) struct ClipboardImport {
    pub(crate) links: Vec<mdm_core::transfer::Imported>,
    pub(crate) source: Option<String>,
    pub(crate) focus: FocusHandle,
}

/// The Import download list window (#3051): what the file holds and what the
/// import adds, with "Also import the settings" (off until ticked).
pub(crate) struct ListImportDialog {
    pub(crate) path: std::path::PathBuf,
    pub(crate) incoming: mdm_core::listbackup::Incoming,
    pub(crate) plan: mdm_core::listbackup::Plan,
    pub(crate) settings_ticked: bool,
    pub(crate) focus: FocusHandle,
}

/// Export unfinished download (#2698, #3117): the download's data so far,
/// with "Include request headers and cookies" (off until ticked).
pub(crate) struct UnfinishedExport {
    pub(crate) src: mdm_core::partpack::Source,
    pub(crate) private: bool,
    pub(crate) focus: FocusHandle,
}

/// Import unfinished download (#2698, #3117): a package read and checked,
/// waiting for the folder the person picks.
pub(crate) struct UnfinishedImport {
    pub(crate) incoming: mdm_core::partpack::Incoming,
    pub(crate) focus: FocusHandle,
}

pub(crate) struct ConfirmDialog {
    pub(crate) text: String,
    pub(crate) ids: Vec<u64>,
    pub(crate) files: bool,
    /// Options → General → "Delete files for good" was ticked when the
    /// question was asked (#2661): the finished files go for good by the
    /// user's choice, not to the Trash.
    pub(crate) for_good: bool,
    pub(crate) kind: ConfirmKind,
    pub(crate) focus: FocusHandle,
}

impl Shell {
    pub(crate) fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Like Thunder's 新建任务 dialog: an empty box when the clipboard has
        // no link (no red error on opening), the copied link when it has one.
        let (url, _error) = clipboard_link();
        self.open_add_with(url, None, None, window, cx);
    }
    /// The + menu's 添加 BT: same new-task dialog, with the clipboard's link
    /// prefilled only when that link is a magnet or a .torrent address.
    pub(crate) fn open_add_torrent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (url, _error) = clipboard_link();
        let url = if is_torrent_link(url.trim()) {
            url.trim().to_owned()
        } else {
            String::new()
        };
        self.open_add_with(url, None, None, window, cx);
    }
    /// Open the same sheet with a link handed over by another launch. Torrents
    /// arriving this way still wait for the file choice instead of entering
    /// the list on their own.
    pub(crate) fn open_add_url(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_add_with(url, None, None, window, cx);
    }
    /// Pick up a magnet queued by a path that had no window at the time, or a
    /// download the browser handed over while "Show start download dialog" is
    /// on: the sheet opens with the browser's own file name, and the request
    /// that came with it stays for the row Start download makes.
    pub(crate) fn open_pending_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = match self.surfaces.pending_add_url.take() {
            Some(url) => url,
            None => {
                // A clipboard import's magnet links wait for the Add sheet to
                // close, one at a time.
                if self.surfaces.add.is_some() {
                    return;
                }
                let Some(next) = self.surfaces.pending_add_queue.pop_front() else {
                    return;
                };
                next
            }
        };
        let context = self.surfaces.pending_add_context.take();
        self.open_add_with(url, None, context, window, cx);
    }
    /// Options → General → "Offer to download links copied to the clipboard":
    /// a newly copied file link whose type File types takes opens the Add
    /// sheet with it, as the original opens its Download File Info; links the
    /// other engines handle without a file extension — magnet links, video
    /// pages and image-gallery pages — are offered too. A copied list of links
    /// is Add batch download's, not this; a text that hasn't changed since the
    /// last look is never offered twice.
    pub(crate) fn take_copied_link(
        &mut self,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = text else {
            return;
        };
        if self.clipboard_seen.as_deref() == Some(text.as_str()) {
            return;
        }
        self.clipboard_seen = Some(text.clone());
        if !self.settings.clipboard_autostart {
            return;
        }
        // Several links (or words) are not one address: the address parser
        // drops line breaks, and would make one address of a copied list.
        if text.chars().any(char::is_whitespace) {
            return;
        }
        let parsed = mdm_core::address::parse_address(&text).ok();
        let torrent = is_torrent_link(&text);
        let video = parsed.is_some() && looks_like_video(&text);
        let gallery = is_gallery_link(&text);
        if !torrent && !video && !gallery {
            let Some(url) = parsed.as_ref().filter(|url| mdm_engine::supported(url)) else {
                return;
            };
            let name = mdm_engine::naming::file_name(None, url);
            if !self.settings.clipboard_offers(&name) {
                return;
            }
        }
        // A link the list already has, finished or not, is not offered again
        // (#2666): the panel would ask what the row already answers. Add URL
        // still takes it, and the duplicate rule decides what happens then.
        if self
            .tasks
            .iter()
            .any(|task| mdm_core::address::same_download(&task.source, &text))
        {
            return;
        }
        // One surface at a time: what is already open keeps the focus rather
        // than being replaced under the user's hands.
        if self.surfaces.add.is_some()
            || self.surfaces.settings_dialog.is_some()
            || self.surfaces.checksum_dialog.is_some()
            || self.surfaces.confirm_dialog.is_some()
        {
            return;
        }
        self.open_add_url(text, window, cx);
    }
    fn open_add_with(
        &mut self,
        url: String,
        error: Option<String>,
        context: Option<mdm_ipc::Command>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The same file under a new signed address (#3107): the open sheet
        // comes to the front, no second one under a numbered name.
        if let Some(existing) = &self.surfaces.add
            && let (Some(old), Some(new)) = (
                mdm_core::freshlink::offer(&existing.url, existing.context.as_ref()),
                mdm_core::freshlink::offer(&url, context.as_ref()),
            )
            && mdm_core::freshlink::same_file(&old, &new)
        {
            let focus = existing.focus.clone();
            crate::add_window::focus(&focus, cx);
            cx.notify();
            return;
        }
        // The New Task dialog is its own borderless window. Opening it here
        // also raises the app, so a clipboard offer shows over other apps.
        crate::add_window::open(cx.entity(), url, error, context, cx);
    }

    /// Builds the Add sheet's state inside the New Task window: the fields are
    /// tied to that window, and the lookups and focus start there.
    pub(crate) fn create_add_sheet(
        &mut self,
        url: String,
        error: Option<String>,
        context: Option<mdm_ipc::Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .placeholder(tr("When adding multiple download links, make sure there is only one link per line."));
            state.set_value(&url, window, cx);
            state
        });

        // The browser's own name for the file it was downloading wins over the
        // one the address suggests: a link ending in `download?id=7` names
        // nothing, while the browser already knew what the server sent.
        let browser_name = context
            .as_ref()
            .and_then(|cmd| cmd.name.clone())
            .map(|name| mdm_engine::naming::sanitize(&name))
            .filter(|name| !name.trim().is_empty());
        let raw_hint = match browser_name {
            Some(name) => name,
            None => file_hint(&url),
        };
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
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    if let Some(add) = &mut this.surfaces.add {
                        add.filename_dirty = value != add.filename_auto;
                        add.filename = value;
                        cx.notify();
                    }
                }
            },
        );
        self.surfaces._add_filename_subscription = Some(filename_subscription);

        // The field's changes drive the button's state, so they come back here.
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                let links = add_link_list(&text);
                let primary = links.first().cloned().unwrap_or_default();
                let auto = this.settings.add_auto_parse;
                let single = links.len() <= 1 && !primary.is_empty();
                let mut auto_name: Option<String> = None;
                if let Some(add) = &mut this.surfaces.add {
                    add.url = text.trim().to_string();
                    // Whatever the clipboard did, the user has taken over.
                    add.error = None;
                    add.parsing = false;
                    add.torrent = is_torrent_link(&primary);
                    add.gallery = is_gallery_link(&primary);
                    add.parse_started = auto;
                    add.torrent_probe = None;
                    add.torrent_meta = None;
                    add.video_checked.clear();
                    add.thumb_checked = false;
                    add.subs_checked.clear();
                    add.torrent_checked.clear();
                    add.torrent_priorities.clear();
                    add.torrent_status.clear();
                    add.gallery_probe = None;
                    add.gallery_preview = None;
                    add.gallery_checked.clear();
                    add.gallery_status.clear();
                    add.dir_menu_open = false;
                    add.link_checked = vec![true; links.len()];
                    if !add.filename_dirty && single {
                        let hint = file_hint(&primary);
                        if !hint.is_empty() && hint != "download" {
                            let name: String =
                                hint.chars().take(SUGGESTED_STEM_MAX + 8).collect();
                            add.filename_auto = name.clone();
                            add.filename = name.clone();
                            auto_name = Some(name);
                        }
                    }
                }
                if let Some(name) = auto_name {
                    let field = this.surfaces.add.as_ref().map(|add| add.filename_input.clone());
                    if let Some(field) = field {
                        field.update(cx, |state, cx| state.set_value(name, window, cx));
                    }
                }
                this.video_lookup = None;
                this.video_list = None;
                this.video_state.clear();
                this.video_install = false;
                this.video_runtime_missing = false;
                this.video_outdated = false;
                if auto && single {
                    this.begin_video_lookup(&primary, window, cx);
                    this.lookup_torrent(&primary);
                    if is_gallery_link(&primary) {
                        this.lookup_gallery(&primary, window, cx);
                    }
                }
                cx.notify();
            },
        );
        self.surfaces._add_subscription = Some(subscription);

        // The folder and the file name in two boxes (#3127): the Save to box
        // takes a path typed or pasted, and Browse fills it in.
        let dir = self.settings.save_to.clone();
        let dir_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Save to"))
                .default_value(dir.display().to_string())
        });
        let dir_subscription = cx.subscribe_in(
            &dir_input,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(add) = &mut this.surfaces.add
                {
                    let value = state.read(cx).value().trim().to_owned();
                    if !value.is_empty() {
                        add.dir = std::path::PathBuf::from(value);
                    }
                    cx.notify();
                }
            },
        );
        self.surfaces._add_dir_subscription = Some(dir_subscription);

        // The torrent's file search (#2814): compiled on each change, so a
        // half-typed `/regex/` filters nothing instead of failing.
        let torrent_query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(mdm_core::filematch::hint())
        });
        let query_subscription = cx.subscribe_in(
            &torrent_query,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(add) = &mut this.surfaces.add
                {
                    add.torrent_filter =
                        Rc::new(mdm_core::filematch::Matcher::new(&state.read(cx).value()));
                    cx.notify();
                }
            },
        );
        self.surfaces._add_query_subscription = Some(query_subscription);

        let error_text = cx.new(|cx| TextareaState::new(window, cx));
        error_text.update(cx, |state, cx| state.set_readonly(true, cx));
        if let Some(error) = error.as_ref() {
            error_text.update(cx, |state, cx| state.set_value(error.clone(), window, cx));
        }
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.surfaces.add = Some(AddSheet {
            focus: focus.clone(),
            input,
            url: url.clone(),
            filename: filename.clone(),
            filename_input,
            filename_auto: filename.clone(),
            filename_dirty: false,
            dir: dir.clone(),
            dir_input,
            error,
            error_text,
            quality_index: None,
            video_checked: Vec::new(),
            thumb_checked: false,
            subs_checked: Vec::new(),
            subtitle_index: 0,
            embed_subs: false,
            container: self.settings.video_container,
            gallery: is_gallery_link(&url),
            torrent: is_torrent_link(&url),
            torrent_probe: None,
            torrent_meta: None,
            torrent_checked: Vec::new(),
            torrent_priorities: Vec::new(),
            torrent_query,
            torrent_filter: Rc::default(),
            // Add torrent's "Create a folder for this torrent" as it was last
            // left for a torrent of several files (#3083).
            torrent_subfolder: self.settings.torrent_create_folder,
            torrent_status: String::new(),
            gallery_probe: None,
            gallery_preview: None,
            gallery_checked: Vec::new(),
            gallery_status: String::new(),
            link_checked: vec![true; add_link_list(&url).len()],
            name_editing: false,
            dir_menu_open: false,
            dir_menu_opened_at: None,
            dir_field_bounds: Rc::new(std::cell::Cell::new(None)),
            parse_started: false,
            parsing: false,
            context: context.clone(),
            early: None,
        });
        // Options → Downloads → "Start downloading immediately while
        // displaying the New Task dialog": start behind the sheet with its
        // first name and folder, and let the answer keep, move or drop it.
        if self.settings.start_immediately
            && !self.settings.only_add_to_queue
            && !url.trim().is_empty()
            && add_link_list(&url).len() == 1
            && !is_torrent_link(&url)
            && !is_gallery_link(&url)
            && !looks_like_video(&url)
        {
            let browser = context.clone().unwrap_or_default();
            let dir = self.settings.save_to.clone();
            self.queue_download(
                url.clone(),
                String::new(),
                Some(dir.clone()),
                Some(filename.clone()),
                browser.cookies.clone(),
                browser.referer.clone().or_else(|| browser.page_url.clone()),
                browser.final_url.clone(),
                browser.post.clone(),
                browser.private,
                browser.proxy.clone(),
                browser.proxy_pac.clone(),
                browser.user_agent.clone().or_else(|| self.own_user_agent()),
                false,
                cx,
            );
            let id = self.next_id;
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.early = Some(EarlyAdd {
                    id,
                    name: filename.clone(),
                    dir,
                });
            }
        }
        self.video_lookup = None;
        self.video_list = None;
        self.video_state.clear();
        self.video_install = false;
        self.video_runtime_missing = false;
        self.video_outdated = false;
        if self.settings.add_auto_parse {
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.parse_started = true;
            }
            let primary = add_link_list(&url).into_iter().next().unwrap_or_default();
            if !primary.is_empty() {
                self.begin_video_lookup(&primary, window, cx);
                self.lookup_torrent(&primary);
                if is_gallery_link(&primary) {
                    self.lookup_gallery(&primary, window, cx);
                }
            }
        }
        cx.notify();
    }
    /// Start a video look-up from the Add sheet, asking first when the link
    /// names a video inside its playlist (#2737). The answer looks the chosen
    /// page up (or lists the playlist) directly.
    pub(crate) fn begin_video_lookup(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(parsed) = mdm_core::address::parse_address(url)
            && let Some(found) = mdm_tools::pages::video_in_playlist(&parsed)
        {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.parsing = false;
                sheet.parse_started = false;
            }
            self.video_lookup = None;
            self.video_list = None;
            self.video_state.clear();
            self.video_install = false;
            self.video_runtime_missing = false;
            self.video_outdated = false;
            self.surfaces.video_or_playlist = Some(VideoOrPlaylistDialog {
                page: url.to_owned(),
                playlist: found.playlist,
                focus,
            });
            cx.notify();
            return;
        }
        self.lookup_video(url);
    }

    pub(crate) fn close_video_or_playlist(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.surfaces.video_or_playlist = None;
        if let Some(sheet) = self.surfaces.add.as_mut() {
            sheet.parsing = false;
            sheet.parse_started = false;
        }
        let focus = self
            .surfaces
            .add
            .as_ref()
            .map(|sheet| sheet.focus.clone())
            .unwrap_or_else(|| self.focus.clone());
        window.focus(&focus, cx);
        cx.notify();
    }

    /// This video (false) or the whole playlist (true) chosen (#2737).
    pub(crate) fn answer_video_or_playlist(
        &mut self,
        whole: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.surfaces.video_or_playlist.take() else {
            return;
        };
        let page = if whole { dialog.playlist } else { dialog.page };
        let focus = if let Some(sheet) = self.surfaces.add.as_mut() {
            sheet.url = page.clone();
            sheet.error = None;
            sheet.parse_started = true;
            sheet.focus.clone()
        } else {
            self.focus.clone()
        };
        window.focus(&focus, cx);
        self.lookup_video(&page);
        cx.notify();
    }

    pub(crate) fn video_or_playlist_view(
        &self,
        t: &Tokens,
        dialog: &VideoOrPlaylistDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let key_listener = cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.platform
                || event.keystroke.modifiers.control
                || event.keystroke.modifiers.alt
            {
                return;
            }
            match event.keystroke.key.as_str() {
                "escape" => {
                    cx.stop_propagation();
                    this.close_video_or_playlist(window, cx);
                }
                "enter" => {
                    cx.stop_propagation();
                    this.answer_video_or_playlist(false, window, cx);
                }
                _ => {}
            }
        });
        let icon = img(crate::assets::icon::FIC_VIDEO)
            .w(px(68.))
            .h(px(68.))
            .flex_shrink_0()
            .into_any_element();
        let one = dialog_button(
            "video-or-playlist-one",
            tr("This video").to_owned(),
            DialogButtonKind::Primary,
            &t,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.answer_video_or_playlist(false, window, cx);
        }));
        let whole = dialog_button(
            "video-or-playlist-whole",
            tr("The whole playlist").to_owned(),
            DialogButtonKind::Neutral,
            &t,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.answer_video_or_playlist(true, window, cx);
        }));
        let card = confirm_card_layout(
            &t,
            self.dark,
            icon,
            tr("Video in a playlist").to_owned(),
            tr("This link opens a video in a playlist. Download only this video, or every video of the playlist?")
                .to_owned(),
            None,
            dialog_actions(one, whole),
        )
        .track_focus(&dialog.focus)
        .focus_trap("video-or-playlist", &dialog.focus)
        .capture_key_down(key_listener);
        modal_frame(
            &t,
            "video-or-playlist-scrim",
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_video_or_playlist(window, cx);
            }),
            card,
        )
    }

    /// Ask the video engine about a page. Only video-ish links are worth the
    /// lookup; a plain file goes straight to the normal download path, and a
    /// gallery's page has no qualities to list (gallery-dl takes it).
    /// Why a video page gave nothing, put where the person can select and copy
    /// the words: the sheet's own error box. The look-up's line goes with the
    /// look-up, so the two never say the same thing twice.
    pub(crate) fn video_failed(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.video_state.clear();
        if let Some(sheet) = self.surfaces.add.as_mut() {
            sheet.error = Some(text);
        }
    }

    pub(crate) fn lookup_video(&mut self, url: &str) {
        let Some(hub) = &self.video else {
            return;
        };
        self.video_lookup = None;
        self.video_list = None;
        self.video_state.clear();
        self.video_install = false;
        self.video_runtime_missing = false;
        self.video_outdated = false;
        if let Some(sheet) = self.surfaces.add.as_mut() {
            sheet.video_checked.clear();
            sheet.thumb_checked = false;
            sheet.subs_checked.clear();
        }
        if self.surfaces.add.as_ref().is_some_and(|sheet| sheet.gallery) {
            return;
        }
        if looks_like_video(url) {
            // A link the browser handed over keeps its request: a site that
            // needs its sign-in lists its qualities only with the cookies.
            let context = self
                .surfaces
                .add
                .as_ref()
                .and_then(|sheet| sheet.context.clone())
                .unwrap_or_default();
            hub.lookup_with(url.to_string(), context);
            self.video_state = i18n::tc("extension", "Looking up the qualities…").into();
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.parsing = true;
                // A failure of the last look-up goes with the new one.
                sheet.error = None;
            }
        }
    }
    /// Ask the torrent session for the files before creating a row. The answer
    /// stays in this sheet: nothing joins the download list until the user
    /// ticks what they want and presses Download / Later.
    pub(crate) fn lookup_torrent(&mut self, url: &str) {
        let Some(sheet) = self.surfaces.add.as_mut() else {
            return;
        };
        sheet.torrent_probe = None;
        sheet.torrent_meta = None;
        sheet.torrent_checked.clear();
        sheet.torrent_priorities.clear();
        sheet.torrent_status.clear();
        sheet.parsing = false;
        sheet.name_editing = false;
        sheet.torrent = is_torrent_link(url);
        if !sheet.torrent {
            return;
        }
        let Some(source) = torrent_source(url) else {
            return;
        };
        let Some(hub) = self.torrent.as_ref() else {
            sheet.torrent_status = torrent_start_failure(None).into();
            return;
        };
        match hub.probe(source) {
            Some(probe) => {
                sheet.torrent_status = if probe.from_magnet() {
                    tr("Looking for peers...").into()
                } else {
                    tr("Reading the torrent...").into()
                };
                sheet.torrent_probe = Some(probe);
                sheet.parsing = true;
            }
            None => {
                sheet.torrent_status = torrent_start_failure(Some(hub)).into();
            }
        }
    }
    /// Ask gallery-dl which pictures a gallery page holds, before adding the
    /// task: the same order as torrents and videos, with a file picker once
    /// the list arrives. A gallery-dl too old to list keeps the old order (its
    /// first Download Now starts the gallery).
    pub(crate) fn lookup_gallery(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(hub) = self.gallery.as_ref() else {
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.gallery_status =
                    tr("gallery-dl is not installed (Add URL with a gallery's address installs it)")
                        .into();
                sheet.parsing = false;
            }
            return;
        };
        let support = hub.preview_support();
        let mut auto_name: Option<String> = None;
        let mut started: Option<mdm_core::gallery::Probe> = None;
        let mut status = String::new();
        if let Some(sheet) = self.surfaces.add.as_mut() {
            sheet.gallery_probe = None;
            sheet.gallery_preview = None;
            sheet.gallery_checked.clear();
            sheet.gallery_status.clear();
            sheet.parsing = false;
            sheet.gallery = is_gallery_link(url);
            if !sheet.gallery {
                return;
            }
            if !sheet.filename_dirty {
                let name = url::Url::parse(url)
                    .map(|parsed| mdm_tools::gallery::name_of(&parsed))
                    .unwrap_or_else(|_| format!("{} gallery", super::files::host_of(url)));
                sheet.filename = name.clone();
                sheet.filename_auto = name.clone();
                auto_name = Some(name);
            }
            if support == mdm_core::gallery::PreviewSupport::Ready {
                let name = if sheet.filename.trim().is_empty() {
                    format!("{} gallery", super::files::host_of(url))
                } else {
                    sheet.filename.trim().to_owned()
                };
                let folder = sheet.dir.join(sanitize_folder(&name));
                match hub.start_preview(
                    url.to_owned(),
                    folder,
                    sheet.context.clone().unwrap_or_default(),
                ) {
                    Some(probe) => {
                        sheet.parsing = true;
                        started = Some(probe);
                    }
                    None => {
                        status = tr("gallery-dl is not installed (Add URL with a gallery's address installs it)").into();
                    }
                }
            } else if support == mdm_core::gallery::PreviewSupport::Missing {
                status = tr("gallery-dl is not installed (Add URL with a gallery's address installs it)").into();
            }
        }
        if let Some(name) = auto_name {
            let field = self.surfaces.add.as_ref().map(|add| add.filename_input.clone());
            if let Some(field) = field {
                field.update(cx, |state, cx| state.set_value(name, window, cx));
            }
        }
        if let Some(sheet) = self.surfaces.add.as_mut() {
            sheet.gallery_probe = started;
            if !status.is_empty() {
                sheet.gallery_status = status;
            }
        }
    }
    /// Take a finished gallery file list into the sheet, polled each frame.
    pub(crate) fn poll_gallery_probe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let probe = self
            .surfaces
            .add
            .as_ref()
            .and_then(|sheet| sheet.gallery_probe.clone());
        let Some(probe) = probe else {
            return;
        };
        if let Some(answer) = probe.take() {
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.gallery_probe = None;
                sheet.parsing = false;
                match answer {
                    Ok(preview) => {
                        sheet.gallery_checked = vec![true; preview.files.len()];
                        sheet.gallery_preview = Some(preview);
                        sheet.gallery_status.clear();
                    }
                    Err(why) => {
                        sheet.gallery_status = why;
                    }
                }
            }
            cx.notify();
        }
    }
    /// Move a finished metadata lookup into the sheet. Polled from the shell's
    /// tick so the window never waits on the swarm.
    pub(crate) fn poll_torrent_probe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let probe = self
            .surfaces
            .add
            .as_ref()
            .and_then(|sheet| sheet.torrent_probe.clone());
        let Some(probe) = probe else {
            return;
        };
        let mut changed = false;
        if let Some(answer) = probe.take() {
            let mut auto_name: Option<String> = None;
            if let Some(sheet) = self.surfaces.add.as_mut() {
                sheet.torrent_probe = None;
                sheet.torrent_status.clear();
                sheet.parsing = false;
                match answer {
                    Ok(meta) => {
                        // Excluded names (#2696) start unticked.
                        let excluded = mdm_core::filematch::Excluded::new(
                            &self.settings.torrent_excluded,
                        );
                        sheet.torrent_checked = excluded.chosen(&meta.files);
                        sheet.torrent_priorities.clear();
                        if !sheet.filename_dirty {
                            let name = meta.name.clone();
                            sheet.filename = name.clone();
                            sheet.filename_auto = name.clone();
                            auto_name = Some(name);
                        }
                        sheet.torrent_meta = Some(meta);
                    }
                    Err(why) => sheet.torrent_status = why,
                }
            }
            if let Some(name) = auto_name {
                let field = self.surfaces.add.as_ref().map(|add| add.filename_input.clone());
                if let Some(field) = field {
                    field.update(cx, |state, cx| state.set_value(name, window, cx));
                }
            }
            changed = true;
        } else {
            let status = torrent_status(&probe.status());
            if let Some(sheet) = self.surfaces.add.as_mut()
                && sheet.torrent_status != status
            {
                sheet.torrent_status = status;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }
    /// Take a row out by id, cancelling its job as `remove_at` does (plain
    /// `remove_rows` is for rows that already ended).
    pub(crate) fn drop_row_id(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(at) = self.tasks.iter().position(|task| task.id == id) {
            self.remove_at(at, cx);
        }
    }

    /// The row a torrent's hash is already listed under, when it is (#2816):
    /// finished torrents count too, as upstream's duplicate look-up does.
    pub(crate) fn listed_torrent(&self, hash: &str) -> Option<u64> {
        self.tasks
            .iter()
            .find(|task| task.torrent_hash.as_deref() == Some(hash))
            .map(|task| task.id)
    }
    pub(crate) fn close_add(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // A download started behind the sheet belongs to its answer: no
        // answer (Cancel / Escape) drops it.
        if let Some(early) = self.surfaces.add.take().and_then(|sheet| sheet.early) {
            self.drop_row_id(early.id, cx);
        }
        self.surfaces.add = None;
        crate::add_window::close(cx);
        crate::add_window::focus_main(&self.focus.clone(), cx);
        cx.notify();
    }
    /// Start what the sheet holds, or keep it open when there is nothing to start.
    pub(crate) fn confirm_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_add_mode(window, cx, false);
    }
    /// The Add sheet's "Later": add the parsed torrent paused, so its files
    /// are reserved but the swarm is not joined yet.
    pub(crate) fn confirm_add_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_add_mode(window, cx, true);
    }
    /// Add a plain link from the sheet, with Options → Downloads' duplicate
    /// policy and the row the sheet may have started behind it.
    fn add_plain(
        &mut self,
        url: String,
        mut name: Option<String>,
        dir: std::path::PathBuf,
        browser: mdm_ipc::Command,
        early: Option<EarlyAdd>,
        paused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The sheet's answer keeps the early row when its name and folder
        // stayed the same; otherwise that row gives way to the new answer.
        if let Some(early) = &early
            && early.name == name.clone().unwrap_or_default()
            && early.dir == dir
        {
            // "Later" on an early row stops it where it is.
            if paused {
                if let Some(at) = self.tasks.iter().position(|task| task.id == early.id) {
                    self.stop_at(at, cx);
                }
            }
            return;
        }
        if let Some(early) = early {
            self.drop_row_id(early.id, cx);
        }
        if let Some(old) = self.tasks.iter().find(|task| task.source == url).cloned() {
            match self.settings.duplicate_action {
                0 => {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    self.surfaces.duplicate = Some(DuplicateAdd {
                        url,
                        name,
                        dir,
                        context: Some(browser),
                        paused,
                        focus,
                    });
                    return;
                }
                1 => {
                    let base = name.unwrap_or_else(|| file_hint(&url));
                    let mut n = 2;
                    let mut candidate = format!("{base} ({n})");
                    while self.tasks.iter().any(|task| task.name == candidate) {
                        n += 1;
                        candidate = format!("{base} ({n})");
                    }
                    name = Some(candidate);
                }
                2 => {
                    // Overwrite: remove the old row, its file and any part
                    // state first, so the new copy takes the same name
                    // instead of the engine numbering it beside the old file.
                    if let Some(at) = self.tasks.iter().position(|task| task.id == old.id)
                        && (self.tasks[at].status.is_active()
                            || self.tasks[at].status == mdm_core::Status::Queued)
                    {
                        self.stop_at(at, cx);
                    }
                    let path = old.path();
                    let _ = std::fs::remove_file(mdm_jobs::state_path(&path));
                    let _ = std::fs::remove_file(mdm_engine::naming::part_path(&path));
                    let failures = self.remove_files_rows(&[old.id], true, cx);
                    self.report_delete_failures(failures, window, cx);
                }
                3 => {
                    // A finished one shows the completion dialog; an
                    // unfinished one is already there to resume.
                    if old.status == mdm_core::Status::Done {
                        self.notify_done(&[old.id], window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }
        let hold = paused || self.settings.only_add_to_queue;
        self.queue_download(
            url,
            String::new(),
            Some(dir),
            name,
            browser.cookies.clone(),
            browser.referer.clone().or_else(|| browser.page_url.clone()),
            browser.final_url.clone(),
            browser.post.clone(),
            browser.private,
            browser.proxy.clone(),
            browser.proxy_pac.clone(),
            browser.user_agent.clone().or_else(|| self.own_user_agent()),
            hold,
            cx,
        );
        if paused {
            let id = self.next_id;
            if let Some(at) = self.tasks.iter().position(|task| task.id == id) {
                self.stop_at(at, cx);
            }
        }
    }

    fn confirm_add_mode(&mut self, window: &mut Window, cx: &mut Context<Self>, paused: bool) {
        let Some(mut sheet) = self.surfaces.add.take() else {
            return;
        };
        let all_links = add_link_list(&sheet.url);
        if all_links.is_empty() {
            sheet.error = Some(tr("Please enter a download link").into());
            self.surfaces.add = Some(sheet);
            cx.notify();
            return;
        }
        let links: Vec<String> = all_links
            .iter()
            .enumerate()
            .filter(|(index, _)| sheet.link_checked.get(*index).copied().unwrap_or(true))
            .map(|(_, link)| link.clone())
            .collect();
        if links.is_empty() {
            sheet.error = Some(tr("No files selected").into());
            self.surfaces.add = Some(sheet);
            cx.notify();
            return;
        }
        // Several plain links in the box become several downloads, like
        // Thunder's file table; torrent / video / gallery links each need
        // their own choice screen and are added one at a time.
        if links.len() > 1 {
            if links
                .iter()
                .any(|link| is_torrent_link(link) || looks_like_video(link) || is_gallery_link(link))
            {
                sheet.error = Some(
                    tr("Torrent, video and gallery links can only be added one at a time").into(),
                );
                self.surfaces.add = Some(sheet);
                cx.notify();
                return;
            }
            let browser = sheet.context.clone().unwrap_or_default();
            let dir = sheet.dir.clone();
            for link in links {
                self.add_plain(
                    link,
                    None,
                    dir.clone(),
                    browser.clone(),
                    None,
                    paused,
                    window,
                    cx,
                );
            }
            self.close_add(window, cx);
            return;
        }
        let url = links[0].clone();
        let torrent = is_torrent_link(&url);
        let video = looks_like_video(&url);
        sheet.torrent = torrent;
        sheet.gallery = is_gallery_link(&url);
        sheet.url = url.clone();
        sheet.error = None;
        // Thunder's order: the first 立即下载 on a torrent, video or gallery
        // link only starts its look-up and brings up the choice screen; the
        // next one adds the download. Options → Downloads can parse as it is
        // typed. A gallery-dl too old to list keeps the old one-click start.
        let gallery_preview = sheet.gallery
            && self
                .gallery
                .as_ref()
                .is_some_and(|hub| hub.preview_support() == mdm_core::gallery::PreviewSupport::Ready);
        if !sheet.parse_started && (torrent || video || gallery_preview) {
            sheet.parse_started = true;
            sheet.parsing = true;
            self.surfaces.add = Some(sheet);
            if torrent {
                self.lookup_torrent(&url);
            } else if video {
                self.begin_video_lookup(&url, window, cx);
            } else {
                self.lookup_gallery(&url, window, cx);
            }
            cx.notify();
            return;
        }
        if sheet.parsing {
            self.surfaces.add = Some(sheet);
            cx.notify();
            return;
        }
        if video && self.video_lookup.is_none() && self.video_list.is_none() {
            // The last look-up failed: try again rather than download the page
            // itself as a plain file.
            sheet.parsing = true;
            self.surfaces.add = Some(sheet);
            self.lookup_video(&url);
            cx.notify();
            return;
        }
        // A playlist adds one download per ticked video, all with one quality.
        if let Some(list) = self.video_list.take() {
            self.add_playlist(&list, &sheet, cx);
            self.close_add(window, cx);
            return;
        }
        // A magnet / `.torrent` is only started from the file list just parsed
        // in this sheet. Before the answer arrives (or if it failed) pressing
        // Start keeps the sheet open instead of adding an empty row.
        if sheet.torrent {
            let Some(meta) = sheet.torrent_meta.clone() else {
                self.surfaces.add = Some(sheet);
                return;
            };
            // The same torrent added again (#2816): upstream offers the
            // trackers the list's copy lacks instead of a second row.
            if let Some(existing) = self.listed_torrent(&meta.info_hash) {
                let offered =
                    mdm_core::torrent::offered_trackers(&sheet.url, Some(&meta.torrent));
                let missing = mdm_core::torrent::missing_trackers(
                    &meta.info_hash,
                    &offered,
                    self.settings.proxy.mode == mdm_core::settings::ProxyMode::Manual,
                );
                if missing.is_empty() {
                    sheet.torrent_status = tr("Already in the download list").into();
                    self.surfaces.add = Some(sheet);
                    cx.notify();
                    return;
                }
                let added = self
                    .torrent
                    .as_ref()
                    .map(|hub| hub.add_trackers(&meta.info_hash, &missing));
                match added {
                    Some(Ok(added)) => {
                        let text = fmt(
                            &tn(
                                added as u64,
                                "{n} tracker added",
                                "{n} trackers added",
                            ),
                            &[("n", &data(added as u64))],
                        );
                        self.show_notification(
                            Notification::info(text).title(tr("Add trackers")),
                            cx,
                        );
                        self.selection.set(existing);
                        self.close_add(window, cx);
                    }
                    Some(Err(why)) => {
                        sheet.torrent_status = why;
                        self.surfaces.add = Some(sheet);
                        cx.notify();
                    }
                    None => {
                        sheet.torrent_status = torrent_start_failure(None).into();
                        self.surfaces.add = Some(sheet);
                        cx.notify();
                    }
                }
                return;
            }
            let files = mdm_core::torrent::chosen_files(&meta.files, &sheet.torrent_checked);
            if files.as_ref().is_some_and(|files| files.is_empty()) {
                sheet.torrent_status = tr("No files selected").into();
                self.surfaces.add = Some(sheet);
                return;
            }
            // A folder MDM can't write to is caught here, before the row joins
            // the list (#2828), with the system's own reason.
            if let Err(why) = mdm_core::torrent::can_write(&sheet.dir) {
                sheet.torrent_status = fmt(
                    tr("MDM can't write to this folder ({error}). Choose another folder."),
                    &[("error", &data(&why))],
                );
                self.surfaces.add = Some(sheet);
                cx.notify();
                return;
            }
            let name = if sheet.filename.trim().is_empty() {
                meta.name.clone()
            } else {
                sheet.filename.trim().to_owned()
            };
            // A torrent of several files is where the box was offered: as it
            // was left, the next ones start with it (#3083).
            let several = meta.files.iter().filter(|file| !file.padding).count() > 1;
            if several && self.settings.torrent_create_folder != sheet.torrent_subfolder {
                self.settings.torrent_create_folder = sheet.torrent_subfolder;
                self.persist_settings();
            }
            self.start_torrent_meta(
                meta,
                sheet.url,
                sheet.dir,
                name,
                sheet.torrent_subfolder,
                files,
                sheet.torrent_priorities,
                paused || self.settings.only_add_to_queue,
                cx,
            );
            self.close_add(window, cx);
            return;
        }
        // An image gallery is downloaded by gallery-dl into its own folder.
        if sheet.gallery {
            let mut only: Option<Vec<std::path::PathBuf>> = None;
            let support = self.gallery.as_ref().map(|hub| hub.preview_support());
            if support == Some(mdm_core::gallery::PreviewSupport::Ready) {
                let Some(preview) = sheet.gallery_preview.clone() else {
                    sheet.parsing = true;
                    self.surfaces.add = Some(sheet);
                    self.lookup_gallery(&url, window, cx);
                    cx.notify();
                    return;
                };
                let picked: Vec<std::path::PathBuf> = preview
                    .files
                    .iter()
                    .enumerate()
                    .filter(|(ix, _)| sheet.gallery_checked.get(*ix).copied().unwrap_or(false))
                    .map(|(_, path)| {
                        path.strip_prefix(&preview.folder)
                            .unwrap_or(path)
                            .to_path_buf()
                    })
                    .collect();
                if picked.is_empty() {
                    sheet.gallery_status = tr("No files selected").into();
                    self.surfaces.add = Some(sheet);
                    cx.notify();
                    return;
                }
                if picked.len() != preview.files.len() {
                    only = Some(picked);
                }
            }
            let name = if sheet.filename.trim().is_empty() {
                format!("{} gallery", super::files::host_of(&sheet.url))
            } else {
                sheet.filename.trim().to_owned()
            };
            let folder = sheet.dir.join(sanitize_folder(&name));
            let context = sheet.context.clone().unwrap_or_default();
            if self.start_gallery(sheet.url, folder, name, context, only, cx) {
                self.close_add(window, cx);
            } else {
                cx.notify();
            }
            return;
        }
// A video page downloads through the video engine: every file ticked
        // in the picker — a stream, the page's picture, a subtitle language —
        // is saved as a file of its own. One file lands under the top name,
        // several in a folder named after it.
        if let Some(lookup) = self.video_lookup.clone() {
            let selected = selected_video_indices(&lookup, &sheet);
            let subs_checked: Vec<bool> = (0..lookup.subtitles.len())
                .map(|index| sheet.subs_checked.get(index).copied().unwrap_or(false))
                .collect();
            let (uploader, automatic) =
                mdm_core::video::ticked_subs(&lookup.subtitles, &subs_checked);
            let cover = lookup.thumbnail && sheet.thumb_checked;
            if selected.is_empty()
                && !cover
                && uploader.langs.is_empty()
                && automatic.langs.is_empty()
            {
                sheet.error = Some(tr("No files selected").into());
                self.surfaces.add = Some(sheet);
                cx.notify();
                return;
            }
            let ffmpeg =
                mdm_core::helpers::status(mdm_core::helpers::HelperKind::Ffmpeg).is_some();
            // A stream takes the subtitle tracks with it, one mode per run:
            // the uploader's when some are ticked, the site's automatic
            // captions otherwise. Subtitles ticked without a stream save as
            // files of their own, one run per mode.
            let attach = if selected.is_empty() {
                None
            } else if !uploader.langs.is_empty() {
                Some(uploader.clone())
            } else if !automatic.langs.is_empty() {
                Some(automatic.clone())
            } else {
                None
            };
            let mut alone_subs: Vec<mdm_core::video::LookupSubs> = Vec::new();
            if selected.is_empty() {
                if !uploader.langs.is_empty() {
                    alone_subs.push(uploader.clone());
                }
                if !automatic.langs.is_empty() {
                    alone_subs.push(automatic.clone());
                }
            } else if !uploader.langs.is_empty() && !automatic.langs.is_empty() {
                alone_subs.push(automatic.clone());
            }
            let typed = sheet.filename.trim().to_owned();
            let count = selected.len() + usize::from(cover) + alone_subs.len();
            let multiple = count > 1;
            let folder_name = if typed.is_empty() {
                sanitize_folder(&safe_stem(&lookup.title))
            } else if multiple {
                sanitize_folder(&typed)
            } else {
                String::new()
            };
            let target_dir = if multiple {
                let dir = sheet.dir.join(sanitize_folder(&folder_name));
                let _ = std::fs::create_dir_all(&dir);
                dir
            } else {
                sheet.dir.clone()
            };
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
            // One file of the folder: its name is the folder's, then what the
            // file is (a quality's own words, "Cover", "Subtitles").
            let in_folder = |label: &str,
                             ext: &str,
                             seen: &mut std::collections::HashSet<String>| {
                let suffix: String = label
                    .trim_end_matches(['.', ' '])
                    .chars()
                    .take(40)
                    .collect();
                let stem = if suffix.is_empty() {
                    format!("{folder_name} - {ext}")
                } else {
                    format!("{folder_name} - {suffix}")
                };
                let mut candidate = format!("{stem}.{ext}");
                let mut counter = 2u32;
                while !seen.insert(candidate.clone()) {
                    candidate = format!("{stem} ({counter}).{ext}");
                    counter += 1;
                }
                candidate
            };
            // The same, without a type: for files whose own run names the type.
            let in_folder_bare =
                |label: &str, seen: &mut std::collections::HashSet<String>| {
                    let suffix: String = label
                        .trim_end_matches(['.', ' '])
                        .chars()
                        .take(40)
                        .collect();
                    let stem = if suffix.is_empty() {
                        folder_name.clone()
                    } else {
                        format!("{folder_name} - {suffix}")
                    };
                    let mut candidate = stem.clone();
                    let mut counter = 2u32;
                    while !seen.insert(format!("{candidate}.bare")) {
                        candidate = format!("{stem} ({counter})");
                        counter += 1;
                    }
                    candidate
                };
            let mut parts: Vec<(
                String,
                String,
                mdm_core::video::LookupSubs,
                mdm_core::video::VideoContainer,
            )> = Vec::new();
            for index in &selected {
                let Some(quality) = lookup.qualities.get(*index) else {
                    continue;
                };
                let container = mdm_core::video::container_for(quality, sheet.container, ffmpeg);
                let ext = mdm_core::video::saved_ext(quality, container);
                let subs = match &attach {
                    Some(mode) => mdm_core::video::LookupSubs {
                        // Only a file with a picture takes subtitles inside it.
                        embed: sheet.embed_subs && quality.height.is_some(),
                        ..mode.clone()
                    },
                    None => mdm_core::video::LookupSubs::default(),
                };
                let name = if multiple {
                    in_folder(&safe_stem(&quality.label), &ext, &mut seen)
                } else if typed.is_empty() {
                    suggested_filename(&lookup.title, &ext)
                } else {
                    // A name whose type still says what the choice's own is
                    // follows it into the MKV; one typed otherwise stays.
                    mdm_core::video::with_type(&typed, &quality.ext, &ext)
                };
                parts.push((quality.selector.clone(), name, subs, container));
            }
            // The picture and the subtitles save as their own files: the engine
            // adds the type (`<stem>.%(ext)s`, and a subtitle's language too), so
            // their names come without one.
            if cover {
                let name = if multiple {
                    in_folder_bare(&tr("Cover"), &mut seen)
                } else if typed.is_empty() {
                    safe_stem(&lookup.title)
                } else {
                    file_stem(&typed)
                };
                parts.push((
                    mdm_core::video::COVER_SELECTOR.to_owned(),
                    name,
                    mdm_core::video::LookupSubs::default(),
                    mdm_core::video::VideoContainer::Mp4,
                ));
            }
            for subs in &alone_subs {
                let name = if multiple {
                    in_folder_bare(&tr("Subtitles"), &mut seen)
                } else if typed.is_empty() {
                    safe_stem(&lookup.title)
                } else {
                    file_stem(&typed)
                };
                parts.push((
                    mdm_core::video::SUBS_SELECTOR.to_owned(),
                    name,
                    subs.clone(),
                    mdm_core::video::VideoContainer::Mp4,
                ));
            }
            if parts.is_empty() {
                self.surfaces.add = Some(sheet);
                cx.notify();
                return;
            }
            // The Subtitles choice is offered again for the next video (#68).
            if let Some(mode) = &attach
                && self.settings.video_subs != *mode
            {
                self.settings.video_subs = mdm_core::video::LookupSubs {
                    embed: sheet.embed_subs,
                    ..mode.clone()
                };
                self.persist_settings();
            }
            let context = sheet.context.clone().unwrap_or_default();
            if multiple {
                if self.start_video_group(
                    lookup.url.clone(),
                    target_dir,
                    folder_name,
                    parts,
                    context,
                    lookup.info.clone(),
                    cx,
                ) {
                    self.close_add(window, cx);
                } else {
                    sheet.error = Some(tr("The video download could not start").into());
                    self.surfaces.add = Some(sheet);
                    cx.notify();
                }
                return;
            }
            for (selector, name, subs, container) in parts {
                self.start_video(
                    lookup.url.clone(),
                    selector,
                    sheet.dir.clone(),
                    name,
                    context.clone(),
                    lookup.info.clone(),
                    subs,
                    container,
                    cx,
                );
            }
            self.close_add(window, cx);
            return;
        } else {
            let name = if sheet.filename.trim().is_empty() {
                None
            } else {
                Some(sheet.filename.trim().to_string())
            };
            // The browser's own request goes with the row: its cookies and
            // Referer sign the site in, its POST body is the form's download,
            // and a private window's download stays out of the saved list.
            let browser = sheet.context.clone().unwrap_or_default();
            self.add_plain(
                sheet.url,
                name,
                sheet.dir,
                browser,
                sheet.early,
                paused,
                window,
                cx,
            );
        }
        if !self.add_window_alive() {
            crate::add_window::focus_main(&self.focus.clone(), cx);
        }
    }
    /// The torrent section of the Add sheet. It shares the sheet with links and
    /// videos: only the contents change once a magnet / `.torrent` is detected.
    pub(crate) fn torrent_picker(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let Some(meta) = sheet.torrent_meta.as_ref() else {
            let status = if !sheet.torrent_status.is_empty() {
                sheet.torrent_status.clone()
            } else if sheet.parsing {
                tr("Reading the torrent...").to_owned()
            } else {
                String::new()
            };
            return v_flex()
                .w_full()
                .pt(px(12.))
                .items_center()
                .when(!status.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(t.text_secondary)
                            .child(status),
                    )
                })
                .into_any_element();
        };
        let files: Vec<usize> = meta
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| !file.padding)
            .map(|(index, _)| index)
            .collect();
        let total = files.len();
        let picked = files
            .iter()
            .filter(|index| sheet.torrent_checked.get(**index).copied().unwrap_or(false))
            .count();
        let selected_size: u64 = files
            .iter()
            .filter(|index| sheet.torrent_checked.get(**index).copied().unwrap_or(false))
            .filter_map(|index| meta.files.get(*index))
            .map(|file| file.size)
            .sum();
        let display_name = if sheet.filename.trim().is_empty() {
            meta.name.clone()
        } else {
            sheet.filename.trim().to_owned()
        };
        let mut body = v_flex().w_full();

        // Name row: BT folder icon, two-line torrent name, blue pencil.
        let name_area: AnyElement = if sheet.name_editing {
            div()
                .flex_1()
                .min_w_0()
                .h(px(30.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.dialog_border)
                .bg(t.surface)
                .px(px(8.))
                .flex()
                .items_center()
                .child(
                    ModernInput::new(&sheet.filename_input).w_full(),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .text_size(rems(0.9375))
                .text_color(t.text_primary)
                .whitespace_normal()
                .line_clamp(2)
                .child(display_name)
                .into_any_element()
        };
        let edit_shell = cx.entity();
        let pencil = div()
            .id("bt-name-edit")
            .w(px(24.))
            .h(px(24.))
            .flex_shrink_0()
            .rounded(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(t.neutral_soft))
            .on_click(move |_, window, cx| {
                edit_shell.update(cx, |shell, cx| {
                    if let Some(sheet) = &mut shell.surfaces.add {
                        sheet.name_editing = !sheet.name_editing;
                        if sheet.name_editing {
                            let focus = sheet.filename_input.read(cx).focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                    }
                    cx.notify();
                });
            })
            .child(
                Icon::new(if sheet.name_editing {
                    IconName::Check
                } else {
                    IconName::Pencil
                })
                .with_size(px(18.))
                .text_color(t.dialog_accent),
            );
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .pl(px(19.))
                .pr(px(19.))
                .child(
                    img(crate::assets::icon::FIC_BTFOLDER)
                        .w(px(34.))
                        .h(px(34.))
                        .flex_shrink_0(),
                )
                .child(name_area)
                .child(pencil),
        );

        let header = h_flex()
            .w_full()
            .h(px(28.))
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(t.dialog_border)
            .text_size(rems(0.875))
            .text_color(t.text_primary)
            .child(
                div()
                    .w(px(327.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(12.))
                    .child(tr("File name")),
            )
            .child(
                div()
                    .w(px(62.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .border_l_1()
                    .border_color(t.dialog_border)
                    .child(tr("Type")),
            )
            .child(
                div()
                    .w(px(89.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .border_l_1()
                    .border_color(t.dialog_border)
                    .child(tr("Size")),
            )
            .child(div().flex_1());
        let mut rows = v_flex().w_full();
        for index in &files {
            let index = *index;
            let file = &meta.files[index];
            let checked = sheet.torrent_checked.get(index).copied().unwrap_or(false);
            let priority = mdm_core::torrent::level_at(&sheet.torrent_priorities, index);
            let path = file.path.to_string_lossy().replace('\\', "/");
            let type_label = preview_type(&path);
            let size_label = thunder_size(file.size);
            let name_label = file.path.to_string_lossy().to_string();
            let icon = torrent_file_icon(&path);
            let row = h_flex()
                .id(gpui_kit::SharedString::from(format!("torrent-row-{index}")))
                .role(Role::Button)
                .aria_label(name_label.clone())
                .w_full()
                .h(px(26.))
                .items_center()
                .hover(move |s| s.bg(t.neutral_soft))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    if let Some(sheet) = &mut this.surfaces.add {
                        if let Some(on) = sheet.torrent_checked.get_mut(index) {
                            *on = !*on;
                            if !*on {
                                sheet.torrent_priorities = mdm_core::torrent::levels_with(
                                    &sheet.torrent_priorities,
                                    index,
                                    mdm_core::torrent::FilePriority::Skip,
                                );
                            }
                        }
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                        use mdm_core::torrent::FilePriority;
                        let shell = cx.entity();
                        let mut rows: Vec<ContextMenuRow> = Vec::new();
                        for each in FilePriority::ALL {
                            let action_shell = shell.clone();
                            let is_checked = if each == FilePriority::Skip {
                                !checked
                            } else {
                                checked && each == priority
                            };
                            rows.push(ContextMenuRow::Item(
                                ContextMenuItem::new(
                                    super::downloads::priority_label(each),
                                    move |_, _, app| {
                                        let shell = action_shell.clone();
                                        app.update_entity(&shell, |shell, cx| {
                                            if let Some(sheet) = &mut shell.surfaces.add {
                                                let skip = each == FilePriority::Skip;
                                                sheet.torrent_priorities =
                                                    mdm_core::torrent::levels_with_many(
                                                        &sheet.torrent_priorities,
                                                        &[index],
                                                        each,
                                                    );
                                                if let Some(on) =
                                                    sheet.torrent_checked.get_mut(index)
                                                {
                                                    *on = !skip;
                                                }
                                            }
                                            cx.notify();
                                        });
                                    },
                                )
                                .checked(is_checked),
                            ));
                        }
                        this.open_context_menu(event.position, rows, cx);
                    }),
                )
                .child(
                    h_flex()
                        .w(px(327.))
                        .h_full()
                        .items_center()
                        .pl(px(8.))
                        .gap(px(6.))
                        .child(
                            div()
                                .w(px(18.))
                                .flex()
                                .justify_center()
                                .child(thunder_check_square(checked, true, &t)),
                        )
                        .child(img(icon).w(px(18.)).h(px(18.)).flex_shrink_0())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(rems(0.875))
                                .text_color(t.text_primary)
                                .child(name_label),
                        ),
                )
                .child(
                    div()
                        .w(px(62.))
                        .pl(px(6.))
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child(type_label),
                )
                .child(
                    div()
                        .w(px(89.))
                        .pl(px(6.))
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child(size_label),
                )
                .child(div().flex_1());
            rows = rows.child(row);
        }
        let table = div()
            .w(px(480.))
            .h(px(260.))
            .mx(px(20.))
            .mt(px(29.))
            .flex()
            .flex_col()
            .rounded(px(4.))
            .border_1()
            .border_color(t.dialog_border)
            .bg(t.surface)
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .when(total == 0, |this| {
                        this.child(
                            div()
                                .w_full()
                                .pt(px(24.))
                                .flex()
                                .justify_center()
                                .text_size(rems(0.8125))
                                .text_color(t.text_tertiary)
                                .child(tr("No files")),
                        )
                    })
                    .child(rows),
            );
        body = body.child(table);

        // 全选 / 视频 / 音乐 / 图片 / 其他 are type toggles, as Thunder's
        // AXCheckBox titles are: a type with no files is greyed and inert.
        let mut cats = h_flex().items_center().gap(px(10.));
        for (kind, key, label) in [
            (TorrentKind::All, "all", tr("Select all")),
            (TorrentKind::Video, "video", tr("Video")),
            (TorrentKind::Music, "music", tr("Music")),
            (TorrentKind::Image, "image", tr("Image")),
            (TorrentKind::Other, "other", tr("Other")),
        ] {
            let members: Vec<usize> = if kind == TorrentKind::All {
                files.clone()
            } else {
                files
                    .iter()
                    .copied()
                    .filter(|index| {
                        let path = meta.files[*index].path.to_string_lossy();
                        TorrentKind::of(&path) == kind
                    })
                    .collect()
            };
            let enabled = !members.is_empty();
            let checked = enabled
                && members
                    .iter()
                    .all(|index| sheet.torrent_checked.get(*index).copied().unwrap_or(false));
            let shell = cx.entity();
            let click_members = members.clone();
            let mut item = h_flex()
                .id(gpui_kit::SharedString::from(format!("bt-kind-{key}")))
                .h(px(18.))
                .flex_shrink_0()
                .items_center()
                .gap(px(3.))
                .when(enabled, |this| this.cursor_pointer())
                .child(thunder_check_square(checked, enabled, &t))
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(rems(0.8125))
                        .text_color(if enabled {
                            t.text_primary
                        } else {
                            t.text_tertiary
                        })
                        .child(label),
                );
            if enabled {
                item = item.on_click(move |_, _, cx| {
                    shell.update(cx, |shell, cx| {
                        if let Some(sheet) = &mut shell.surfaces.add {
                            let turn_on = !click_members.iter().all(|index| {
                                sheet.torrent_checked.get(*index).copied().unwrap_or(false)
                            });
                            for index in &click_members {
                                if let Some(on) = sheet.torrent_checked.get_mut(*index) {
                                    *on = turn_on;
                                }
                                if !turn_on {
                                    sheet.torrent_priorities = mdm_core::torrent::levels_with(
                                        &sheet.torrent_priorities,
                                        *index,
                                        mdm_core::torrent::FilePriority::Skip,
                                    );
                                }
                            }
                        }
                        cx.notify();
                    });
                });
            }
            cats = cats.child(item);
        }
        let summary = fmt(
            &tn(
                picked as u64,
                "Selected {n} file, {size} total",
                "Selected {n} files, {size} total",
            ),
            &[
                ("n", &data(picked as u64)),
                ("size", &data(thunder_size(selected_size))),
            ],
        );
        body = body.child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap_y(px(6.))
                .items_center()
                .justify_between()
                .px(px(19.))
                .mt(px(36.))
                .child(cats)
                .child(
                    div()
                        .min_w_0()
                        .text_size(rems(0.8125))
                        .text_color(t.text_secondary)
                        .child(summary),
                ),
        );
        if let Some(free) = mdm_core::startcheck::free_space(&sheet.dir) {
            let text = fmt(
                tr("Disk free: {size}"),
                &[("size", &data(thunder_size(free)))],
            );
            body = body.child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .px(px(20.))
                    .pt(px(4.))
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(t.text_secondary)
                            .child(text),
                    ),
            );
        }
        if !sheet.torrent_status.is_empty() {
            body = body.child(
                div()
                    .px(px(24.))
                    .pt(px(8.))
                    .text_size(rems(0.75))
                    .text_color(t.danger)
                    .child(sheet.torrent_status.clone()),
            );
        }
        body.into_any_element()
    }

    /// The screenshots' chips for the Subtitles list: None, All the
    /// uploader's, then each language (#68, #2670). Shared by a single video
    /// and a playlist.
    fn subtitle_choice_row(
        &self,
        options: Vec<(usize, String)>,
        selected: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toggles = options
            .into_iter()
            .map(|(index, label)| {
                Toggle::new(ElementId::Name(format!("subtitle-choice-{index}").into()))
                    .label(label)
                    .selected(selected == index)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if let Some(sheet) = &mut this.surfaces.add {
                            sheet.subtitle_index = index;
                        }
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        ToggleGroup::new("subtitle-choices")
            .children(toggles)
            .into_any_element()
    }

    /// One tickable file of the video picker's table: its checkbox, the file's
    /// icon and name, its type and its size.
    fn video_file_row(
        &self,
        t: &Tokens,
        id: ElementId,
        checked: bool,
        icon: &'static str,
        label: String,
        type_label: String,
        size_label: String,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let t = *t;
        h_flex()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .w_full()
            .h(px(26.))
            .items_center()
            .hover(move |s| s.bg(t.neutral_soft))
            .on_click(on_click)
            .child(
                h_flex()
                    .w(px(327.))
                    .h_full()
                    .items_center()
                    .pl(px(8.))
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(18.))
                            .flex()
                            .justify_center()
                            .child(thunder_check_square(checked, true, &t)),
                    )
                    .child(img(icon).w(px(18.)).h(px(18.)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.875))
                            .text_color(t.text_primary)
                            .child(label),
                    ),
            )
            .child(
                div()
                    .w(px(62.))
                    .pl(px(6.))
                    .text_size(rems(0.875))
                    .text_color(t.text_primary)
                    .child(type_label),
            )
            .child(
                div()
                    .w(px(89.))
                    .pl(px(6.))
                    .text_size(rems(0.875))
                    .text_color(t.text_primary)
                    .child(size_label),
            )
            .child(div().flex_1())
            .into_any_element()
    }

    /// Keep the top name in step with the picker's ticks.
    fn sync_picker_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lookup) = self.video_lookup.as_ref() else {
            return;
        };
        let Some(sheet) = self.surfaces.add.as_mut() else {
            return;
        };
        let selected = selected_video_indices(lookup, sheet);
        let cover = lookup.thumbnail && sheet.thumb_checked;
        let subs = (0..lookup.subtitles.len())
            .filter(|index| sheet.subs_checked.get(*index).copied().unwrap_or(false))
            .count();
        let Some(name) = video_picker_name(
            &lookup.qualities,
            &selected,
            cover,
            subs,
            &sheet.filename,
            sheet.container,
        ) else {
            return;
        };
        sheet.filename = name.clone();
        sheet.filename_auto = name.clone();
        let input = sheet.filename_input.clone();
        input.update(cx, |state, cx| state.set_value(name, window, cx));
    }

    /// The video section of the video-task dialog: the same file table as the
    /// BT picker — the page's streams, its picture and each subtitle language
    /// as tickable files — with 全选 / 视频 / 音频 / 封面 / 字幕 toggles, the
    /// summary and disk-free line, and the "put them into the video" choice
    /// once a stream and some subtitles are both ticked.
    pub(crate) fn video_picker(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let mut column = v_flex().w_full().gap(px(6.));
        // The look-up's own line ("Looking up the qualities…", a failure)
        // keeps its height whether it says anything or not, so its words never
        // move the list below it.
        column = column.child(
            div()
                .w_full()
                .h(px(18.))
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .when(!self.video_state.is_empty(), |this| {
                    this.child(self.video_state.clone())
                }),
        );
        if let Some(actions) = self.video_helper_actions(&t, cx) {
            column = column.child(actions);
        }
        if let Some(lookup) = &self.video_lookup {
            let selected = selected_video_indices(lookup, sheet);
            let subs_ticked = (0..lookup.subtitles.len())
                .filter(|index| sheet.subs_checked.get(*index).copied().unwrap_or(false))
                .count();
            let mut rows = v_flex().w_full();
            for (index, quality) in lookup.qualities.iter().enumerate() {
                let checked = sheet.video_checked.get(index).copied().unwrap_or(false);
                let label = quality.text();
                let icon = if quality.height.is_some() {
                    crate::assets::icon::FIC_VIDEO
                } else {
                    crate::assets::icon::FIC_MUSIC
                };
                rows = rows.child(self.video_file_row(
                    &t,
                    ElementId::Name(format!("video-quality-{index}").into()),
                    checked,
                    icon,
                    label,
                    quality.ext.to_ascii_uppercase(),
                    quality_size(quality.size, quality.approx),
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let Some(lookup) = this.video_lookup.as_ref() else {
                            return;
                        };
                        let Some(sheet) = this.surfaces.add.as_mut() else {
                            return;
                        };
                        if sheet.video_checked.len() != lookup.qualities.len() {
                            sheet.video_checked = vec![false; lookup.qualities.len()];
                            if let Some(first) = sheet.video_checked.first_mut() {
                                *first = true;
                            }
                        }
                        if let Some(on) = sheet.video_checked.get_mut(index) {
                            *on = !*on;
                        }
                        sheet.quality_index = Some(index);
                        this.sync_picker_name(window, cx);
                        cx.notify();
                    }),
                ));
            }
            // The page's picture (#3524): a file of its own, listed only when
            // the page names one.
            if lookup.thumbnail {
                rows = rows.child(self.video_file_row(
                    &t,
                    ElementId::Name("video-cover".into()),
                    sheet.thumb_checked,
                    crate::assets::icon::FIC_IMAGE,
                    tr("Cover").to_owned(),
                    "JPG".to_owned(),
                    "-".to_owned(),
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        let Some(sheet) = this.surfaces.add.as_mut() else {
                            return;
                        };
                        sheet.thumb_checked = !sheet.thumb_checked;
                        this.sync_picker_name(window, cx);
                        cx.notify();
                    }),
                ));
            }
            // Every subtitle language the page offers (#2542): a file of its
            // own, saved beside the video or put into it.
            for (index, subtitle) in lookup.subtitles.iter().enumerate() {
                let checked = sheet.subs_checked.get(index).copied().unwrap_or(false);
                rows = rows.child(self.video_file_row(
                    &t,
                    ElementId::Name(format!("video-subtitle-{index}").into()),
                    checked,
                    crate::assets::icon::FIC_TEXT,
                    subtitle.name.clone(),
                    "SRT".to_owned(),
                    "-".to_owned(),
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let Some(lookup) = this.video_lookup.as_ref() else {
                            return;
                        };
                        let Some(sheet) = this.surfaces.add.as_mut() else {
                            return;
                        };
                        if sheet.subs_checked.len() != lookup.subtitles.len() {
                            sheet.subs_checked = vec![false; lookup.subtitles.len()];
                        }
                        if let Some(on) = sheet.subs_checked.get_mut(index) {
                            *on = !*on;
                        }
                        this.sync_picker_name(window, cx);
                        cx.notify();
                    }),
                ));
            }
            let empty = lookup.qualities.is_empty()
                && !lookup.thumbnail
                && lookup.subtitles.is_empty();
            let table = div()
                .w_full()
                .h(px(260.))
                .mt(px(4.))
                .flex()
                .flex_col()
                .rounded(px(4.))
                .border_1()
                .border_color(t.dialog_border)
                .bg(t.surface)
                .overflow_hidden()
                .child(self.picker_table_header(&t))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .when(empty, |this| {
                            this.child(
                                div()
                                    .w_full()
                                    .pt(px(24.))
                                    .flex()
                                    .justify_center()
                                    .text_size(rems(0.8125))
                                    .text_color(t.text_tertiary)
                                    .child(tr("No files")),
                            )
                        })
                        .child(rows),
                );
            column = column.child(table);

            // The BT table's bottom row, with the same category checkboxes:
            // 全选 ticks every file, 视频 only the picture-and-sound streams,
            // 音频 only the sound-only ones, 封面 the page's picture and 字幕
            // every subtitle language it offers.
            let mut all_rows: Vec<VideoRow> = (0..lookup.qualities.len())
                .map(VideoRow::Quality)
                .collect();
            if lookup.thumbnail {
                all_rows.push(VideoRow::Cover);
            }
            all_rows.extend((0..lookup.subtitles.len()).map(VideoRow::Subtitle));
            let video_rows: Vec<VideoRow> = lookup
                .qualities
                .iter()
                .enumerate()
                .filter(|(_, q)| q.height.is_some())
                .map(|(index, _)| VideoRow::Quality(index))
                .collect();
            let audio_rows: Vec<VideoRow> = lookup
                .qualities
                .iter()
                .enumerate()
                .filter(|(_, q)| q.height.is_none())
                .map(|(index, _)| VideoRow::Quality(index))
                .collect();
            let cover_rows: Vec<VideoRow> = lookup
                .thumbnail
                .then_some(VideoRow::Cover)
                .into_iter()
                .collect();
            let subtitle_rows: Vec<VideoRow> = (0..lookup.subtitles.len())
                .map(VideoRow::Subtitle)
                .collect();
            let total_size = selected.iter().try_fold(0u64, |sum, index| {
                lookup.qualities.get(*index).and_then(|q| q.size).map(|size| sum + size)
            });
            let approx = selected.iter().any(|index| {
                lookup
                    .qualities
                    .get(*index)
                    .is_some_and(|q| q.approx || q.size.is_none())
            });
            let size_label = if selected.is_empty() {
                "-".to_owned()
            } else if let Some(size) = total_size {
                quality_size(Some(size), approx)
            } else {
                "-".to_owned()
            };
            let picked = selected.len()
                + usize::from(lookup.thumbnail && sheet.thumb_checked)
                + subs_ticked;
            let summary = fmt(
                &tn(
                    picked as u64,
                    "Selected {n} file, {size} total",
                    "Selected {n} files, {size} total",
                ),
                &[("n", &data(picked as u64)), ("size", &data(size_label))],
            );
            let mut cats = h_flex().items_center().gap(px(10.));
            for (members, key, label) in [
                (all_rows, "all", tr("Select all")),
                (video_rows, "video", tr("Video")),
                (audio_rows, "audio", tr("Audio")),
                (cover_rows, "cover", tr("Cover")),
                (subtitle_rows, "subtitles", tr("Subtitles")),
            ] {
                let enabled = !members.is_empty();
                let checked = enabled
                    && members
                        .iter()
                        .all(|row| video_row_checked(sheet, lookup, *row));
                let mut item = h_flex()
                    .id(gpui_kit::SharedString::from(format!("video-kind-{key}")))
                    .h(px(18.))
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(3.))
                    .when(enabled, |this| this.cursor_pointer())
                    .child(thunder_check_square(checked, enabled, &t))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(rems(0.8125))
                            .text_color(if enabled {
                                t.text_primary
                            } else {
                                t.text_tertiary
                            })
                            .child(label),
                    );
                if enabled {
                    item = item.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let Some(lookup) = this.video_lookup.as_ref() else {
                            return;
                        };
                        let Some(sheet) = this.surfaces.add.as_mut() else {
                            return;
                        };
                        let turn_on = !members
                            .iter()
                            .all(|row| video_row_checked(sheet, lookup, *row));
                        for row in &members {
                            set_video_row(sheet, lookup, *row, turn_on);
                        }
                        this.sync_picker_name(window, cx);
                        cx.notify();
                    }));
                }
                cats = cats.child(item);
            }
            column = column.child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_y(px(6.))
                    .items_center()
                    .justify_between()
                    .mt(px(16.))
                    .child(cats)
                    .child(
                        div()
                            .min_w_0()
                            .text_size(rems(0.8125))
                            .text_color(t.text_secondary)
                            .child(summary),
                    ),
            );
            if let Some(free) = mdm_core::startcheck::free_space(&sheet.dir) {
                let text = fmt(
                    tr("Disk free: {size}"),
                    &[("size", &data(thunder_size(free)))],
                );
                column = column.child(
                    h_flex().w_full().justify_end().pt(px(2.)).child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(t.text_secondary)
                            .child(text),
                    ),
                );
            }

            // Subtitles beside the video or inside it (#2542): the choice is
            // the person's own once a stream and some subtitles are both
            // ticked (ffmpeg puts them in); subtitles on their own are files.
            let ffmpeg = mdm_core::helpers::status(mdm_core::helpers::HelperKind::Ffmpeg).is_some();
            // The choice to put the subtitles into the video (or a line saying
            // they stay files) keeps its height too: ticking a subtitle row
            // must not move anything else.
            let mut tail = div().w_full().h(px(26.)).flex_shrink_0().flex().items_center();
            if subs_ticked > 0 && !selected.is_empty() && ffmpeg {
                tail = tail.child(
                    Button::new("embed-subs")
                        .label(if sheet.embed_subs {
                            tr("Put them into the video")
                        } else {
                            tr("Keep subtitles beside the video")
                        })
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            if let Some(sheet) = &mut this.surfaces.add {
                                sheet.embed_subs = !sheet.embed_subs;
                            }
                            cx.notify();
                        })),
                );
            } else if subs_ticked > 0 {
                tail = tail.child(
                    div()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(tr("Subtitles are saved as files")),
                );
            }
            column = column.child(tail);
        }
        column.into_any_element()
    }

    /// Add each ticked video of a playlist as its own download, all with one
    /// quality, into a folder named after the list. The entries' own pages are
    /// downloaded (not the playlist address), with the browser's context.
    fn add_playlist(&mut self, list: &super::browser::PlaylistState, sheet: &AddSheet, cx: &mut Context<Self>) {
        let folder_name = if sheet.filename.trim().is_empty() {
            list.title.clone()
        } else {
            sheet.filename.trim().to_owned()
        };
        let folder = sheet.dir.join(sanitize_folder(&folder_name));
        // The best quality for every video, merged when ffmpeg can join the
        // streams; otherwise a single stream yt-dlp can save as-is.
        let merge = mdm_core::helpers::status(mdm_core::helpers::HelperKind::Ffmpeg).is_some();
        let selector = if merge { "bv*+ba/b" } else { "b" };
        // The file a playlist's videos go into (#2667): the picker's choice,
        // an MKV only with ffmpeg (they are videos all the way).
        let container = if merge {
            sheet.container
        } else {
            mdm_core::video::VideoContainer::Mp4
        };
        let ext = match container {
            mdm_core::video::VideoContainer::Mkv => "mkv",
            mdm_core::video::VideoContainer::Mp4 => "mp4",
        };
        // A playlist's videos named from a template (#2653): each name filled
        // for its video (its number padded to the list's size), cleaned as
        // any name a site gave is.
        let template = if list.template.trim().is_empty() {
            mdm_core::settings::default_playlist_name_template()
        } else {
            list.template.clone()
        };
        let width = mdm_core::video::playlist_number_width(list.total, &list.entries);
        // The Subtitles row's choice for every video (#2670), none for a
        // sound-only playlist; put into the videos only with ffmpeg.
        let chosen = mdm_core::video::chosen_subs(
            &list.subtitles,
            sheet.subtitle_index,
            sheet.embed_subs,
        );
        let video_subs = mdm_core::video::LookupSubs {
            embed: chosen.embed && merge,
            ..chosen.clone()
        };
        let mut added = 0usize;
        for (entry, on) in list.entries.iter().zip(&list.checked) {
            if !*on || entry.unavailable {
                continue;
            }
            let filled = mdm_core::video::playlist_name(&template, entry, width);
            let name = suggested_filename(&filled, ext);
            self.start_video(
                entry.url.clone(),
                selector.to_owned(),
                folder.clone(),
                name,
                list.context.clone(),
                None,
                video_subs.clone(),
                container,
                cx,
            );
            added += 1;
        }
        // The Subtitles choice is offered again for the next video or list.
        if self.settings.video_subs != chosen {
            self.settings.video_subs = chosen;
            self.persist_settings();
        }
        self.video_state = if added == 0 {
            tr("No videos selected").into()
        } else {
            fmt(tr("Added {count} videos"), &[("count", &data(added))])
        };
    }

    /// The playlist section of the Add sheet: the videos as they are listed,
    /// each tickable, and one quality for all of them.
    pub(crate) fn playlist_picker(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(list) = &self.video_list else {
            return v_flex().into_any_element();
        };
        let mut column = v_flex().w_full().gap_1();
        let count = list.entries.len();
        let picked = list.checked.iter().filter(|on| **on).count();
        let status = match (list.total, list.done) {
            (Some(total), true) => {
                let template = tn(
                    total,
                    "{title}: {listed} of {total} video listed",
                    "{title}: {listed} of {total} videos listed",
                );
                fmt(
                    &template,
                    &[
                        ("title", &list.title),
                        ("listed", &data(count)),
                        ("total", &data(total as usize)),
                    ],
                )
            }
            (Some(total), false) => fmt(
                tr("Listing the videos: {n} of {total}"),
                &[("n", &data(count)), ("total", &data(total as usize))],
            ),
            (None, _) => fmt(tr("Listing the videos: {n}"), &[("n", &data(count))]),
        };
        column = column.child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(list.title.clone()),
        );
        column = column.child(div().text_xs().child(status));
        if let Some(error) = &list.error {
            column = column.child(
                div()
                    .text_xs()
                    .text_color(t.danger)
                    .child(error.clone()),
            );
        }
        column = column.child(
            Button::new("toggle-all-videos")
                .label(if picked == count {
                    tr("Select none")
                } else {
                    tr("Select all")
                })
                .ghost()
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    if let Some(list) = &mut this.video_list {
                        let all = list.checked.iter().all(|on| *on);
                        for on in &mut list.checked {
                            *on = !all;
                        }
                    }
                    cx.notify();
                })),
        );
        // A playlist's File names (#2653): a template such as
        // "{number} - {title}", a field added below it, and the first ticked
        // video's file as it will be saved.
        let template = if list.template.trim().is_empty() {
            mdm_core::settings::default_playlist_name_template()
        } else {
            list.template.clone()
        };
        column = column.child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr("File names")),
        );
        column = column.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&list.template_input).small().w_full()),
                )
                .child(
                    Button::new("playlist-add-field")
                        .label(tr("Add a field"))
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            if let Some(list) = &mut this.video_list {
                                list.show_fields = !list.show_fields;
                            }
                            cx.notify();
                        })),
                ),
        );
        if list.show_fields {
            let fields = [
                ("{number}", tr("Number in the list")),
                ("{title}", tr("Title")),
                ("{channel}", tr("Channel")),
                ("{date}", tr("Upload date")),
                ("{id}", tr("Video id")),
            ];
            let mut chips = h_flex().gap_1().flex_wrap();
            for (ix, (field, label)) in fields.into_iter().enumerate() {
                chips = chips.child(
                    Button::new(("playlist-field", ix as u32))
                        .label(label)
                        .ghost()
                        .small()
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let Some(list) = &mut this.video_list else {
                                return;
                            };
                            let next = mdm_core::video::template_with_field(&list.template, field);
                            list.template = next.clone();
                            let input = list.template_input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value(next.clone(), window, cx)
                            });
                            this.settings.playlist_name_template = next;
                            this.persist_settings();
                            cx.notify();
                        })),
                );
            }
            column = column.child(chips);
        }
        // The first ticked video's file as it will be saved (cleaned, with
        // its type): the preview under the template.
        let chosen_entry = list
            .entries
            .iter()
            .enumerate()
            .find(|(ix, _)| list.checked.get(*ix).copied().unwrap_or(false))
            .map(|(_, entry)| entry)
            .or_else(|| list.entries.first());
        if let Some(entry) = chosen_entry {
            let merge =
                mdm_core::helpers::status(mdm_core::helpers::HelperKind::Ffmpeg).is_some();
            let container = if merge {
                self.surfaces
                    .add
                    .as_ref()
                    .map(|s| s.container)
                    .unwrap_or(mdm_core::video::VideoContainer::Mp4)
            } else {
                mdm_core::video::VideoContainer::Mp4
            };
            let ext = match container {
                mdm_core::video::VideoContainer::Mkv => "mkv",
                mdm_core::video::VideoContainer::Mp4 => "mp4",
            };
            let width = mdm_core::video::playlist_number_width(list.total, &list.entries);
            let filled = mdm_core::video::playlist_name(&template, entry, width);
            let name = suggested_filename(&filled, ext);
            column = column.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(fmt(
                        tr("First file: {name}"),
                        &[("name", &i18n::isolate(&name))],
                    )),
            );
        }
        // A playlist's Subtitles row (#2670): the videos aren't looked up one
        // by one, so it offers the last choice's languages, the interface's
        // and English; the choice goes with every video.
        let selected_subs = self
            .surfaces
            .add
            .as_ref()
            .map(|s| s.subtitle_index)
            .unwrap_or(0);
        let mut sub_options: Vec<(usize, String)> = vec![
            (0, tr("None").to_owned()),
            (1, tr("All the uploader's").to_owned()),
        ];
        for (ix, sub) in list.subtitles.iter().enumerate() {
            let label = if sub.automatic {
                fmt(tr("{language}, automatic"), &[("language", &sub.name)])
            } else {
                sub.name.clone()
            };
            sub_options.push((ix + 2, label));
        }
        column = column
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("Subtitles")),
            )
            .child(self.subtitle_choice_row(sub_options, selected_subs, cx));
        let mut rows = v_flex()
            .gap_1()
            .max_h(rems(13.75))
            .overflow_y_scrollbar();
        for (index, entry) in list.entries.iter().enumerate() {
            let on = list.checked.get(index).copied().unwrap_or(false);
            rows = rows.child(
                div()
                    .px_2()
                    .h(rems(1.625))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(layout::RADIUS_SM)
                    .border_1()
                    .border_color(t.border)
                    .id(("playlist-entry", index as u32))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if let Some(list) = &mut this.video_list
                            && let Some(on) = list.checked.get_mut(index)
                        {
                            *on = !*on;
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(rems(1.0))
                            .flex()
                            .justify_center()
                            .child(if on { "✓" } else { "" }),
                    )
                    .child(div().text_xs().child(entry.title.clone())),
            );
        }
        column = column.child(rows);
        column.into_any_element()
    }

    /// Remembers a folder chosen in the new-task dialog's save dropdown or
    /// folder picker, newest first, and persists the settings.
    fn remember_add_dir(&mut self, dir: &std::path::Path) {
        // The common folders are always listed first; don't let picking them
        // push a custom recent folder out of the list.
        if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
            let common = [
                home.clone(),
                home.join("Downloads"),
                home.join("Desktop"),
                home.join("Movies"),
                home.join("Music"),
                home.join("Pictures"),
                home.join("Documents"),
            ];
            if common.iter().any(|path| path == dir) {
                return;
            }
        }
        let dir = dir.to_path_buf();
        self.settings.recent_add_dirs.retain(|kept| kept != &dir);
        self.settings.recent_add_dirs.insert(0, dir);
        self.settings.recent_add_dirs.truncate(6);
        self.persist_settings();
    }

    /// A folder's label in the save dropdown: its base name ("V2", "0x400").
    fn save_dir_label(path: &std::path::Path) -> String {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| path.display().to_string())
    }

    /// Thunder's save-folder dropdown choices: the common folders (下载,
    /// 用户目录, 桌面, 影片, 音乐, 图片, 文稿), then recently used folders,
    /// then the current folder if it isn't one of those yet.
    fn save_dir_choices(&self, sheet: &AddSheet) -> Vec<(String, std::path::PathBuf)> {
        let mut choices: Vec<(String, std::path::PathBuf)> = Vec::new();
        let mut push = |label: String, path: std::path::PathBuf| {
            if path.is_dir() && !choices.iter().any(|(_, kept)| kept == &path) {
                choices.push((label, path));
            }
        };
        if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
            push(tr("Downloads").to_owned(), home.join("Downloads"));
            let home_label = home
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| tr("Home").to_owned());
            push(home_label, home.clone());
            push(tr("Desktop").to_owned(), home.join("Desktop"));
            push(tr("Movies").to_owned(), home.join("Movies"));
            push(tr("Music").to_owned(), home.join("Music"));
            push(tr("Pictures").to_owned(), home.join("Pictures"));
            push(tr("Documents").to_owned(), home.join("Documents"));
        }
        for path in &self.settings.recent_add_dirs {
            if path.is_dir() && !choices.iter().any(|(_, kept)| kept == path) {
                choices.push((Self::save_dir_label(path), path.clone()));
            }
        }
        if sheet.dir.is_dir() && !choices.iter().any(|(_, kept)| kept == &sheet.dir) {
            choices.push((Self::save_dir_label(&sheet.dir), sheet.dir.clone()));
        }
        choices
    }

    /// The save-folder dropdown above the folder field: a macOS-style white
    /// rounded menu, 24px rows with a 16px folder icon; the current folder is
    /// a blue row (#44ACFE) with a white check and white label.
    fn save_dir_menu(
        &self,
        t: &Tokens,
        window: &Window,
        sheet: &AddSheet,
        window_w: Pixels,
        window_h: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let choices = self.save_dir_choices(sheet);
        let field = sheet.dir_field_bounds.get();
        // Like Thunder's native popup menu: slightly narrower than the field,
        // shifted a little left and covering the field down to its bottom edge
        // so the blue arrow button stays visible on the right.
        let min_w = field
            .map(|bounds| (bounds.size.width - px(14.)).max(px(220.)))
            .unwrap_or(px(332.));
        let max_label_w = gpui_kit_modern::text::max_text_width(
            window,
            choices.iter().map(|(label, _)| label.as_str()),
            px(15.),
            FontWeight::NORMAL,
        );
        let width = gpui_kit_modern::components::menu::menu_panel_width(
            max_label_w,
            px(68.),
            px(5.),
            min_w,
            window_w - px(16.),
        );
        let height = px(choices.len() as f32 * 24. + 10.);
        let (x, y) = match field {
            Some(bounds) => {
                let mut x = bounds.origin.x - px(12.);
                if x < px(8.) {
                    x = px(8.);
                }
                let max_x = window_w - width - px(8.);
                if max_x > px(8.) && x > max_x {
                    x = max_x;
                }
                (
                    x,
                    (bounds.origin.y + bounds.size.height - height).max(px(8.)),
                )
            }
            None => (px(120.), px(160.)),
        };
        let shell = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, (label, path)) in choices.iter().enumerate() {
            let selected = path == &sheet.dir;
            let item_shell = shell.clone();
            let item_path = path.clone();
            let item_label = label.clone();
            let row = h_flex()
                .id(gpui_kit::SharedString::from(format!("save-dir-{index}")))
                .role(Role::Button)
                .aria_label(label.clone())
                .w_full()
                .h(px(24.))
                .rounded(px(6.))
                .items_center()
                .when(selected, |this| this.bg(t.dialog_select))
                .when(!selected, |this| {
                    this.hover(move |style| style.bg(t.menu_hover))
                })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    item_shell.update(cx, |shell, cx| {
                        let just_opened = shell.surfaces.add.as_ref().is_some_and(|sheet| {
                            sheet.dir_menu_open
                                && sheet.dir_menu_opened_at.is_some_and(|opened| {
                                    opened.elapsed()
                                        < std::time::Duration::from_millis(200)
                                })
                        });
                        if just_opened {
                            return;
                        }
                        if let Some(sheet) = &mut shell.surfaces.add {
                            sheet.dir = item_path.clone();
                            sheet.dir_menu_open = false;
                            sheet.dir_menu_opened_at = None;
                            let input = sheet.dir_input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value(item_path.display().to_string(), window, cx)
                            });
                        }
                        shell.remember_add_dir(&item_path);
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .w(px(24.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |this| {
                            this.child(
                                Icon::new(IconName::Check)
                                    .with_size(px(13.))
                                    .text_color(t.accent_fg),
                            )
                        }),
                )
                .child(
                    Icon::new(IconName::FolderDown)
                        .with_size(px(16.))
                        .text_color(t.text_secondary),
                )
                .child(
                    div()
                        .ml(px(8.))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(rems(0.9375))
                        .text_color(if selected {
                            t.accent_fg
                        } else {
                            t.text_primary
                        })
                        .child(item_label),
                );
            rows.push(row.into_any_element());
        }
        let panel = menu_panel(&t, self.dark, width, px(5.), rows);
        dismissible_menu(shell, window_w, window_h, x, y, panel, |shell: &mut Shell| {
            if let Some(sheet) = &mut shell.surfaces.add {
                sheet.dir_menu_open = false;
                sheet.dir_menu_opened_at = None;
            }
        })
    }

    /// Opens the folder picker for the new-task dialog's save row.
    fn browse_add_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Choose the folder to save in").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    if let Some(sheet) = &mut this.surfaces.add {
                        sheet.dir = dir.clone();
                        sheet.dir_menu_open = false;
                        let input = sheet.dir_input.clone();
                        input.update(cx, |state, cx| {
                            state.set_value(dir.display().to_string(), window, cx)
                        });
                    }
                    this.remember_add_dir(&dir);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Thunder's save row: label (下载到: / 存储到:) + grey dropdown folder
    /// field (folder icon, base name, blue default double-arrow button) +
    /// grey 选择本地目录 button. No checkbox: local saving is the only choice.
    fn add_save_row(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        label: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        // Use the dropdown's own label for common folders (下载, 桌面, 影片…)
        // and the base name for any other folder (V2); the field and list
        // then always read the same.
        let folder = self
            .save_dir_choices(sheet)
            .into_iter()
            .find(|(_, path)| path == &sheet.dir)
            .map(|(label, _)| label)
            .unwrap_or_else(|| Self::save_dir_label(&sheet.dir));
        let bounds_cell = sheet.dir_field_bounds.clone();
        h_flex()
            .w_full()
            .h(px(30.))
            .px(px(24.))
            .items_center()
            .child(
                div()
                    .min_w(px(70.))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_size(rems(0.8125))
                    .text_color(t.text_secondary)
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .ml(px(12.))
                    .flex_1()
                    .min_w_0()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        if let Some(bounds) = bounds.first() {
                            bounds_cell.set(Some(*bounds));
                        }
                    })
                    .child(
                        div()
                            .id("add-dir-field")
                            .w_full()
                            .h(px(30.))
                            .rounded(px(6.))
                            .bg(t.dialog_field)
                            .pl(px(8.))
                            .pr(px(6.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.track))
                            .on_click(cx.listener(
                                |this: &mut Self, _: &ClickEvent, _window, cx| {
                                    if let Some(sheet) = &mut this.surfaces.add {
                                        sheet.dir_menu_open = !sheet.dir_menu_open;
                                        sheet.dir_menu_opened_at = if sheet.dir_menu_open {
                                            Some(std::time::Instant::now())
                                        } else {
                                            None
                                        };
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(
                                Icon::new(IconName::FolderDown)
                                    .with_size(px(20.))
                                    .text_color(t.text_secondary),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rems(0.875))
                                    .text_color(t.text_primary)
                                    .child(folder),
                            )
                            .child(
                                div()
                                    .w(px(18.))
                                    .h(px(18.))
                                    .flex_shrink_0()
                                    .rounded(px(4.))
                                    .bg(t.dialog_accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::ChevronsUpDown)
                                            .with_size(px(12.))
                                            .text_color(t.accent_fg),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .id("add-browse-dir")
                    .ml(px(13.))
                    .min_w(px(103.))
                    .px(px(10.))
                    .h(px(30.))
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .bg(t.dialog_field)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.track))
                    .text_size(rems(0.875))
                    .text_color(t.text_label)
                    .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
                        this.browse_add_dir(window, cx);
                    }))
                    .child(div().whitespace_nowrap().child(tr("Select local folder"))),
            )
            .into_any_element()
    }

    /// Step 1 of the new-task dialog: the 548×189 link box and Thunder's
    /// 548×240 file table (文件名 / 类型 / 大小, summary inside its bottom
    /// right), with a single plain link's name editable.
    fn thunder_link_step(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        links: &[String],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let mut column = v_flex().w_full().child(
            div()
                .w_full()
                .h(px(189.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.dialog_border)
                .bg(t.surface)
                .child(
                    ModernTextarea::new(&sheet.input).w_full().h(px(187.)),
                ),
        );
        let primary = links.first().cloned().unwrap_or_default();
        let plain: Vec<(usize, &String)> = links
            .iter()
            .enumerate()
            .filter(|(_, link)| {
                !is_torrent_link(link) && !looks_like_video(link) && !is_gallery_link(link)
            })
            .collect();
        if !plain.is_empty() {
            let editable = plain.len() == 1;
            let mut rows = v_flex().w_full();
            for (ix, link) in &plain {
                let ix = *ix;
                let checked = sheet.link_checked.get(ix).copied().unwrap_or(true);
                let name = file_hint(link);
                let type_label = preview_type(&name);
                let name_cell: AnyElement = if editable {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .child(
                            ModernInput::new(&sheet.filename_input).h(px(24.)).w_full(),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child(name)
                        .into_any_element()
                };
                rows = rows.child(
                    h_flex()
                        .w_full()
                        .h(px(27.))
                        .items_center()
                        .hover(move |s| s.bg(t.neutral_soft))
                        .child(
                            h_flex()
                                .w(px(267.))
                                .h_full()
                                .flex_shrink_0()
                                .items_center()
                                .pl(px(8.))
                                .gap(px(4.))
                                .child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!(
                                            "add-link-check-{ix}"
                                        )))
                                        .w(px(18.))
                                        .h(px(18.))
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                if let Some(sheet) = &mut this.surfaces.add {
                                                    if let Some(on) =
                                                        sheet.link_checked.get_mut(ix)
                                                    {
                                                        *on = !*on;
                                                    }
                                                }
                                                cx.notify();
                                            },
                                        ))
                                        .child(thunder_check_square(checked, true, &t)),
                                )
                                .child(name_cell),
                        )
                        .child(
                            div()
                                .w(px(45.))
                                .flex_shrink_0()
                                .pl(px(4.))
                                .text_size(rems(0.875))
                                .text_color(t.text_primary)
                                .child(type_label),
                        )
                        .child(
                            div()
                                .w(px(48.))
                                .flex_shrink_0()
                                .pl(px(2.))
                                .text_size(rems(0.875))
                                .text_color(t.text_primary)
                                .child("-"),
                        )
                        .child(div().flex_1()),
                );
            }
            let header = h_flex()
                .w_full()
                .h(px(28.))
                .flex_shrink_0()
                .items_center()
                .border_b_1()
                .border_color(t.dialog_border)
                .text_size(rems(0.875))
                .text_color(t.text_primary)
                .child(
                    div()
                        .w(px(267.))
                        .h_full()
                        .flex()
                        .items_center()
                        .pl(px(12.))
                        .child(tr("File name")),
                )
                .child(
                    div()
                        .w(px(45.))
                        .h_full()
                        .flex()
                        .items_center()
                        .pl(px(4.))
                        .border_l_1()
                        .border_color(t.dialog_border)
                        .child(tr("Type")),
                )
                .child(
                    div()
                        .w(px(48.))
                        .h_full()
                        .flex()
                        .items_center()
                        .pl(px(2.))
                        .border_l_1()
                        .border_color(t.dialog_border)
                        .child(tr("Size")),
                )
                .child(div().flex_1());
            let picked = plain
                .iter()
                .filter(|(ix, _)| sheet.link_checked.get(*ix).copied().unwrap_or(true))
                .count();
            let summary = fmt(
                &tn(
                    picked as u64,
                    "Selected {n} file, {size}",
                    "Selected {n} files, {size}",
                ),
                &[("n", &data(picked as u64)), ("size", &data("0 KB"))],
            );
            let table = div()
                .w_full()
                .h(px(240.))
                .mt(px(16.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.dialog_border)
                .bg(t.surface)
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(rows),
                )
                .child(
                    h_flex()
                        .w_full()
                        .h(px(24.))
                        .flex_shrink_0()
                        .items_center()
                        .justify_end()
                        .pr(px(18.))
                        .text_size(rems(0.8125))
                        .text_color(t.text_secondary)
                        .child(summary),
                );
            column = column.child(table);
        }
        // The look-up's own status: "正在查找节点..." / "正在读取种子..." /
        // the video tool's line, or why a look-up failed.
        let status = if sheet.parsing {
            if sheet.torrent {
                if sheet.torrent_status.is_empty() {
                    tr("Reading the torrent...").to_owned()
                } else {
                    sheet.torrent_status.clone()
                }
            } else if sheet.gallery {
                if sheet.gallery_status.is_empty() {
                    tr("Looking up the gallery…").to_owned()
                } else {
                    sheet.gallery_status.clone()
                }
            } else if self.video_state.is_empty() {
                tr("Looking for peers...").to_owned()
            } else {
                self.video_state.clone()
            }
        } else if sheet.torrent
            && sheet.parse_started
            && sheet.torrent_meta.is_none()
            && !sheet.torrent_status.is_empty()
        {
            sheet.torrent_status.clone()
        } else if sheet.gallery && !sheet.gallery_status.is_empty() {
            sheet.gallery_status.clone()
        } else if looks_like_video(&primary)
            && self.video_lookup.is_none()
            && self.video_list.is_none()
            && !self.video_state.is_empty()
        {
            self.video_state.clone()
        } else {
            String::new()
        };
        // The look-up's line ("Reading the torrent...", a failure) keeps its
        // height whether it says anything or not: its words never move what
        // sits under it.
        let failed = !sheet.parsing
            && ((sheet.torrent && sheet.torrent_meta.is_none())
                || (sheet.gallery && sheet.gallery_preview.is_none())
                || (looks_like_video(&primary) && self.video_lookup.is_none()));
        column = column.child(
            div()
                .w_full()
                .h(px(26.))
                .flex_shrink_0()
                .pt(px(8.))
                .text_size(rems(0.75))
                .text_color(if failed { t.danger } else { t.text_secondary })
                .when(!status.is_empty(), |this| this.child(status)),
        );
        let _ = cx;
        column.into_any_element()
    }

    /// The next-dialog header shared by the BT, video and image file pickers:
    /// a 34×34 file-type icon, the name (editable through the pencil) and the
    /// blue pencil, exactly as the BT task's top row.
    fn picker_name_row(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        icon: &'static str,
        display_name: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let name_area: AnyElement = if sheet.name_editing {
            div()
                .flex_1()
                .min_w_0()
                .h(px(30.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.dialog_border)
                .bg(t.surface)
                .px(px(8.))
                .flex()
                .items_center()
                .child(ModernInput::new(&sheet.filename_input).w_full())
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .text_size(rems(0.9375))
                .text_color(t.text_primary)
                .whitespace_normal()
                .line_clamp(2)
                .child(display_name.to_owned())
                .into_any_element()
        };
        let edit_shell = cx.entity();
        let pencil = div()
            .id("bt-name-edit")
            .w(px(24.))
            .h(px(24.))
            .flex_shrink_0()
            .rounded(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(t.neutral_soft))
            .on_click(move |_, window, cx| {
                edit_shell.update(cx, |shell, cx| {
                    if let Some(sheet) = &mut shell.surfaces.add {
                        sheet.name_editing = !sheet.name_editing;
                        if sheet.name_editing {
                            let focus = sheet.filename_input.read(cx).focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                    }
                    cx.notify();
                });
            })
            .child(
                Icon::new(if sheet.name_editing {
                    IconName::Check
                } else {
                    IconName::Pencil
                })
                .with_size(px(18.))
                .text_color(t.dialog_accent),
            );
        h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .pl(px(19.))
            .pr(px(19.))
            .child(img(icon).w(px(34.)).h(px(34.)).flex_shrink_0())
            .child(name_area)
            .child(pencil)
            .into_any_element()
    }

    /// The 480-wide file table header shared by the BT, video and image pickers.
    fn picker_table_header(&self, t: &Tokens) -> AnyElement {
        let t = *t;
        h_flex()
            .w_full()
            .h(px(28.))
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(t.dialog_border)
            .text_size(rems(0.875))
            .text_color(t.text_primary)
            .child(
                div()
                    .w(px(327.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(12.))
                    .child(tr("File name")),
            )
            .child(
                div()
                    .w(px(62.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .border_l_1()
                    .border_color(t.dialog_border)
                    .child(tr("Type")),
            )
            .child(
                div()
                    .w(px(89.))
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .border_l_1()
                    .border_color(t.dialog_border)
                    .child(tr("Size")),
            )
            .child(div().flex_1())
            .into_any_element()
    }

    /// Install and remedy buttons for the video look-up (yt-dlp, Node.js, an
    /// outdated system copy): shown on the first step when a look-up failed
    /// before a file list could open.
    fn video_helper_actions(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *t;
        let mut any = false;
        let mut col = v_flex().w_full().gap(px(8.)).items_start();
        if self.video_install {
            any = true;
            col = col.child(
                Button::new("install-ytdlp")
                    .label(tr("Install yt-dlp"))
                    .primary()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        if let Some(hub) = &this.video {
                            hub.install(&this.settings.proxy);
                            this.video_state = tr("Installing the video tool…").into();
                            this.video_install = false;
                        }
                        cx.notify();
                    })),
            );
        }
        if self.video_runtime_missing {
            any = true;
            col = col.child(
                div()
                    .whitespace_normal()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("YouTube needs a JavaScript runtime to list its video qualities: install Node.js or Deno, then look it up again")),
            );
            col = col.child(
                Button::new("install-runtime")
                    .label(tr("Install Node.js"))
                    .primary()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        if let Some(hub) = &this.video {
                            hub.install_helper(
                                mdm_core::helpers::HelperKind::JsRuntime,
                                &this.settings.proxy,
                            );
                            this.video_state = tr("Installing Node.js…").into();
                        }
                        cx.notify();
                    })),
            );
        }
        if self.video_outdated {
            any = true;
            let help = mdm_core::browser_reply::helper_updates_help(i18n::code());
            col = col.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .whitespace_normal()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Your system's yt-dlp may be out of date; MDM updates its own copy.")),
                    )
                    .child(
                        Button::new("video-outdated-help")
                            .label(tr("How to fix it"))
                            .ghost()
                            .small()
                            .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                                super::open_url(&help);
                                cx.notify();
                            })),
                    ),
            );
            if mdm_core::video::can_install_own_ytdlp() {
                col = col.child(
                    Button::new("use-mdm-ytdlp")
                        .label(tr("Use MDM's own copy"))
                        .primary()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            if let Some(hub) = &this.video {
                                hub.install(&this.settings.proxy);
                                this.video_state = tr("Installing the video tool…").into();
                                this.video_outdated = false;
                            }
                            cx.notify();
                        })),
                );
            }
        }
        any.then(|| col.into_any_element())
    }

    /// The second dialog for a video page: the BT file-picker shell (520 wide,
    /// file icon and matched file name on top, Store to: below) holding the
    /// video's qualities, container and subtitle choices.
    fn video_task_picker(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let fallback = if let Some(lookup) = &self.video_lookup {
            let ext = lookup
                .qualities
                .first()
                .map(|q| q.ext.as_str())
                .unwrap_or("mp4");
            suggested_filename(&lookup.title, ext)
        } else if let Some(list) = &self.video_list {
            list.title.clone()
        } else {
            String::new()
        };
        let display_name = if sheet.filename.trim().is_empty() {
            fallback
        } else {
            sheet.filename.trim().to_owned()
        };
        let folder = self.video_list.is_some()
            || self.video_lookup.as_ref().is_some_and(|lookup| {
                selected_video_indices(lookup, sheet).len() > 1
            });
        let icon = if folder {
            crate::assets::icon::FIC_FOLDER
        } else {
            crate::assets::icon::FIC_VIDEO
        };
        let mut body = v_flex().w_full();
        body = body.child(self.picker_name_row(&t, sheet, icon, &display_name, cx));
        if self.video_list.is_some() {
            body = body.child(
                div()
                    .w_full()
                    .px(px(20.))
                    .pt(px(16.))
                    .child(self.playlist_picker(&t, cx)),
            );
        } else {
            body = body.child(
                div()
                    .w_full()
                    .px(px(20.))
                    .pt(px(16.))
                    .child(self.video_picker(&t, sheet, cx)),
            );
        }
        body.into_any_element()
    }

    /// The second dialog for an image gallery: the BT file-picker shell with
    /// the pictures gallery-dl listed, tickable one by one or by type.
    fn gallery_picker(
        &self,
        t: &Tokens,
        sheet: &AddSheet,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let Some(preview) = sheet.gallery_preview.as_ref() else {
            return v_flex().into_any_element();
        };
        let paths: Vec<(usize, String)> = preview
            .files
            .iter()
            .enumerate()
            .map(|(index, path)| {
                (
                    index,
                    path.strip_prefix(&preview.folder)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                )
            })
            .collect();
        let total = paths.len();
        let picked = paths
            .iter()
            .filter(|(index, _)| sheet.gallery_checked.get(*index).copied().unwrap_or(false))
            .count();
        let fallback = format!("{} gallery", super::files::host_of(&sheet.url));
        let display_name = if sheet.filename.trim().is_empty() {
            fallback
        } else {
            sheet.filename.trim().to_owned()
        };
        let icon = if total == 1 {
            crate::assets::icon::FIC_IMAGE
        } else {
            crate::assets::icon::FIC_FOLDER
        };
        let mut body = v_flex().w_full();
        body = body.child(self.picker_name_row(&t, sheet, icon, &display_name, cx));
        let mut rows = v_flex().w_full();
        for (index, name) in &paths {
            let index = *index;
            let checked = sheet.gallery_checked.get(index).copied().unwrap_or(false);
            let type_label = preview_type(name);
            let file_icon = torrent_file_icon(name);
            let row = h_flex()
                .id(gpui_kit::SharedString::from(format!("gallery-row-{index}")))
                .role(Role::Button)
                .aria_label(name.clone())
                .w_full()
                .h(px(26.))
                .items_center()
                .hover(move |s| s.bg(t.neutral_soft))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    if let Some(sheet) = &mut this.surfaces.add {
                        if let Some(on) = sheet.gallery_checked.get_mut(index) {
                            *on = !*on;
                        }
                        sheet.gallery_status.clear();
                    }
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .w(px(327.))
                        .h_full()
                        .items_center()
                        .pl(px(8.))
                        .gap(px(6.))
                        .child(
                            div()
                                .w(px(18.))
                                .flex()
                                .justify_center()
                                .child(thunder_check_square(checked, true, &t)),
                        )
                        .child(img(file_icon).w(px(18.)).h(px(18.)).flex_shrink_0())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(rems(0.875))
                                .text_color(t.text_primary)
                                .child(name.clone()),
                        ),
                )
                .child(
                    div()
                        .w(px(62.))
                        .pl(px(6.))
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child(type_label),
                )
                .child(
                    div()
                        .w(px(89.))
                        .pl(px(6.))
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .child("-"),
                )
                .child(div().flex_1());
            rows = rows.child(row);
        }
        let table = div()
            .w(px(480.))
            .h(px(260.))
            .mx(px(20.))
            .mt(px(16.))
            .flex()
            .flex_col()
            .rounded(px(4.))
            .border_1()
            .border_color(t.dialog_border)
            .bg(t.surface)
            .overflow_hidden()
            .child(self.picker_table_header(&t))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .when(total == 0, |this| {
                        this.child(
                            div()
                                .w_full()
                                .pt(px(24.))
                                .flex()
                                .justify_center()
                                .text_size(rems(0.8125))
                                .text_color(t.text_tertiary)
                                .child(tr("No files")),
                        )
                    })
                    .child(rows),
            );
        body = body.child(table);

        let mut cats = h_flex().items_center().gap(px(10.));
        for (kind, key, label) in [
            (TorrentKind::All, "all", tr("Select all")),
            (TorrentKind::Video, "video", tr("Video")),
            (TorrentKind::Music, "music", tr("Music")),
            (TorrentKind::Image, "image", tr("Image")),
            (TorrentKind::Other, "other", tr("Other")),
        ] {
            let members: Vec<usize> = if kind == TorrentKind::All {
                paths.iter().map(|(index, _)| *index).collect()
            } else {
                paths
                    .iter()
                    .filter(|(_, name)| TorrentKind::of(name) == kind)
                    .map(|(index, _)| *index)
                    .collect()
            };
            let enabled = !members.is_empty();
            let checked = enabled
                && members
                    .iter()
                    .all(|index| sheet.gallery_checked.get(*index).copied().unwrap_or(false));
            let shell = cx.entity();
            let click_members = members.clone();
            let mut item = h_flex()
                .id(gpui_kit::SharedString::from(format!("gallery-kind-{key}")))
                .h(px(18.))
                .flex_shrink_0()
                .items_center()
                .gap(px(3.))
                .when(enabled, |this| this.cursor_pointer())
                .child(thunder_check_square(checked, enabled, &t))
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_size(rems(0.8125))
                        .text_color(if enabled {
                            t.text_primary
                        } else {
                            t.text_tertiary
                        })
                        .child(label),
                );
            if enabled {
                item = item.on_click(move |_, _, cx| {
                    shell.update(cx, |shell, cx| {
                        if let Some(sheet) = &mut shell.surfaces.add {
                            let turn_on = !click_members.iter().all(|index| {
                                sheet.gallery_checked.get(*index).copied().unwrap_or(false)
                            });
                            if sheet.gallery_checked.len() < total {
                                sheet.gallery_checked.resize(total, false);
                            }
                            for index in &click_members {
                                if let Some(on) = sheet.gallery_checked.get_mut(*index) {
                                    *on = turn_on;
                                }
                            }
                            sheet.gallery_status.clear();
                        }
                        cx.notify();
                    });
                });
            }
            cats = cats.child(item);
        }
        let summary = fmt(
            &tn(picked as u64, "Selected {n} file", "Selected {n} files"),
            &[("n", &data(picked as u64))],
        );
        body = body.child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap_y(px(6.))
                .items_center()
                .justify_between()
                .px(px(19.))
                .mt(px(36.))
                .child(cats)
                .child(
                    div()
                        .min_w_0()
                        .text_size(rems(0.8125))
                        .text_color(t.text_secondary)
                        .child(summary),
                ),
        );
        if let Some(free) = mdm_core::startcheck::free_space(&sheet.dir) {
            let text = fmt(
                tr("Disk free: {size}"),
                &[("size", &data(thunder_size(free)))],
            );
            body = body.child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .px(px(20.))
                    .pt(px(4.))
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(t.text_secondary)
                            .child(text),
                    ),
            );
        }
        if !sheet.gallery_status.is_empty() {
            body = body.child(
                div()
                    .px(px(24.))
                    .pt(px(8.))
                    .text_size(rems(0.75))
                    .text_color(t.danger)
                    .child(sheet.gallery_status.clone()),
            );
        }
        body.into_any_element()
    }

    /// Whether the New Task window still has something to show: the Add
    /// sheet itself or one of the follow-up dialogs it owns.
    pub(crate) fn add_window_alive(&self) -> bool {
        self.surfaces.add.is_some()
            || self.surfaces.duplicate.is_some()
            || self.surfaces.video_or_playlist.is_some()
    }

    /// The New Task window's size for its current state, matching the old
    /// in-window dialog: 596 wide (520 once a torrent/video/gallery list is
    /// ready), 392 tall for an empty link and 632 with the link table.
    pub(crate) fn add_window_size(&self) -> (f32, f32) {
        if let Some(sheet) = &self.surfaces.add {
            let links = add_link_list(&sheet.url);
            let next_ready = sheet.torrent_meta.is_some()
                || self.video_lookup.is_some()
                || self.video_list.is_some()
                || sheet.gallery_preview.is_some();
            // A video takes the tall card from its link on, so looking the page
            // up, saying why that failed and listing its files never resize the
            // window: the look-up's own line and the error's sit in fixed slots.
            if next_ready || links.iter().any(|link| looks_like_video(link)) {
                return (520., 640.);
            }
            let has_table = links.iter().any(|link| {
                !is_torrent_link(link) && !looks_like_video(link) && !is_gallery_link(link)
            });
            // The look-up's line and the error's box keep their heights whether
            // they hold words or not, so a message never resizes the card.
            let height = if has_table { 714. } else { 474. };
            return (596., height);
        }
        (596., 474.)
    }

    /// Root of the standalone New Task window: the same dialog card the main
    /// window used to paint as an overlay, plus its follow-up questions.
    pub(crate) fn add_window_content(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens();
        let window_size = window.bounds().size;
        // The error's read-only box says what the sheet says, so the words it
        // shows are the ones that can be selected and copied.
        if let Some(sheet) = self.surfaces.add.as_ref() {
            let error = sheet.error.clone().unwrap_or_default();
            let input = sheet.error_text.clone();
            if input.read(cx).value().as_ref() != error {
                input.update(cx, |state, cx| {
                    state.set_value(error.clone(), window, cx)
                });
            }
        }
        let sheet = self.surfaces.add.as_ref().map(|sheet| {
            self.add_sheet(&t, window, sheet, window_size.width, window_size.height, cx)
        });
        let video_or_playlist = self
            .surfaces
            .video_or_playlist
            .as_ref()
            .map(|dialog| self.video_or_playlist_view(&t, dialog, cx));
        let duplicate = self
            .surfaces
            .duplicate
            .as_ref()
            .map(|dialog| self.duplicate_dialog_view(&t, dialog, cx));
        v_flex()
            .relative()
            .size_full()
            .bg(t.dialog_card)
            .text_color(t.text_primary)
            .text_size(rems(0.8125))
            .when_some(sheet, |this, sheet| this.child(sheet))
            .when_some(video_or_playlist, |this, dialog| this.child(dialog))
            .when_some(duplicate, |this, dialog| this.child(dialog))
            .into_any_element()
    }

    /// Thunder's 新建任务 dialog (596 wide) and, once a torrent is parsed,
    /// its 新建BT任务 file-selection dialog (520 wide): #FAFAFA rounded card
    /// over the dimmed window, centered 20px title, close X, Thunder's
    /// controls and 立即下载 at the bottom right.
    pub(crate) fn add_sheet(
        &self,
        t: &Tokens,
        window: &Window,
        sheet: &AddSheet,
        window_w: Pixels,
        window_h: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let links = add_link_list(&sheet.url);
        let has_link = !links.is_empty();
        let has_table = links.iter().any(|link| {
            !is_torrent_link(link) && !looks_like_video(link) && !is_gallery_link(link)
        });
        let torrent_ready = sheet.torrent_meta.is_some();
        let video_ready = self.video_lookup.is_some() || self.video_list.is_some();
        let gallery_ready = sheet.gallery_preview.is_some();
        let next_ready = torrent_ready || video_ready || gallery_ready;
        let can_start = has_link
            && !sheet.parsing
            && (!sheet.torrent || !sheet.parse_started || torrent_ready);
        let title = if torrent_ready {
            tr("New BT task")
        } else if video_ready {
            tr("New video download task")
        } else if gallery_ready {
            tr("New image download task")
        } else {
            tr("New task")
        };
        let mut body = v_flex()
            .w_full()
            .min_h_0()
            .flex_1()
            .overflow_y_scrollbar()
            .flex()
            .flex_col();
        if torrent_ready {
            body = body.child(self.torrent_picker(&t, sheet, cx)).child(
                div()
                    .w_full()
                    .mt(px(32.))
                    .child(self.add_save_row(&t, sheet, tr("Store to:"), cx)),
            );
        } else if video_ready {
            body = body.child(self.video_task_picker(&t, sheet, cx)).child(
                div()
                    .w_full()
                    .mt(px(28.))
                    .child(self.add_save_row(&t, sheet, tr("Store to:"), cx)),
            );
        } else if gallery_ready {
            body = body.child(self.gallery_picker(&t, sheet, cx)).child(
                div()
                    .w_full()
                    .mt(px(32.))
                    .child(self.add_save_row(&t, sheet, tr("Store to:"), cx)),
            );
        } else {
            let mut content = v_flex()
                .w_full()
                .px(px(24.))
                .gap(px(0.))
                .child(self.thunder_link_step(&t, sheet, &links, cx).into_any_element());
            if let Some(primary) = links.first()
                && looks_like_video(primary)
                && let Some(actions) = self.video_helper_actions(&t, cx)
            {
                content = content.child(
                    div()
                        .w_full()
                        .pt(px(8.))
                        .child(actions),
                );
            }
            if sheet.gallery && links.len() == 1 && !sheet.parse_started {
                content = content.child(
                    div()
                        .pt(px(6.))
                        .text_size(rems(0.75))
                        .text_color(t.text_secondary)
                        .child(tr("gallery-dl can download this gallery's files.")),
                );
            }
            body = body.child(content);
            let gap = if has_table { px(33.) } else { px(49.) };
            body = body.child(
                div()
                    .w_full()
                    .mt(gap)
                    .child(self.add_save_row(&t, sheet, tr("Download to:"), cx)),
            );
        }
        // Why the sheet cannot go on, in a slot of its own height: the words
        // sit in a read-only box, so they can be selected and copied, and the
        // card keeps its height whether there are any or not.
        // Why the sheet cannot go on, in a box of its own height: the words sit
        // in a read-only editor, so they can be selected and copied, and the
        // tall cards keep a slot for it so a message never moves them. The
        // short ones scroll theirs with the rest of the sheet.
        let error_box = || {
            div()
                .w_full()
                .h(px(56.))
                .flex_shrink_0()
                .px(px(24.))
                .when(sheet.error.is_some(), |this| {
                    this.child(
                        Textarea::new(&sheet.error_text)
                            .small()
                            .h(px(54.))
                            .w_full()
                            .rounded(px(4.))
                            .border_color(t.dialog_border)
                            .bg(t.dialog_card)
                            .text_size(rems(0.75))
                            .text_color(t.danger),
                    )
                })
                .into_any_element()
        };

        let primary = div()
            .id("add-start")
            .min_w(px(90.))
            .px(px(12.))
            .flex_shrink_0()
            .h(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(rems(0.875))
            .text_color(if can_start {
                t.accent_fg
            } else {
                t.text_tertiary
            })
            .bg(if can_start {
                t.dialog_accent
            } else {
                t.dialog_disabled_bg
            })
            .when(can_start, |this| {
                this.cursor_pointer()
                    .hover(move |s| s.bg(t.accent_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.confirm_add(window, cx);
                    }))
            })
            .child(div().whitespace_nowrap().child(tr("Download Now")));
        let footer = h_flex()
            .w_full()
            .flex_shrink_0()
            .px(px(22.))
            .pt(if next_ready { px(16.) } else { px(29.) })
            .pb(if next_ready { px(23.) } else { px(22.) })
            .items_center()
            .justify_end()
            .child(primary);
        let dir_menu = if sheet.dir_menu_open {
            Some(self.save_dir_menu(&t, window, sheet, window_w, window_h, cx))
        } else {
            None
        };
        let card = v_flex()
                    .size_full()
                    .occlude()
                    .rounded(px(12.))
                    .bg(t.dialog_card)
                    .when(self.dark, |this| {
                        this.border_1().border_color(t.dialog_border)
                    })
                    .shadow(vec![
                        gpui_kit::BoxShadow::new(
                            px(0.),
                            px(18.),
                            gpui_kit::hsla(0., 0., 0., if self.dark { 0.55 } else { 0.22 }),
                        )
                        .blur_radius(px(48.))
                        .spread_radius(px(0.)),
                    ])
                    .track_focus(&sheet.focus)
                    .focus_trap("add-sheet", &sheet.focus)
                    .capture_key_down(cx.listener(
                        |this, event: &KeyDownEvent, window, cx| {
                            let command = event.keystroke.modifiers.platform
                                || event.keystroke.modifiers.control;
                            if event.keystroke.key.as_str() == "enter" && command {
                                cx.stop_propagation();
                                this.confirm_add(window, cx);
                            }
                        },
                    ))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key.as_str() == "escape" {
                            cx.stop_propagation();
                            if let Some(sheet) = &mut this.surfaces.add
                                && sheet.dir_menu_open
                            {
                                sheet.dir_menu_open = false;
                                sheet.dir_menu_opened_at = None;
                                cx.notify();
                                return;
                            }
                            this.close_add(window, cx);
                        }
                    }))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(47.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            // Windows has no system caption for this fixed card:
                            // its head moves the window, except where the close
                            // button sits (44px on the right).
                            .when(cfg!(windows), |this| {
                                #[cfg(windows)]
                                {
                                    this.child(crate::windows_titlebar::drag_strip(
                                        "add-drag",
                                        47.0,
                                        44.0,
                                    ))
                                }
                                #[cfg(not(windows))]
                                {
                                    this
                                }
                            })
                            .child(
                                div()
                                    .text_size(rems(1.25))
                                    .font_semibold()
                                    .text_color(t.text_primary)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right(px(14.))
                                    .top(px(14.))
                                    .child(
                                        div()
                                            .id("add-close")
                                            .w(px(28.))
                                            .h(px(28.))
                                            .rounded(px(6.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(t.neutral_soft))
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.close_add(window, cx);
                                                },
                                            ))
                                            .child(
                                                Icon::new(IconName::X)
                                                    .with_size(
                                                        px(18.),
                                                    )
                                                    .text_color(t.text_primary),
                                            ),
                                    ),
                            ),
                    )
                    .child(body)
                    .child(error_box())
                    .child(footer);
        div()
            .relative()
            .size_full()
            .child(card)
            .when_some(dir_menu, |this, menu| this.child(menu))
            .into_any_element()
    }

    /// The number of connections typed in the dialog (#2687), if it is one
    /// from 1 to `limit`.
    pub(crate) fn wanted_connections(typed: &str, limit: u32) -> Option<u32> {
        typed
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=limit).contains(n))
    }

    /// Opens the "Number of connections" dialog for a file download (#2687).
    pub(crate) fn open_connections(
        &mut self,
        task: &Task,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((now, max)) = task.connections_now(self.settings.connections()) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |state, cx| state.set_value(now.to_string(), window, cx));
        let focus = input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.surfaces.connections_dialog = Some(ConnectionsDialog {
            id: task.id,
            input,
            focus,
            max,
        });
        cx.notify();
    }

    /// Saves the typed number of connections: applied at once while the
    /// download runs, and kept as its own number for its next start (#2687).
    fn accept_connections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, typed, max)) = self.surfaces.connections_dialog.as_ref().map(|dialog| {
            (
                dialog.id,
                dialog.input.read(cx).value().trim().to_owned(),
                dialog.max,
            )
        }) else {
            return;
        };
        let Some(n) = Self::wanted_connections(&typed, max) else {
            return;
        };
        if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
            task.own.connections = Some(n);
            task.own_connections = Some(n);
            task.connections_max = n.min(u32::from(u16::MAX)) as u16;
        }
        if let Some(job) = self.jobs().iter_mut().find(|job| job.id() == id) {
            job.set_connections(n);
        }
        self.persist();
        self.surfaces.connections_dialog = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The "Number of connections" dialog: the row's number and Options'
    /// limit, with OK taking a number from 1 to the limit (#2687).
    pub(crate) fn connections_dialog_view(
        &self,
        t: &Tokens,
        dialog: &ConnectionsDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = dialog.input.read(cx).value().to_string();
        let valid = Self::wanted_connections(&text, dialog.max).is_some();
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
                    .id("connections-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.surfaces.connections_dialog = None;
                        window.focus(&this.focus.clone(), cx);
                        cx.notify();
                    })),
            )
            .child(
                v_flex()
                    .w(rems(24.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("connections-dialog", &dialog.focus)
                    .child(
                        div()
                            .text_size(rems(1.0))
                            .font_semibold()
                            .child(tr("Number of connections:")),
                    )
                    .child(Input::new(&dialog.input).w_full())
                    .child(
                        div()
                            .text_xs()
                            .text_color(if valid { t.text_tertiary } else { t.danger })
                            .child(format!("1–{}", dialog.max)),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("connections-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.surfaces.connections_dialog = None;
                                            window.focus(&this.focus.clone(), cx);
                                            cx.notify();
                                        },
                                    )),
                            )
                            .child(
                                Button::new("connections-ok")
                                    .label(tr("OK"))
                                    .primary()
                                    .disabled(!valid)
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.accept_connections(window, cx);
                                        },
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Opens a download's Connection settings window (#1778, #2429), its
    /// fields from the download's own settings; its connections box starts at
    /// what it gets now.
    pub(crate) fn open_request_settings(
        &mut self,
        task: &Task,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !task.request_editable() {
            return;
        }
        let max = self.settings.connections();
        let current = task
            .own
            .connections
            .or(task.own_connections)
            .or_else(|| {
                mdm_core::address::parse_address(&task.source)
                    .ok()
                    .and_then(|url| self.settings.site_settings(&url).connections)
            })
            .unwrap_or(max)
            .clamp(1, max);
        let edit = mdm_core::ownrequest::RequestEdit::download(&task.own, current);
        let user_agent = cx.new(|cx| {
            InputState::new(window, cx).default_value(edit.user_agent.clone())
        });
        let conns = cx.new(|cx| {
            InputState::new(window, cx).default_value(edit.conns.clone())
        });
        let proxy_addr = cx.new(|cx| {
            InputState::new(window, cx).default_value(edit.proxy_addr.clone())
        });
        let headers = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&edit.headers, window, cx);
            state
        });
        let mirrors = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(&edit.mirrors, window, cx);
            state
        });
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &user_agent,
            window,
            |_: &mut Self, _: &Entity<InputState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        ));
        subs.push(cx.subscribe_in(
            &conns,
            window,
            |_: &mut Self, _: &Entity<InputState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        ));
        subs.push(cx.subscribe_in(
            &proxy_addr,
            window,
            |_: &mut Self, _: &Entity<InputState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        ));
        subs.push(cx.subscribe_in(
            &headers,
            window,
            |_: &mut Self, _: &Entity<TextareaState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        ));
        subs.push(cx.subscribe_in(
            &mirrors,
            window,
            |_: &mut Self, _: &Entity<TextareaState>, _: &InputEvent, _: &mut Window, cx| {
                cx.notify()
            },
        ));
        let focus = user_agent.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.surfaces.request_dialog = Some(RequestDialog {
            id: task.id,
            user_agent,
            headers,
            own_conns: edit.own_conns,
            conns,
            proxy: edit.proxy,
            proxy_addr,
            mirrors,
            focus,
            _subs: subs,
        });
        cx.notify();
    }

    fn close_request_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.surfaces.request_dialog = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// OK in the Connection settings window: reads the fields and keeps them
    /// on the download, for its next start or resume.
    fn accept_request_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.surfaces.request_dialog.as_ref() else {
            return;
        };
        let Some(task) = self.tasks.iter().find(|task| task.id == dialog.id) else {
            self.close_request_settings(window, cx);
            return;
        };
        if !task.request_editable() || task.status.is_active() {
            return;
        }
        let edit = mdm_core::ownrequest::RequestEdit {
            user_agent: dialog.user_agent.read(cx).value().to_string(),
            headers: dialog.headers.read(cx).value().to_string(),
            own_conns: dialog.own_conns,
            conns: dialog.conns.read(cx).value().to_string(),
            proxy: dialog.proxy,
            proxy_addr: dialog.proxy_addr.read(cx).value().to_string(),
            mirrors: dialog.mirrors.read(cx).value().to_string(),
        };
        let Ok(own) = edit.read(self.settings.connections()) else {
            return;
        };
        let Some(task) = self.tasks.iter_mut().find(|task| task.id == dialog.id) else {
            return;
        };
        task.own_connections = own.connections;
        task.own = own;
        self.persist();
        self.close_request_settings(window, cx);
    }

    /// The Connection settings window (#1778, #2429): User-Agent, headers,
    /// connections, proxy and mirrors; a running download shows them read-only,
    /// as upstream does.
    pub(crate) fn request_dialog_view(
        &self,
        t: &Tokens,
        dialog: &RequestDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(task) = self.tasks.iter().find(|task| task.id == dialog.id) else {
            return div().into_any_element();
        };
        let running = task.status.is_active();
        let limit = self.settings.connections();
        let edit = mdm_core::ownrequest::RequestEdit {
            user_agent: dialog.user_agent.read(cx).value().to_string(),
            headers: dialog.headers.read(cx).value().to_string(),
            own_conns: dialog.own_conns,
            conns: dialog.conns.read(cx).value().to_string(),
            proxy: dialog.proxy,
            proxy_addr: dialog.proxy_addr.read(cx).value().to_string(),
            mirrors: dialog.mirrors.read(cx).value().to_string(),
        };
        let parsed = edit.read(limit);
        let error = parsed.as_ref().err().cloned().unwrap_or_default();
        let valid = parsed.is_ok() && !running;
        let proxy_input = dialog.proxy == 2 && !running;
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
                    .id("request-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_request_settings(window, cx);
                    })),
            )
            .child(
                        v_flex()
                            .w(rems(31.0))
                            .p_5()
                            .gap_2()
                            .rounded(layout::RADIUS_XL)
                            .bg(t.surface)
                            .border_1()
                            .border_color(t.border_strong)
                            .occlude()
                            .track_focus(&dialog.focus)
                            .focus_trap("request-dialog", &dialog.focus)
                            .child(
                                div()
                                    .text_size(rems(1.0))
                                    .font_semibold()
                                    .child(tr("Connection settings")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .child(tr("User-Agent:")),
                            )
                            .child(Input::new(&dialog.user_agent).w_full().disabled(running))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_tertiary)
                                    .child(tr(
                                        "Empty: the browser's, or the one set in Options",
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .child(tr(
                                        "Request headers, one a line (Name: value):",
                                    )),
                            )
                            .child(
                                Textarea::new(&dialog.headers)
                                    .h(rems(4.5))
                                    .w_full()
                                    .disabled(running),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Checkbox::new("request-own-conns")
                                            .label(tr("Number of connections:"))
                                            .checked(dialog.own_conns)
                                            .disabled(running)
                                            .on_click(cx.listener(
                                                |this, checked: &bool, _window, cx| {
                                                    if let Some(dialog) =
                                                        this.surfaces.request_dialog.as_mut()
                                                    {
                                                        dialog.own_conns = *checked;
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                    .child(
                                        Input::new(&dialog.conns)
                                            .w(rems(4.5))
                                            .disabled(!dialog.own_conns || running),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_tertiary)
                                            .child(format!("1–{}", limit)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .child(tr("Proxy:")),
                            )
                            .child(
                                RadioGroup::horizontal("request-proxy")
                                    .selected_index(Some(dialog.proxy))
                                    .disabled(running)
                                    .children(
                                        mdm_core::ownrequest::PROXY_CHOICES
                                            .iter()
                                            .enumerate()
                                            .map(|(ix, label)| {
                                                Radio::new(format!("request-proxy-{ix}"))
                                                    .label(tr(*label))
                                            }),
                                    )
                                    .on_click(cx.listener(
                                        |this, ix: &usize, _window, cx| {
                                            if let Some(dialog) =
                                                this.surfaces.request_dialog.as_mut()
                                            {
                                                dialog.proxy = *ix;
                                            }
                                            cx.notify();
                                        },
                                    )),
                            )
                            .child(Input::new(&dialog.proxy_addr).w_full().disabled(!proxy_input))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .child(tr(
                                        "Mirrors, other addresses of the same file, one a line:",
                                    )),
                            )
                            .child(
                                Textarea::new(&dialog.mirrors)
                                    .h(rems(4.0))
                                    .w_full()
                                    .disabled(running),
                            )
                            .when(!error.is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(t.danger)
                                        .child(error.clone()),
                                )
                            })
                            .child(
                                h_flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("request-cancel")
                                            .label(tr("Cancel"))
                                            .ghost()
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.close_request_settings(window, cx);
                                                },
                                            )),
                                    )
                                    .child(
                                        Button::new("request-ok")
                                            .label(tr("OK"))
                                            .primary()
                                            .disabled(!valid)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.accept_request_settings(window, cx);
                                                },
                                            )),
                                    ),
                            ),
            )
            .into_any_element()
    }

    /// Right-click → Refresh download address (#1744): the download waits for
    /// a new address, and its source page opens in the browser when known.
    pub(crate) fn open_refresh_address(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.tasks.iter().find(|task| task.id == id).cloned() else {
            return;
        };
        if !task.refreshable() {
            return;
        }
        let page = task
            .referer
            .clone()
            .filter(|page| !page.trim().is_empty());
        if let Some(slot) = self.tasks.iter_mut().find(|task| task.id == id)
            && !slot.waits_for_address
        {
            slot.waits_for_address = true;
        }
        self.persist();
        if let Some(dialog) = &self.surfaces.refresh_dialog {
            if dialog.id == id {
                let focus = dialog.focus.clone();
                window.focus(&focus, cx);
                cx.notify();
                return;
            }
        }
        if let Some(page) = &page {
            super::open_url(page);
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.refresh_dialog = Some(RefreshDialog {
            id,
            file_name: task.name.clone(),
            size: task.size,
            old_url: task.source.clone(),
            page,
            checking: None,
            slot: None,
            source: None,
            abort: None,
            error: None,
            last_clip: read_clipboard(),
            focus,
        });
        cx.notify();
    }

    /// Closes the Refresh download address window; the download stays
    /// waiting for a new address from the browser.
    pub(crate) fn close_refresh_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.surfaces.refresh_dialog = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    fn note_refresh_error(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(dialog) = self.surfaces.refresh_dialog.as_mut() {
            if let Some(abort) = dialog.abort.take() {
                abort.abort();
            }
            dialog.slot = None;
            dialog.checking = None;
            dialog.source = None;
            dialog.error = Some(message);
        }
        cx.notify();
    }

    /// Pasted or copied text in the Refresh download address window: checks
    /// it as a candidate address, or says why it isn't one.
    pub(crate) fn take_refresh_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some((id, old)) = self
            .surfaces
            .refresh_dialog
            .as_ref()
            .map(|dialog| (dialog.id, dialog.old_url.clone()))
        else {
            return;
        };
        match mdm_core::refresh::check_pasted(text, &old) {
            Ok(url) => self.start_refresh_check(id, url, RefreshSource::Clipboard, cx),
            Err(why) => self.note_refresh_error(why, cx),
        }
    }

    /// Starts checking `url` against the waiting download before replacing
    /// its old address (#1744). The request is the candidate's own: the
    /// browser's cookies and page for its hand-off, the download's request
    /// otherwise, without the old site's cookies when the site differs.
    pub(crate) fn start_refresh_check(
        &mut self,
        id: u64,
        url: url::Url,
        source: RefreshSource,
        cx: &mut Context<Self>,
    ) {
        if self
            .surfaces
            .refresh_dialog
            .as_ref()
            .is_none_or(|dialog| dialog.id != id)
        {
            return;
        }
        let Some(task) = self.tasks.iter().find(|task| task.id == id).cloned() else {
            return;
        };
        let old_url = url::Url::parse(&task.source).ok();
        let ours = old_url
            .as_ref()
            .is_some_and(|old| mdm_core::refresh::same_site(&url, old));
        let mut request_task = task.clone();
        let url_text = url.to_string();
        match &source {
            RefreshSource::Browser(cmd) => {
                request_task.source = url_text.clone();
                request_task.final_url =
                    cmd.final_url.clone().filter(|u| !u.trim().is_empty());
                request_task.cookies = cmd.cookies.clone();
                request_task.referer = cmd
                    .referer
                    .clone()
                    .or_else(|| cmd.page_url.clone())
                    .filter(|r| !r.trim().is_empty());
                request_task.post = cmd.post.clone();
                if cmd.user_agent.is_some() {
                    request_task.user_agent = cmd.user_agent.clone();
                }
                request_task.proxy = cmd.proxy.clone();
                request_task.proxy_pac = cmd.proxy_pac.clone();
                request_task.private = cmd.private;
            }
            RefreshSource::Clipboard => {
                request_task.source = url_text.clone();
                request_task.final_url = None;
                request_task.post = None;
                if !ours {
                    request_task.cookies = None;
                }
            }
        }
        if !ours {
            request_task.own.headers.clear();
        }
        let applied = Self::request_applied_for(&self.settings, &request_task, &url_text);
        let proxy = Self::request_proxy(&self.settings, &request_task);
        let auth = self.download_auth(&url_text);
        let unlocker = self.download_unlocker(&url_text);
        let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
        let state_file = Some(mdm_engine::state::state_path(&task.path()));
        let started = self.runner.spawn_fresh_check(
            slot.clone(),
            &url_text,
            request_task.dir.clone(),
            self.settings.connections(),
            &proxy,
            &request_task.checksum,
            &applied,
            &request_task.own,
            request_task.cookies.as_deref(),
            request_task.referer.as_deref(),
            request_task.post.as_deref(),
            auth,
            unlocker,
            self.settings.ignore_mtime,
            state_file,
            task.size,
            task.name.clone(),
            None,
        );
        if let Some(dialog) = self.surfaces.refresh_dialog.as_mut() {
            if let Some(abort) = dialog.abort.take() {
                abort.abort();
            }
            dialog.error = None;
            dialog.slot = None;
            dialog.source = None;
            dialog.checking = None;
            match started {
                Ok(abort) => {
                    dialog.abort = Some(abort);
                    dialog.slot = Some(slot);
                    dialog.source = Some(source);
                    dialog.checking = Some(url.host_str().unwrap_or("?").to_owned());
                }
                Err(why) => {
                    dialog.error = Some(fmt(
                        tr("Could not check that address: {error}"),
                        &[("error", &data(&why))],
                    ));
                }
            }
        }
        cx.notify();
    }

    /// Pulls a finished fresh-address check into the window: a match closes
    /// it and puts the new address in place; a mismatch or failure says why.
    pub(crate) fn poll_refresh_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.surfaces.refresh_dialog.as_ref() else {
            return;
        };
        let id = dialog.id;
        let still = self.tasks.iter().find(|task| task.id == id).is_some_and(|task| {
            task.waits_for_address && !task.status.is_active() && task.status != Status::Done
        });
        if !still {
            self.surfaces.refresh_dialog = None;
            window.focus(&self.focus.clone(), cx);
            cx.notify();
            return;
        }
        let taken = dialog
            .slot
            .as_ref()
            .and_then(|slot| slot.lock().ok().and_then(|mut guard| guard.take()));
        let Some(outcome) = taken else {
            return;
        };
        let source = {
            let dialog = self.surfaces.refresh_dialog.as_mut().expect("checked");
            dialog.abort = None;
            dialog.slot = None;
            dialog.checking = None;
            dialog.source.take()
        };
        match outcome {
            mdm_jobs::FreshOutcome::Match { url, kept } => {
                self.surfaces.refresh_dialog = None;
                window.focus(&self.focus.clone(), cx);
                let source = source.unwrap_or(RefreshSource::Clipboard);
                self.apply_fresh_address(id, url, kept, source, cx);
            }
            mdm_jobs::FreshOutcome::Mismatch(m) => {
                if let Some(dialog) = self.surfaces.refresh_dialog.as_mut() {
                    dialog.error = Some(mdm_core::refresh::describe_mismatch(&m));
                }
                cx.notify();
            }
            mdm_jobs::FreshOutcome::Failed(text) => {
                if let Some(dialog) = self.surfaces.refresh_dialog.as_mut() {
                    dialog.error = Some(fmt(
                        tr("Could not check that address: {error}"),
                        &[("error", &data(&text))],
                    ));
                }
                cx.notify();
            }
            mdm_jobs::FreshOutcome::Cancelled => {}
        }
    }

    /// Puts a verified fresh address in place of the waiting download's old
    /// one, points its resume state there, and goes on from what it has
    /// (#1744). A browser hand-off brings its request along.
    pub(crate) fn apply_fresh_address(
        &mut self,
        id: u64,
        url: url::Url,
        _kept: Option<Box<mdm_engine::KeptAnswer>>,
        source: RefreshSource,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.tasks.iter().position(|task| task.id == id) else {
            return;
        };
        let old_url = url::Url::parse(&self.tasks[at].source).ok();
        let ours = old_url
            .as_ref()
            .is_some_and(|old| mdm_core::refresh::same_site(&url, old));
        let url_text = url.to_string();
        {
            let slot = &mut self.tasks[at];
            slot.source = url_text.clone();
            slot.host = host_of(&url_text);
            slot.error = None;
            slot.waits_for_address = false;
            slot.retry = None;
            match &source {
                RefreshSource::Browser(cmd) => {
                    slot.final_url = cmd.final_url.clone().filter(|u| !u.trim().is_empty());
                    slot.cookies = cmd.cookies.clone();
                    slot.referer = cmd
                        .referer
                        .clone()
                        .or_else(|| cmd.page_url.clone())
                        .filter(|r| !r.trim().is_empty());
                    slot.post = cmd.post.clone();
                    if cmd.user_agent.is_some() {
                        slot.user_agent = cmd.user_agent.clone();
                    }
                    slot.proxy = cmd.proxy.clone();
                    slot.proxy_pac = cmd.proxy_pac.clone();
                    if cmd.private {
                        slot.private = true;
                    }
                }
                RefreshSource::Clipboard => {
                    slot.final_url = None;
                    slot.post = None;
                    if !ours {
                        slot.cookies = None;
                        slot.own.headers.clear();
                    }
                }
            }
            if slot.status == Status::Failed {
                slot.status = Status::Paused;
            }
        }
        let path = self.tasks[at].path();
        mdm_core::refresh::rewrite_state(&path, &url);
        self.persist();
        self.start_at(at, cx);
    }

    /// The browser's own hand-off of `cmd`'s address may be a waiting
    /// download's fresh address (#1744): when its window is open it checks the
    /// address there, otherwise the download takes it and goes on at once.
    pub(crate) fn take_fresh_address(
        &mut self,
        cmd: &mdm_ipc::Command,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let from_browser =
            cmd.browser_handoff && !cmd.remote && !cmd.private && cmd.post.is_none();
        if !from_browser {
            return None;
        }
        let raw = cmd.url.as_deref()?;
        let url = mdm_core::address::parse_address(raw).ok()?;
        let guess = cmd
            .name
            .clone()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| file_hint(raw));
        let name = mdm_engine::naming::sanitize(&guess);
        let page = cmd.page_url.as_deref().filter(|page| !page.is_empty());
        let offer = mdm_core::freshlink::Offer {
            url: url.as_str(),
            name: &name,
            size: cmd.size,
            page,
            private: cmd.private,
        };
        let id = mdm_core::freshlink::waiting_for(&self.tasks, &offer)?;
        let source = RefreshSource::Browser(cmd.clone());
        if self
            .surfaces
            .refresh_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.id == id)
        {
            self.start_refresh_check(id, url, source, cx);
        } else {
            self.apply_fresh_address(id, url, None, source, cx);
        }
        Some(id)
    }

    /// A newly copied link while the Refresh download address window is open:
    /// one that may well be the same file starts checking by itself (#1744).
    pub(crate) fn refresh_clipboard(&mut self, text: Option<String>, cx: &mut Context<Self>) -> bool {
        let Some(text) = text else {
            return false;
        };
        let matches = {
            let Some(dialog) = self.surfaces.refresh_dialog.as_mut() else {
                return false;
            };
            if dialog.last_clip.as_deref() == Some(text.as_str()) {
                return false;
            }
            dialog.last_clip = Some(text.clone());
            let id = dialog.id;
            let Some(url) = mdm_core::refresh::parse_candidate_url(&text) else {
                return false;
            };
            self.tasks
                .iter()
                .find(|task| task.id == id)
                .is_some_and(|task| mdm_core::freshlink::maybe_same_file(task, &url))
        };
        if !matches {
            return false;
        }
        self.take_refresh_text(&text, cx);
        true
    }

    /// The Refresh download address waiting window (#1744): the file it
    /// waits for, the instruction, the check's status, and its buttons.
    pub(crate) fn refresh_dialog_view(
        &self,
        t: &Tokens,
        dialog: &RefreshDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title_line = match dialog.size {
            Some(size) => format!(
                "{} ({})",
                i18n::isolate(&dialog.file_name),
                mdm_core::bytes(size)
            ),
            None => i18n::isolate(&dialog.file_name),
        };
        let (status, color) = if let Some(host) = &dialog.checking {
            (
                fmt(
                    tr("Checking the new address ({host})..."),
                    &[("host", &i18n::ltr(host))],
                ),
                t.text_secondary,
            )
        } else if let Some(error) = &dialog.error {
            (error.clone(), t.danger)
        } else {
            (
                tr("Waiting for a new address from the browser or clipboard...").to_owned(),
                t.text_tertiary,
            )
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
                    .id("refresh-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_refresh_dialog(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(30.0))
                    .p_5()
                    .gap_2()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("refresh-dialog", &dialog.focus)
                    .on_key_down(cx.listener(
                        |this, event: &KeyDownEvent, window, cx| {
                            let key = event.keystroke.key.as_str();
                            let command = event.keystroke.modifiers.platform
                                || event.keystroke.modifiers.control;
                            if key == "escape" {
                                this.close_refresh_dialog(window, cx);
                            } else if key == "v" && command {
                                let text = read_clipboard().unwrap_or_default();
                                this.take_refresh_text(&text, cx);
                            }
                        },
                    ))
                    .child(
                        div()
                            .text_size(rems(1.0))
                            .font_semibold()
                            .child(title_line),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.text_secondary)
                            .child(tr(
                                "Open the page you downloaded it from and click the download again, or copy the new link.",
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color)
                            .child(status),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .pt_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .when_some(dialog.page.clone(), |this, page| {
                                        this.child(
                                            Button::new("refresh-open-page")
                                                .label(tr("Open page"))
                                                .ghost()
                                                .on_click(cx.listener(
                                                    move |_this, _: &ClickEvent, _window, cx| {
                                                        super::open_url(&page);
                                                        cx.notify();
                                                    },
                                                )),
                                        )
                                    })
                                    .child(
                                        Button::new("refresh-properties")
                                            .label(tr("Properties..."))
                                            .ghost()
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    let id = this
                                                        .surfaces
                                                        .refresh_dialog
                                                        .as_ref()
                                                        .map(|dialog| dialog.id);
                                                    let task = id.and_then(|id| {
                                                        this.tasks
                                                            .iter()
                                                            .find(|task| task.id == id)
                                                            .cloned()
                                                    });
                                                    this.surfaces.refresh_dialog = None;
                                                    if let Some(task) = task {
                                                        this.open_request_settings(
                                                            &task, window, cx,
                                                        );
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("refresh-paste")
                                            .label(tr("Paste link"))
                                            .ghost()
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _window, cx| {
                                                    let text = read_clipboard().unwrap_or_default();
                                                    this.take_refresh_text(&text, cx);
                                                },
                                            )),
                                    )
                                    .child(
                                        Button::new("refresh-cancel")
                                            .label(tr("Cancel"))
                                            .ghost()
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    this.close_refresh_dialog(window, cx);
                                                },
                                            )),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The checksum dialog: paste a published hash, check the saved file, or
    /// keep it on the task so the engine checks when the download ends.
    pub(crate) fn checksum_dialog_view(
        &self,
        t: &Tokens,
        dialog: &ChecksumDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = dialog.row;
        let file_exists = self
            .tasks
            .get(row)
            .is_some_and(|task| task.path().is_file());
        let text = dialog.input.read(cx).value().to_string();
        let parsed = mdm_engine::verify::Hash::parse(&text);
        // Upstream's line under the field: a result once checked, else what
        // the typed hash means (its algorithm, or that it can't be read).
        let fresh_result = !dialog.result.is_empty() && dialog.result_for == text;
        let status = if fresh_result {
            dialog.result.clone()
        } else if text.trim().is_empty() {
            String::new()
        } else {
            match &parsed {
                None => tr("Not a checksum this can read").to_owned(),
                Some(hash) if file_exists => fmt(
                    tr("{algorithm} checksum"),
                    &[("algorithm", &data(hash.algo.name()))],
                ),
                Some(hash) => fmt(
                    tr("{algorithm}: checked when the download finishes"),
                    &[("algorithm", &data(hash.algo.name()))],
                ),
            }
        };
        let result_color = if fresh_result {
            if dialog.result_ok == Some(true) {
                t.success
            } else {
                t.danger
            }
        } else if parsed.is_none() && !text.trim().is_empty() {
            t.danger
        } else {
            t.text_tertiary
        };
        // Upstream: a finished file is checked now (Verify, Close); one still
        // downloading just keeps the hash for the engine (OK, Cancel).
        let primary = if file_exists { tr("Verify") } else { tr("OK") };
        let secondary = if file_exists { tr("Close") } else { tr("Cancel") };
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
                    .id("checksum-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_checksum(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(25.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("checksum-dialog", &dialog.focus)
                    .child(
                        div()
                            .text_size(rems(1.0))
                            .font_semibold()
                            .child(tr("Verify checksum")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Expected checksum (MD5, SHA-1, SHA-256, SHA-512 or CRC32):")),
                    )
                    .child(Input::new(&dialog.input).w_full())
                    .when(!status.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(result_color)
                                .child(status.clone()),
                        )
                    })
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("checksum-close")
                                    .label(secondary)
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.surfaces.checksum_dialog = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("checksum-verify")
                                    .label(primary)
                                    .primary()
                                    .disabled(parsed.is_none())
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                        let Some(dlg) = &this.surfaces.checksum_dialog else { return };
                                        let text = dlg.input.read(cx).value().to_string();
                                        let Some(task) = this.tasks.get(row).cloned() else { return };
                                        let path = task.path();
                                        if !path.is_file() {
                                            // OK: keep the hash; the engine checks
                                            // the file before its final rename.
                                            if mdm_core::checksum::hash_valid(&text)
                                                && let Some(slot) = this
                                                    .tasks
                                                    .iter_mut()
                                                    .find(|t| t.id == task.id)
                                            {
                                                slot.checksum = text;
                                                this.persist();
                                            }
                                            this.surfaces.checksum_dialog = None;
                                            cx.notify();
                                            return;
                                        }
                                        let verdict = mdm_core::checksum::verify_file(&path, &text);
                                        let algorithm = mdm_engine::verify::Hash::parse(&text)
                                            .map(|h| h.algo.name().to_owned())
                                            .unwrap_or_default();
                                        let (message, ok) = match verdict {
                                            mdm_core::checksum::Verdict::Match => (
                                                fmt(
                                                    tr("The file matches ({algorithm})"),
                                                    &[("algorithm", &algorithm)],
                                                ),
                                                true,
                                            ),
                                            mdm_core::checksum::Verdict::Mismatch(_) => (
                                                fmt(
                                                    tr("The file does NOT match ({algorithm})"),
                                                    &[("algorithm", &algorithm)],
                                                ),
                                                false,
                                            ),
                                            mdm_core::checksum::Verdict::BadHash => (
                                                tr("Not a checksum this can read").to_string(),
                                                false,
                                            ),
                                            mdm_core::checksum::Verdict::Unreadable(why) => (
                                                fmt(
                                                    tr("Cannot read the file: {error}"),
                                                    &[("error", &why)],
                                                ),
                                                false,
                                            ),
                                        };
                                        // Keep a valid hash on the task too, so a
                                        // later re-check or the engine has it.
                                        if mdm_core::checksum::hash_valid(&text) {
                                            if let Some(slot) = this.tasks.iter_mut().find(|t| t.id == task.id) {
                                                slot.checksum = text.clone();
                                            }
                                            this.persist();
                                        }
                                        if let Some(dlg) = &mut this.surfaces.checksum_dialog {
                                            dlg.result = message;
                                            dlg.result_ok = Some(ok);
                                            dlg.result_for = text;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
    /// The exit countdown (#2487): "Mister Download Manager will exit in {n}
    /// seconds." with "Exit now" and "Cancel"; Escape cancels, keeping MDM
    /// open until another download finishes.
    pub(crate) fn exit_dialog_view(
        &self,
        t: &Tokens,
        left: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = fmt(
            tr("Mister Download Manager will exit in {n} seconds."),
            &[("n", &data(left))],
        );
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
                    .id("exit-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.cancel_exit(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(26.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&self.exit_focus)
                    .focus_trap("exit-dialog", &self.exit_focus)
                    .capture_key_down(cx.listener(
                        |this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key.as_str() == "escape" {
                                cx.stop_propagation();
                                this.cancel_exit(window, cx);
                            }
                        },
                    ))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr("Exit MDM when all downloads finish")),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_start()
                            .child(Icon::new(IconName::Info).text_color(t.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(rems(0.875))
                                    .child(text),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("exit-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.cancel_exit(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("exit-now")
                                    .label(tr("Exit now"))
                                    .primary()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.exit_now(cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Asks before a delete. The panel traps the keyboard while it is up and
    /// gives the list its focus back when it goes.
    pub(crate) fn confirm_delete(
        &mut self,
        text: String,
        ids: Vec<u64>,
        count: u64,
        files: bool,
        finished: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_delete_kind(
            text,
            ids,
            count,
            files,
            finished,
            ConfirmKind::Delete,
            window,
            cx,
        );
    }

    /// The same panel for a question that only takes rows out of the list.
    pub(crate) fn confirm_delete_kind(
        &mut self,
        text: String,
        ids: Vec<u64>,
        _count: u64,
        files: bool,
        _finished: u64,
        kind: ConfirmKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.confirm_dialog = Some(ConfirmDialog {
            text,
            ids,
            files,
            for_good: self.settings.delete_for_good,
            kind,
            focus,
        });
        cx.notify();
    }

    /// Closes the duplicate question.
    pub(crate) fn close_duplicate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.surfaces.duplicate = None;
        crate::add_window::focus_main(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The choice of Options → Downloads' duplicate question: add with a new
    /// name, overwrite, or use the row already in the list.
    pub(crate) fn answer_duplicate(
        &mut self,
        choice: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.surfaces.duplicate.take() else {
            return;
        };
        let saved = self.settings.duplicate_action;
        self.settings.duplicate_action = choice;
        self.add_plain(
            dialog.url,
            dialog.name,
            dialog.dir,
            dialog.context.unwrap_or_default(),
            None,
            dialog.paused,
            window,
            cx,
        );
        self.settings.duplicate_action = saved;
        if !self.add_window_alive() {
            crate::add_window::focus_main(&self.focus.clone(), cx);
        }
        cx.notify();
    }

    /// The original's duplicate-link question, with its own four answers.
    pub(crate) fn duplicate_dialog_view(
        &self,
        t: &Tokens,
        dialog: &DuplicateAdd,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
                    .id("duplicate-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_duplicate(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(32.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("duplicate-dialog", &dialog.focus)
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr("Duplicate download link")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child(tr("A file with this name is already there:")),
                    )
                    .child(div().text_xs().child(dialog.url.clone()))
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("duplicate-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_duplicate(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("duplicate-numbered")
                                    .label(tr("Add with numbered name"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answer_duplicate(1, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("duplicate-overwrite")
                                    .label(tr("Overwrite existing file"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answer_duplicate(2, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("duplicate-existing")
                                    .label(tr("Use the existing download"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.answer_duplicate(3, window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Closes the checksum question and returns the keyboard to the list.
    pub(crate) fn close_checksum(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.surfaces.checksum_dialog = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// Closes the question and returns the keyboard to the downloads list.
    /// Opens "Keep sharing?" (#2577) about finished torrents waiting for the
    /// answer, or adds them to the one already open.
    pub(crate) fn open_share_ask(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        if let Some(ask) = &mut self.surfaces.share_ask {
            let mut added = false;
            for id in ids {
                if !ask.ids.contains(&id) {
                    ask.ids.push(id);
                    added = true;
                }
            }
            if added {
                cx.notify();
            }
            return;
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.share_ask = Some(ShareAsk { ids, focus });
        cx.notify();
    }

    /// "Keep sharing?" answered (#2577): yes keeps finished torrents sharing
    /// (and shares the waiting ones now); no stops them. The answer is kept
    /// in Torrent settings too.
    pub(crate) fn answer_share(
        &mut self,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.surfaces.share_ask.take().is_none() {
            return;
        }
        self.settings.torrent_keep_sharing = yes;
        self.settings.torrent_share_asked = true;
        self.persist_settings();
        if let Some(hub) = &self.torrent {
            hub.apply_sharing(&self.settings);
        }
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// "Keep sharing?" closed unanswered (#2577): these torrents aren't
    /// shared, and the question comes again next time.
    pub(crate) fn dismiss_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.surfaces.share_ask.take().is_some() {
            if let Some(hub) = &self.torrent {
                hub.dismiss_asking();
            }
        }
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The "Keep sharing?" question in plain words (#2577): what sharing is
    /// and the guard rails Torrent settings has (the limit it stops at, the
    /// upload it may use, metered connections), with Yes and No.
    pub(crate) fn share_ask_view(
        &self,
        t: &Tokens,
        ask: &ShareAsk,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let names: Vec<String> = self
            .tasks
            .iter()
            .filter(|task| ask.ids.contains(&task.id))
            .map(|task| task.name.clone())
            .collect();
        let heading = match names.as_slice() {
            [one] => fmt(
                tr("{name} has finished. Keep sharing it?"),
                &[("name", &i18n::isolate(one))],
            ),
            _ => tr("Your torrents have finished. Keep sharing them?").to_owned(),
        };
        let mut points: Vec<String> = Vec::new();
        let limits = mdm_core::torrent::SharingLimits::of(&self.settings);
        points.push(match (limits.ratio, limits.secs) {
            (Some(r), _) if (r - 1.0).abs() < 0.005 => tr(
                "It stops by itself once it has sent as much as you downloaded (a share ratio of 1.00).",
            )
            .to_owned(),
            (Some(r), _) => fmt(
                tr("It stops by itself at a share ratio of {ratio} (sent ÷ downloaded)."),
                &[("ratio", &i18n::decimal(r, 2))],
            ),
            (None, Some(secs)) => fmt(
                tr("It stops by itself after sharing for {time}."),
                &[(
                    "time",
                    &mdm_core::task::time_taken(secs.saturating_mul(1_000)),
                )],
            ),
            (None, None) => tr("It goes on until you stop it.").to_owned(),
        });
        if self.settings.torrent_upload_auto {
            points.push(
                tr("It uses at most half of your upload speed, so browsing and calls stay fast.")
                    .to_owned(),
            );
        } else if let Some(own) = self.settings.torrent_upload_limit() {
            points.push(fmt(
                tr("It uploads at most {speed}."),
                &[("speed", &mdm_core::rate(own))],
            ));
        }
        if self.settings.torrent_metered_pause {
            points.push(
                tr("It pauses on mobile data, hotspots and other metered connections.").to_owned(),
            );
        }
        points.push(tr("You can change this any time in Torrent settings.").to_owned());
        let mut bullets = v_flex().gap_1().pl(rems(0.25));
        for point in points {
            bullets = bullets.child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .w_full()
                    .child(div().text_color(t.text_tertiary).child("•"))
                    .child(div().flex_1().min_w_0().child(point)),
            );
        }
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
                    .id("share-ask-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.dismiss_share(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(29.5))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&ask.focus)
                    .focus_trap("share-ask", &ask.focus)
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key.as_str() == "escape" {
                            cx.stop_propagation();
                            this.dismiss_share(window, cx);
                        }
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr("Sharing torrents")),
                    )
                    .child(div().text_size(rems(0.9375)).child(heading))
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(t.text_secondary)
                            .child(tr(
                                "Sharing sends pieces of what you downloaded to other people who are downloading the same torrent, the way you got it from them.",
                            )),
                    )
                    .child(bullets)
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("share-ask-no")
                                    .label(tr("No, don't share"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.answer_share(false, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("share-ask-yes")
                                    .label(tr("Yes, keep sharing"))
                                    .primary()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.answer_share(true, window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Tasks → Import → From clipboard (#2913): reads the links or `.ef2`
    /// blocks in the clipboard's text and shows them to check before adding.
    /// No text, or nothing to download in it, says so in a notification.
    pub(crate) fn open_clipboard_import(
        &mut self,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            self.show_notification(
                Notification::info(tr(
                    "The clipboard holds no text. Copy some links, or a text with links in it, and try again.",
                ))
                .title(tr("Import")),
                cx,
            );
            return;
        };
        let links = mdm_core::transfer::import(&text);
        if links.is_empty() {
            self.show_notification(
                Notification::info(tr(
                    "No download links were found in the clipboard. Copy a text with http, https, ftp or magnet links in it, and try again.",
                ))
                .title(tr("Import")),
                cx,
            );
            return;
        }
        self.open_import_links(links, None, window, cx);
    }

    /// Shows links found in a drop (a list of addresses, a shortcut, several
    /// links at once) to check before adding (#2684); `source` names where
    /// they came from.
    pub(crate) fn open_import_links(
        &mut self,
        links: Vec<mdm_core::transfer::Imported>,
        source: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if links.is_empty() {
            return;
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.clipboard_import = Some(ClipboardImport {
            links,
            source,
            focus,
        });
        cx.notify();
    }

    pub(crate) fn close_clipboard_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.surfaces.clipboard_import = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The clipboard import's Add to queue: every link found becomes a
    /// download (magnet links open an Add sheet in turn), each with what the
    /// text gave of its request context.
    pub(crate) fn confirm_clipboard_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.surfaces.clipboard_import.take() else {
            return;
        };
        let hold = self.settings.only_add_to_queue;
        for link in dialog.links {
            if super::overlays::is_torrent_link(&link.url) {
                self.surfaces.pending_add_queue.push_back(link.url);
                continue;
            }
            self.queue_download(
                link.url,
                String::new(),
                None,
                link.name,
                link.cookies,
                link.referer,
                None,
                None,
                false,
                None,
                None,
                link.user_agent,
                hold,
                cx,
            );
        }
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The clipboard import dialog (#2913): the links found, one a line, and
    /// Add to queue / Cancel.
    pub(crate) fn clipboard_import_view(
        &self,
        t: &Tokens,
        dialog: &ClipboardImport,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = dialog.links.len();
        let mut list = v_flex().gap_1().max_h(rems(14.0)).overflow_y_scrollbar();
        for link in &dialog.links {
            let mut line = link.url.clone();
            if let Some(name) = link.name.as_deref().filter(|n| !n.is_empty()) {
                line.push_str("  —  ");
                line.push_str(name);
            }
            list = list.child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .truncate()
                    .child(line),
            );
        }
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
                    .id("clipboard-import-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_clipboard_import(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(34.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("clipboard-import", &dialog.focus)
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => {
                                cx.stop_propagation();
                                this.close_clipboard_import(window, cx);
                            }
                            "enter" if !event.keystroke.modifiers.platform
                                && !event.keystroke.modifiers.control =>
                            {
                                cx.stop_propagation();
                                this.confirm_clipboard_import(window, cx);
                            }
                            _ => {}
                        }
                    }))
                    .child(div().text_sm().font_semibold().child(match &dialog.source {
                        Some(source) => format!("{} ({count})", source),
                        None => format!("{} ({count})", tr("Add batch download from clipboard")),
                    }))
                    .child(list)
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("clipboard-import-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.close_clipboard_import(window, cx);
                                        },
                                    )),
                            )
                            .child(
                                Button::new("clipboard-import-add")
                                    .label(tr("Add to queue"))
                                    .primary()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.confirm_clipboard_import(window, cx);
                                        },
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Opens the Import download list window (#3051) for a backup that was
    /// read: what it holds, and what importing it into this list would add.
    pub(crate) fn open_list_import(
        &mut self,
        path: std::path::PathBuf,
        incoming: mdm_core::listbackup::Incoming,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plan = mdm_core::listbackup::plan(
            &incoming,
            &self.tasks,
            &self.settings.custom_categories,
            self.next_id,
            &|cat| self.settings.category_folder(cat),
        );
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.list_import = Some(ListImportDialog {
            path,
            incoming,
            plan,
            settings_ticked: false,
            focus,
        });
        cx.notify();
    }

    pub(crate) fn close_list_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.surfaces.list_import = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The Import download list window's Import: adds the file's downloads
    /// (worked out again against the list as it is now), its new categories,
    /// and — when ticked — shows the settings through Options' own import
    /// review.
    pub(crate) fn confirm_list_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.surfaces.list_import.take() else {
            return;
        };
        let plan = mdm_core::listbackup::plan(
            &dialog.incoming,
            &self.tasks,
            &self.settings.custom_categories,
            self.next_id,
            &|cat| self.settings.category_folder(cat),
        );
        let added = plan.add.len();
        let same = plan.same;
        let new_categories = plan.new_categories;
        let settings_text = if dialog.settings_ticked {
            dialog.incoming.settings.clone()
        } else {
            None
        };
        if added > 0 {
            self.tasks.extend(plan.add);
            self.next_id = self.next_id.max(plan.next_id);
        }
        if new_categories > 0 {
            self.settings.custom_categories = plan.categories;
            self.persist_settings();
        }
        if added > 0 || new_categories > 0 {
            self.persist();
            self.show_notification(
                Notification::info(mdm_core::listbackup::imported_text(added, same))
                    .title(tr("Import download list")),
                cx,
            );
        }
        window.focus(&self.focus.clone(), cx);
        if let Some(text) = settings_text {
            self.start_import_text(text, window, cx);
        }
        cx.notify();
    }

    /// The Import download list window (#3051): the file's lines, "Also
    /// import the settings" when the file has them, Import and Cancel.
    pub(crate) fn list_import_view(
        &self,
        t: &Tokens,
        dialog: &ListImportDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = mdm_core::listbackup::lines(&dialog.path, &dialog.incoming, &dialog.plan);
        let has_settings = mdm_core::listbackup::has_settings(&dialog.incoming);
        let ticked = dialog.settings_ticked;
        let can_import = !dialog.plan.add.is_empty()
            || dialog.plan.new_categories > 0
            || (has_settings && ticked);
        let mut body = v_flex().gap_2().max_h(rems(18.0)).overflow_y_scrollbar();
        for line in lines {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(line),
            );
        }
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
                    .id("list-import-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_list_import(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(32.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("list-import", &dialog.focus)
                    .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => {
                                cx.stop_propagation();
                                this.close_list_import(window, cx);
                            }
                            "enter" if !event.keystroke.modifiers.platform
                                && !event.keystroke.modifiers.control =>
                            {
                                cx.stop_propagation();
                                let ok = this.surfaces.list_import.as_ref().is_some_and(|d| {
                                    !d.plan.add.is_empty()
                                        || d.plan.new_categories > 0
                                        || (d.settings_ticked
                                            && d.incoming.settings.is_some())
                                });
                                if ok {
                                    this.confirm_list_import(window, cx);
                                }
                            }
                            _ => {}
                        }
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr("Import download list")),
                    )
                    .child(body)
                    .when(has_settings, |this| {
                        this.child(
                            Checkbox::new("list-import-settings")
                                .label(tr(
                                    "Also import the settings (you see each change before it is made)",
                                ))
                                .checked(ticked)
                                .on_change(cx.listener(
                                    |this, next: &bool, _window, cx| {
                                        if let Some(dialog) = &mut this.surfaces.list_import {
                                            dialog.settings_ticked = *next;
                                        }
                                        cx.notify();
                                    },
                                )),
                        )
                    })
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("list-import-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.close_list_import(window, cx);
                                        },
                                    )),
                            )
                            .child(
                                Button::new("list-import-go")
                                    .label(tr("Import"))
                                    .primary()
                                    .disabled(!can_import)
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.confirm_list_import(window, cx);
                                        },
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Export unfinished download... (#2698, #3117): opened for one stopped
    /// download that has data on disk to go on from.
    pub(crate) fn open_unfinished_export(
        &mut self,
        task_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.tasks.iter().find(|task| task.id == task_id) else {
            return;
        };
        if !mdm_core::partpack::exportable(task) {
            return;
        }
        let src = mdm_core::partpack::Source::of(task);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.surfaces.unfinished_export = Some(UnfinishedExport {
            src,
            private: false,
            focus,
        });
        cx.notify();
    }

    pub(crate) fn close_unfinished_export(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.surfaces.unfinished_export = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// Export...: the Save dialog, then the package written beside the
    /// window; the notice says where and how much of it went in.
    pub(crate) fn export_unfinished(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.surfaces.unfinished_export.take() else {
            return;
        };
        window.focus(&self.focus.clone(), cx);
        let prompt = tr("Export unfinished download").to_string();
        let suggested = dialog.src.package_name();
        let src = dialog.src.clone();
        let private = dialog.private;
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    crate::shell::pick_save_path(&prompt, &suggested)
                })
                .await;
            let Some(path) = picked else {
                return;
            };
            let (src2, path2) = (src.clone(), path.clone());
            let result = cx
                .background_executor()
                .spawn(async move {
                    let copying = mdm_core::partpack::Copying::default();
                    mdm_core::partpack::export(
                        &src2,
                        private,
                        std::path::Path::new(&path2),
                        &copying,
                    )
                })
                .await;
            let _ = this.update_in(cx, |shell, _window, cx| {
                let title = tr("Export unfinished download");
                match result {
                    Ok(_n) => shell.show_notification(
                        Notification::info(mdm_core::partpack::saved_text(
                            std::path::Path::new(&path),
                            &src,
                        ))
                        .title(title),
                        cx,
                    ),
                    Err(why) => shell.show_notification(
                        Notification::error(why.text()).title(title),
                        cx,
                    ),
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Import unfinished download... (#2698, #3117): the Open dialog, then
    /// the package read and checked beside the window.
    pub(crate) fn import_unfinished(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = tr("Import unfinished download").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let path = crate::shell::pick_import_file(&prompt)?;
                    let result =
                        mdm_core::partpack::read(std::path::Path::new(&path));
                    Some((path, result))
                })
                .await;
            let Some((_path, result)) = read else {
                return;
            };
            let _ = this.update_in(cx, |shell, window, cx| {
                let title = tr("Import unfinished download");
                match result {
                    Ok(incoming) => {
                        let focus = cx.focus_handle();
                        focus.focus(window, cx);
                        shell.surfaces.unfinished_import = Some(UnfinishedImport {
                            incoming,
                            focus,
                        });
                        cx.notify();
                    }
                    Err(why) => shell.show_notification(
                        Notification::error(why.text()).title(title),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    pub(crate) fn close_unfinished_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.surfaces.unfinished_import = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// Import: the folder the person picks, then the data written into it
    /// beside the window and its row added to the list, stopped, so Resume
    /// goes on from there.
    pub(crate) fn confirm_unfinished_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.surfaces.unfinished_import.take() else {
            return;
        };
        window.focus(&self.focus.clone(), cx);
        let inc = dialog.incoming;
        let prompt = tr("Save the unfinished download to").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    let Some(folder) = crate::shell::pick_folder(&prompt) else {
                        return None;
                    };
                    let copying = mdm_core::partpack::Copying::default();
                    let result = mdm_core::partpack::take(
                        &inc,
                        std::path::Path::new(&folder),
                        &copying,
                    );
                    Some((inc, result))
                })
                .await;
            let Some((inc, result)) = done else {
                return;
            };
            let _ = this.update_in(cx, |shell, _window, cx| {
                let title = tr("Import unfinished download");
                match result {
                    Ok(dest) => {
                        shell.next_id += 1;
                        let id = shell.next_id;
                        let task = mdm_core::partpack::task(&inc, id, dest);
                        shell.tasks.insert(0, task);
                        shell.selection.set(id);
                        shell.persist();
                        shell.show_notification(
                            Notification::info(mdm_core::partpack::imported_text(&inc))
                                .title(title),
                            cx,
                        );
                    }
                    Err(why) => shell.show_notification(
                        Notification::error(why.text()).title(title),
                        cx,
                    ),
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Export unfinished download's window (#2698, #3117): what goes in the
    /// file, the check box for request headers and cookies, Export... and
    /// Cancel.
    pub(crate) fn unfinished_export_view(
        &self,
        t: &Tokens,
        dialog: &UnfinishedExport,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut lines = v_flex().gap_2();
        for line in mdm_core::partpack::export_lines(&dialog.src) {
            lines = lines.child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(line),
            );
        }
        let note = mdm_core::partpack::private_note(&dialog.src);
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
                    .id("unfinished-export-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_unfinished_export(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(30.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("unfinished-export", &dialog.focus)
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => {
                                cx.stop_propagation();
                                this.close_unfinished_export(window, cx);
                            }
                            "enter" if !event.keystroke.modifiers.platform
                                && !event.keystroke.modifiers.control =>
                            {
                                cx.stop_propagation();
                                this.export_unfinished(window, cx);
                            }
                            _ => {}
                        }
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr("Export unfinished download")),
                    )
                    .child(lines)
                    .child(
                        Checkbox::new("unfinished-export-private")
                            .label(tr("Include request headers and cookies"))
                            .checked(dialog.private)
                            .on_change(cx.listener(|this, next: &bool, _window, cx| {
                                if let Some(dialog) = &mut this.surfaces.unfinished_export {
                                    dialog.private = *next;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .pl(rems(1.5))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(note),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("unfinished-export-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.close_unfinished_export(window, cx);
                                        },
                                    )),
                            )
                            .child(
                                Button::new("unfinished-export-go")
                                    .label(tr("Export..."))
                                    .primary()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.export_unfinished(window, cx);
                                        },
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Import unfinished download's window (#2698, #3117): what the package
    /// holds, Import and Cancel.
    pub(crate) fn unfinished_import_view(
        &self,
        t: &Tokens,
        dialog: &UnfinishedImport,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut lines = v_flex().gap_2();
        for line in mdm_core::partpack::import_lines(&dialog.incoming) {
            lines = lines.child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(line),
            );
        }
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
                    .id("unfinished-import-scrim")
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_unfinished_import(window, cx);
                    })),
            )
            .child(
                v_flex()
                    .w(rems(30.0))
                    .p_5()
                    .gap_3()
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude()
                    .track_focus(&dialog.focus)
                    .focus_trap("unfinished-import", &dialog.focus)
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => {
                                cx.stop_propagation();
                                this.close_unfinished_import(window, cx);
                            }
                            "enter" if !event.keystroke.modifiers.platform
                                && !event.keystroke.modifiers.control =>
                            {
                                cx.stop_propagation();
                                this.confirm_unfinished_import(window, cx);
                            }
                            _ => {}
                        }
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr("Import unfinished download")),
                    )
                    .child(lines)
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("unfinished-import-cancel")
                                    .label(tr("Cancel"))
                                    .ghost()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.close_unfinished_import(window, cx);
                                        },
                                    )),
                            )
                            .child(
                                Button::new("unfinished-import-go")
                                    .label(tr("Import"))
                                    .primary()
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.confirm_unfinished_import(window, cx);
                                        },
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn close_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.surfaces.confirm_dialog = None;
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// The confirm dialog's Yes: the rows go, with their files when the box is
    /// ticked. The button and Enter (#3182) both come here.
    pub(crate) fn accept_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.surfaces.confirm_dialog.take() else {
            return;
        };
        if let ConfirmKind::Redownload(id) = dialog.kind {
            self.redownload_task(id, cx);
            window.focus(&self.focus.clone(), cx);
            cx.notify();
            return;
        }
        if dialog.files {
            let failures = self.remove_files_rows(&dialog.ids, dialog.for_good, cx);
            self.report_delete_failures(failures, window, cx);
        } else {
            self.remove_rows(&dialog.ids, cx);
        }
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// What the delete question says of the finished files going with their
    /// downloads (#1563, #2661): how many move to the system's bin, and how
    /// many go for good, and why: the user chose it in Options, or their
    /// drive's bin can't take them. GPUI hands the whole batch to the bin (or
    /// deletes for good); a bin that refuses reports a failure.
    /// Upstream's ConfirmDelete: the sentence, the file box, the warning about
    /// finished files, Yes / No, and "don't show again". Tab stays inside.
    pub(crate) fn confirm_dialog_view(
        &self,
        t: &Tokens,
        dialog: &ConfirmDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let files = dialog.files;
        let redownload = matches!(dialog.kind, ConfirmKind::Redownload(_));
        let missing = dialog.kind == ConfirmKind::DeleteMissing;
        let show_box = !redownload && !missing;
        let title = if redownload {
            tr("Redownload").to_owned()
        } else {
            tr("Are you sure you want to permanently delete the selected task?").to_owned()
        };
        let subtitle = if redownload {
            dialog.text.clone()
        } else {
            tr("You cannot undo this action").to_owned()
        };
        let confirm_label = if redownload {
            tr("Redownload").to_owned()
        } else {
            tr("Delete now").to_owned()
        };
        // Enter is the dialog's OK wherever the focus is: on the check box it
        // would otherwise just tick it (#3182). Taken before the control sees it.
        let key_listener = cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key.as_str() == "enter"
                && !event.keystroke.modifiers.platform
                && !event.keystroke.modifiers.control
            {
                cx.stop_propagation();
                this.accept_confirm(window, cx);
            }
        });
        let icon: AnyElement = if redownload {
            Icon::new(IconName::Info)
                .with_size(px(56.))
                .text_color(t.accent)
                .into_any_element()
        } else {
            Icon::new(IconName::Trash)
                .with_size(px(64.))
                .text_color(t.danger_action)
                .into_any_element()
        };
        let check_row = show_box.then(|| {
            confirm_check_row(
                "confirm-delete-files",
                files,
                tr("Also delete local files").to_owned(),
                &t,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                if let Some(dialog) = &mut this.surfaces.confirm_dialog {
                    dialog.files = !dialog.files;
                }
                cx.notify();
            }))
            .into_any_element()
        });
        let cancel = dialog_button(
            "confirm-cancel",
            tr("Cancel").to_owned(),
            DialogButtonKind::Neutral,
            &t,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close_confirm(window, cx);
        }));
        let confirm_kind = if redownload {
            DialogButtonKind::Primary
        } else {
            DialogButtonKind::Danger
        };
        let confirm = dialog_button(
            "confirm-delete",
            confirm_label,
            confirm_kind,
            &t,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.accept_confirm(window, cx);
        }));
        let card = confirm_card_layout(
            &t,
            self.dark,
            icon,
            title,
            subtitle,
            check_row,
            dialog_actions(cancel, confirm),
        )
        .track_focus(&dialog.focus)
        .focus_trap("confirm-dialog", &dialog.focus)
        .capture_key_down(key_listener);
        modal_frame(
            &t,
            "confirm-scrim",
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_confirm(window, cx);
            }),
            card,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_gallery_link, is_torrent_link, looks_like_video, sanitize_folder, video_picker_name,
    };

    #[test]
    fn video_ticks_name_a_file_then_a_folder() {
        let quality = |ext: &str, height: Option<u32>| mdm_core::video::Quality {
            label: format!("{ext} quality"),
            selector: String::new(),
            ext: ext.to_owned(),
            size: None,
            approx: false,
            height,
            fps: None,
            codec: None,
            range: None,
            kbps: None,
        };
        let qualities = vec![quality("mp4", Some(1080)), quality("m4a", None)];
        let container = mdm_core::video::VideoContainer::Mp4;
        assert_eq!(
            video_picker_name(&qualities, &[0], false, 0, "clip.mp4", container).as_deref(),
            Some("clip.mp4")
        );
        assert_eq!(
            video_picker_name(&qualities, &[0, 1], false, 0, "clip.mp4", container).as_deref(),
            Some("clip")
        );
        assert_eq!(
            video_picker_name(&qualities, &[1], false, 0, "clip", container).as_deref(),
            Some("clip.m4a")
        );
        assert_eq!(
            video_picker_name(&qualities, &[], false, 0, "clip", container),
            None
        );
        // The page's picture and the subtitles name files of their own too.
        assert_eq!(
            video_picker_name(&qualities, &[], true, 0, "clip", container).as_deref(),
            Some("clip.jpg")
        );
        assert_eq!(
            video_picker_name(&qualities, &[], false, 1, "clip", container).as_deref(),
            Some("clip.srt")
        );
        // Two subtitle languages are several files: a folder, as for ticks.
        assert_eq!(
            video_picker_name(&qualities, &[], false, 2, "clip", container).as_deref(),
            Some("clip")
        );
        assert_eq!(
            video_picker_name(&qualities, &[0], true, 0, "clip", container).as_deref(),
            Some("clip")
        );
    }

    /// The confirmation card follows Thunder's copy and is assembled from
    /// the shared controls (modal frame, card layout, dialog buttons).
    #[test]
    fn the_delete_dialog_uses_thunders_copy_and_controls() {
        let source = include_str!("overlays.rs");
        for text in [
            "Are you sure you want to permanently delete the selected task?",
            "You cannot undo this action",
            "Also delete local files",
            "Delete now",
            "IconName::Trash",
            "confirm_card_layout",
            "dialog_button",
            "dialog_actions",
            "modal_frame",
        ] {
            assert!(source.contains(text), "missing {text:?} in the dialog");
        }
    }

    #[test]
    fn a_magnet_is_parsed_in_the_add_sheet() {
        assert!(is_torrent_link("magnet:?xt=urn:btih:abc"));
        assert!(!is_torrent_link("https://example.com/file.zip"));
    }

    /// The sheet takes gallery-dl's way from the address, as the original
    /// takes it to its own "Download a gallery" window.
    #[test]
    fn gallery_pages_are_recognised_from_the_address() {
        assert!(is_gallery_link(
            "https://commons.wikimedia.org/wiki/Category:Sunsets"
        ));
        assert!(is_gallery_link(
            "https://www.flickr.com/photos/nasa/albums/72177720313923911"
        ));
        assert!(is_gallery_link("https://www.pixiv.net/en/users/123456"));
        // A file, and an ordinary page, keep the normal download path.
        assert!(!is_gallery_link(
            "https://commons.wikimedia.org/wiki/File:Sunset.jpg"
        ));
        assert!(!is_gallery_link("https://example.com/files/a.zip"));
        assert!(!is_gallery_link("https://example.com/page"));
    }

    /// Only video sites' pages and stream playlists go to yt-dlp, as in
    /// upstream's Add URL: a download endpoint without an extension is a
    /// plain download whose response names the file (a `.dmg` here).
    #[test]
    fn only_video_pages_go_to_the_video_engine() {
        assert!(looks_like_video(
            "https://www.youtube.com/watch?v=Tg6byXUo8RU"
        ));
        assert!(looks_like_video("https://vimeo.com/76979871"));
        assert!(looks_like_video("https://cdn.example/hls/master.m3u8"));
        assert!(!looks_like_video("https://usemagpie.ai/download"));
        assert!(!looks_like_video("https://example.com/page"));
        assert!(!looks_like_video("https://example.com/files/a.zip"));
    }

    #[test]
    fn playlist_title_becomes_a_single_folder_name() {
        assert_eq!(sanitize_folder("A/Playlist: 2026"), "A_Playlist_ 2026");
        assert_eq!(sanitize_folder("  ..  "), "playlist");
        assert_eq!(sanitize_folder("正常标题"), "正常标题");
    }

    #[test]
    fn the_connections_box_takes_one_to_the_limit_and_nothing_else() {
        assert_eq!(crate::shell::Shell::wanted_connections("2", 32), Some(2));
        assert_eq!(crate::shell::Shell::wanted_connections(" 32 ", 32), Some(32));
        assert_eq!(crate::shell::Shell::wanted_connections("33", 32), None);
        assert_eq!(crate::shell::Shell::wanted_connections("0", 32), None);
        assert_eq!(crate::shell::Shell::wanted_connections("", 32), None);
        assert_eq!(crate::shell::Shell::wanted_connections("100", 128), Some(100));
    }

}
