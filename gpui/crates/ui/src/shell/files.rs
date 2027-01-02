//! Sizes, ages, file names, and the system calls that open or trash a file:
//! the conversions a row needs, with no state and no elements.

use mdm_core::i18n::{self, t as tr};

use super::*;

/// The text and rich-text (HTML) flavors of the clipboard, as copied from a
/// web page or another rich document.
pub(crate) struct ClipboardContent {
    pub text: String,
    pub html: Option<String>,
}

/// Read all the clipboard flavors the Add window uses. `None` when the
/// clipboard is busy or holds neither text nor HTML.
pub(crate) fn read_clipboard_content() -> Option<ClipboardContent> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let text = clipboard.get_text().unwrap_or_default();
    let html = clipboard.get().html().ok().filter(|h| !h.trim().is_empty());
    if text.trim().is_empty() && html.is_none() {
        return None;
    }
    Some(ClipboardContent { text, html })
}

/// Links from a rich clipboard: HTML anchors/media first, then links written
/// plainly in the text, each once in order. Plain text without an HTML flavor
/// goes through the same link list the new-task box uses (wildcards kept as
/// typed by the caller, expanded when added).
pub(crate) fn rich_clipboard_links(content: &ClipboardContent) -> Vec<String> {
    let mut links = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(html) = content.html.as_deref() {
        for link in mdm_core::transfer::html_links(html) {
            if seen.insert(mdm_core::transfer::same_key(&link)) {
                links.push(link);
            }
        }
    }
    for link in super::overlays::add_link_list(&content.text) {
        if looks_like_link(&link) && seen.insert(mdm_core::transfer::same_key(&link)) {
            links.push(link);
        }
    }
    links
}

/// What the clipboard offered: a link (or a list of links from a copied rich
/// text), and why there is none when there isn't.
pub(crate) fn clipboard_link() -> (String, Option<String>) {
    match read_clipboard_content() {
        Some(content) => {
            let html_links = content
                .html
                .as_deref()
                .map(mdm_core::transfer::html_links)
                .unwrap_or_default();
            if !html_links.is_empty() {
                let mut links = html_links;
                let mut seen: std::collections::HashSet<String> = links
                    .iter()
                    .map(|l| mdm_core::transfer::same_key(l))
                    .collect();
                for link in super::overlays::add_link_list(&content.text) {
                    if looks_like_link(&link) && seen.insert(mdm_core::transfer::same_key(&link)) {
                        links.push(link);
                    }
                }
                return (links.join("\n"), None);
            }
            if looks_like_link(&content.text) {
                return (content.text.trim().to_string(), None);
            }
            let links: Vec<String> = super::overlays::add_link_list(&content.text)
                .into_iter()
                .filter(|link| looks_like_link(link))
                .collect();
            if !links.is_empty() {
                return (links.join("\n"), None);
            }
            (
                String::new(),
                Some(
                    tr("No download links were found in the clipboard. Copy a text with http, https, ftp or magnet links in it, and try again.")
                        .into(),
                ),
            )
        }
        None => (
            String::new(),
            Some(tr("The clipboard is busy: try again.").into()),
        ),
    }
}

/// `value` as data inside a translated sentence (a number, a path, a reason): a
/// left-to-right isolate, so an Arabic or Hebrew window keeps it in order.
pub(crate) fn data(value: impl std::fmt::Display) -> String {
    i18n::ltr(&value.to_string())
}

/// Plays the sound file chosen for an event, without waiting for it: afplay
/// on macOS; paplay, then aplay, on Linux; Windows' own sound player — as the
/// original plays them.
pub(crate) fn play_sound(file: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("afplay").arg(file).spawn();
    }
    #[cfg(windows)]
    {
        crate::windows_shell::play_sound(file);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let path = file.to_owned();
        std::thread::spawn(move || {
            let played = std::process::Command::new("paplay")
                .arg(&path)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !played {
                let _ = std::process::Command::new("aplay").arg("-q").arg(&path).spawn();
            }
        });
    }
}

/// The sound file picked in the system's own dialog; None when it was
/// cancelled or the system has no such dialog.
pub(crate) fn pick_sound_file() -> Option<String> {
    #[cfg(windows)]
    {
        crate::windows_shell::pick_files(
            "Sound",
            &[("Audio files", "*.wav;*.mp3;*.ogg;*.wma;*.flac")],
            false,
        )
        .into_iter()
        .next()
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        let (command, args): (&str, [&str; 2]) = (
            "osascript",
            [
                "-e",
                "POSIX path of (choose file with prompt \"Sound\" of type {\"public.audio\"})",
            ],
        );
        #[cfg(not(target_os = "macos"))]
        let (command, args): (&str, [&str; 2]) = ("zenity", ["--file-selection", "--title=Sound"]);
        let output = std::process::Command::new(command).args(args).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!path.is_empty()).then_some(path)
    }
}

/// The folder picked in the system's own dialog; None when it was cancelled
/// or the system has no such dialog.
pub(crate) fn pick_folder(prompt: &str) -> Option<String> {
    pick_path(prompt, true)
}

/// A program picked in the system's own dialog (Helpers: "Use another
/// program..."); None when it was cancelled or there is no such dialog.
pub(crate) fn pick_program_file(prompt: &str) -> Option<String> {
    pick_path(prompt, false)
}

/// A cookie file picked in the system's own dialog (Options → Sites Logins →
/// Cookies for video sites → From a file, #2691); None when cancelled.
pub(crate) fn pick_cookie_file(prompt: &str) -> Option<String> {
    pick_path(prompt, false)
}

/// A settings file picked to import (Options → Export / Import settings,
/// #1891); None when cancelled.
pub(crate) fn pick_import_file(prompt: &str) -> Option<String> {
    pick_path(prompt, false)
}

/// Several `.torrent` files picked at once (Open torrent file, #3077): the
/// paths in the order the dialog lists them; empty when cancelled or when the
/// system has no such dialog.
pub(crate) fn pick_torrent_files(prompt: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        crate::windows_shell::pick_files(
            prompt,
            &[("Torrent files", "*.torrent"), ("All files", "*.*")],
            true,
        )
    }
    #[cfg(not(windows))]
    {
        let quoted = prompt.replace('\\', "\\\\").replace('"', "\\\"");
        #[cfg(target_os = "macos")]
        let output = {
            let script = format!(
                "set out to \"\"\nrepeat with f in (choose file with prompt \"{quoted}\" of type {{\"public.torrent\"}} with multiple selections allowed)\nset out to out & POSIX path of f & linefeed\nend repeat\nreturn out"
            );
            std::process::Command::new("osascript")
                .arg("-e")
                .arg(script)
                .output()
                .ok()
        };
        #[cfg(not(target_os = "macos"))]
        let output = std::process::Command::new("zenity")
            .arg("--file-selection")
            .arg("--multiple")
            .arg("--separator=\n")
            .arg(format!("--title={prompt}"))
            .arg("--file-filter=Torrent files | *.torrent *.TORRENT")
            .output()
            .ok();
        let Some(output) = output else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// Where the user wants a file written (Torrent → Save .torrent file as...,
/// #2813): the system's own Save dialog, with `suggested` as its name. None
/// when it was cancelled or there is no such dialog.
pub(crate) fn pick_save_path(prompt: &str, suggested: &str) -> Option<String> {
    #[cfg(windows)]
    {
        crate::windows_shell::pick_save(
            prompt,
            suggested,
            &[("Torrent files", "*.torrent"), ("All files", "*.*")],
            "torrent",
        )
    }
    #[cfg(not(windows))]
    {
        // A prompt or a name holding a quote stays one string for AppleScript.
        let quoted = prompt.replace('\\', "\\\\").replace('"', "\\\"");
        let named = suggested.replace('\\', "\\\\").replace('"', "\\\"");
        #[cfg(target_os = "macos")]
        let mut command = {
            let mut command = std::process::Command::new("osascript");
            command.arg("-e").arg(format!(
                "POSIX path of (choose file name with prompt \"{quoted}\" default name \"{named}\")"
            ));
            command
        };
        #[cfg(not(target_os = "macos"))]
        let mut command = {
            let mut command = std::process::Command::new("zenity");
            command
                .arg("--file-selection")
                .arg("--save")
                .arg("--confirm-overwrite")
                .arg(format!("--title={prompt}"))
                .arg(format!("--filename={suggested}"));
            command
        };
        let output = command.output().ok()?;
        if !output.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!path.is_empty()).then_some(path)
    }
}

/// The system's own dialog for a folder or for a file: AppleScript on macOS,
/// zenity on Linux, the common file dialog on Windows. Its prompt is the
/// window's title, so it says what is being picked.
fn pick_path(prompt: &str, folder: bool) -> Option<String> {
    #[cfg(windows)]
    {
        if folder {
            crate::windows_shell::pick_folder(prompt)
        } else {
            crate::windows_shell::pick_files(prompt, &[("All files", "*.*")], false)
                .into_iter()
                .next()
        }
    }
    #[cfg(not(windows))]
    {
        // A prompt holding a quote stays one string for AppleScript.
        let quoted = prompt.replace('\\', "\\\\").replace('"', "\\\"");
        #[cfg(target_os = "macos")]
        let mut command = {
            let what = if folder { "choose folder" } else { "choose file" };
            let mut command = std::process::Command::new("osascript");
            command
                .arg("-e")
                .arg(format!("POSIX path of ({what} with prompt \"{quoted}\")"));
            command
        };
        #[cfg(not(target_os = "macos"))]
        let mut command = {
            let mut command = std::process::Command::new("zenity");
            command
                .arg("--file-selection")
                .arg(format!("--title={prompt}"));
            if folder {
                command.arg("--directory");
            }
            command
        };
        let output = command.output().ok()?;
        if !output.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!path.is_empty()).then_some(path)
    }
}

/// A typed share ratio ("2", "1.5", "0,75") in hundredths, at least 0.01;
/// None when it isn't a number.
pub(crate) fn ratio_hundredths(text: &str) -> Option<u32> {
    let value: f64 = text.trim().replace(',', ".").parse().ok()?;
    (value.is_finite() && value > 0.0)
        .then(|| ((value * 100.0).round() as u32).clamp(1, 1_000_000))
}

/// An error message cut to what a row can show.
pub(crate) fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// Where a status sits in a list sorted by status: what needs attention first.
pub(crate) fn rank(status: Status) -> u8 {
    match status {
        Status::Running | Status::Connecting => 0,
        Status::Queued => 1,
        Status::Paused => 2,
        Status::Failed => 3,
        Status::Done => 4,
    }
}

/// Hands a file to the system: opened, or shown in its folder.
/// Serialize a browser answer to the one JSON line its helper expects.
pub(crate) fn json_line<T: serde::Serialize>(answer: &T) -> String {
    serde_json::to_string(answer).unwrap_or_else(|_| "{}".into())
}

/// Opens an address in the system's browser (the start check's Help page).
pub(crate) fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let _ = crate::windows_shell::open_target(std::ffi::OsStr::new(url));
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

pub(crate) fn open_with(path: &std::path::Path, reveal: bool) {
    #[cfg(windows)]
    {
        let result = if reveal {
            crate::windows_shell::reveal_in_explorer(path)
        } else {
            crate::windows_shell::open_target(path.as_os_str())
        };
        if let Err(why) = result {
            eprintln!("could not open {}: {why}", path.display());
        }
        return;
    }
    #[cfg(not(windows))]
    {
        let mut command = std::process::Command::new("open");
        if reveal {
            command.arg("-R");
        }
        if let Err(why) = command.arg(path).spawn() {
            eprintln!("could not open {}: {why}", path.display());
        }
    }
}

/// Open `path` with the program the desktop associates with its type,
/// reporting why when it can't be started (#2541, #3124).
pub(crate) fn open_file(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(windows)]
    return crate::windows_shell::open_target(path.as_os_str());
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(not(windows))]
    command.arg(path).spawn().map(|_| ())
}

/// The hidden folder beside a download where Preview's links live (#3124).
const PREVIEW_DIR: &str = ".mdm-preview";

/// A second name for the growing part file under the finished file's own
/// name: `<folder>/.mdm-preview/<name>` (#3124). The player shows the real
/// name and finds a player by the extension.
pub(crate) fn preview_link(
    part: &std::path::Path,
    file: &std::path::Path,
) -> std::io::Result<std::path::PathBuf> {
    let dir = file
        .parent()
        .ok_or_else(|| std::io::Error::other("no folder"))?
        .join(PREVIEW_DIR);
    std::fs::create_dir_all(&dir)?;
    let name = file
        .file_name()
        .ok_or_else(|| std::io::Error::other("no file name"))?;
    let link = dir.join(name);
    let _ = std::fs::remove_file(&link);
    std::fs::hard_link(part, &link)?;
    Ok(link)
}

/// Remove Preview's link for `file`, and its folder once empty (#3124).
pub(crate) fn clear_preview(file: &std::path::Path) {
    let Some(link) = file.parent().map(|dir| dir.join(PREVIEW_DIR).join(file.file_name().unwrap_or_default())) else {
        return;
    };
    let _ = std::fs::remove_file(&link);
    if let Some(dir) = link.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

/// The AppleScript upstream falls back to when macOS has no `trash` tool: the
/// Finder moves the file as a person would. Paths are quoted the way
/// `unix::to_trash` quotes them, so a name with a quote stays one file.
#[cfg(not(windows))]
pub(crate) fn finder_delete(path: &std::path::Path) -> String {
    let quoted = path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("tell application \"Finder\" to delete POSIX file \"{quoted}\"")
}

/// Deletes a file (or a download's folder) for good, never sending it to the
/// bin (#2661): Options → General → "Delete files for good".
pub(crate) fn delete_for_good(path: &std::path::Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Puts a file in the system's Trash, as upstream does: `trash` then the Finder
/// on macOS, `gio trash` then `trash-put` on Linux, the Recycle Bin on Windows
/// (SHFileOperationW). Where there is no system tool at all, move it into
/// `~/.Trash` ourselves — numbering past a name the Trash already holds, and
/// copying off another volume — so the file is still restorable. Upstream
/// keeps a file when every system tool refuses it, so a refusal here is an
/// error rather than a silent delete.
pub(crate) fn trash(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        crate::windows_shell::trash(path)
    }
    #[cfg(not(windows))]
    {
        let run = |command: &mut std::process::Command| -> bool {
            command
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        let moved = if cfg!(target_os = "macos") {
            run(std::process::Command::new("trash").arg(path))
                || run(
                    std::process::Command::new("osascript")
                        .arg("-e")
                        .arg(finder_delete(path)),
                )
        } else if cfg!(target_os = "linux") {
            run(std::process::Command::new("gio")
                .arg("trash")
                .arg("--")
                .arg(path))
                || run(std::process::Command::new("trash-put").arg("--").arg(path))
        } else {
            false
        };
        if moved {
            return Ok(());
        }
        if cfg!(target_os = "macos") || cfg!(target_os = "linux") {
            return Err(std::io::Error::other("the system Trash refused the file"));
        }
        trash_by_rename(path)
    }
}

/// The last resort on a platform without a system Trash tool.
#[cfg(not(windows))]
fn trash_by_rename(path: &std::path::Path) -> std::io::Result<()> {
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

/// The text on the clipboard, if it can be read.
pub(crate) fn read_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// Does this look like something the engine can fetch?
pub(crate) fn looks_like_link(text: &str) -> bool {
    let text = text.trim();
    ["http://", "https://", "ftp://", "ftps://", "ftpes://", "magnet:"]
        .iter()
        .any(|scheme| text.starts_with(scheme))
}

/// Whether a link is worth asking the video engine about: the same rule as
/// upstream's Add URL (`mdm_tools::pages::is_video_page`) — a video site's
/// page or an HLS/DASH playlist. A link such as `https://site/download`,
/// whose last segment has no extension yet is not necessarily a video, goes
/// through the normal download path where the response names the file.
pub(crate) fn looks_like_video(url: &str) -> bool {
    mdm_core::address::parse_address(url)
        .is_ok_and(|url| mdm_tools::pages::is_video_page(&url))
}

/// A file stem safe to use as a name on disk, by the engine's own rule
/// (`mdm_engine::naming::sanitize`: invalid characters, format characters,
/// length, trailing dots/spaces and Windows reserved names).
pub(crate) fn safe_stem(title: &str) -> String {
    if title.trim().is_empty() {
        return "video".into();
    }
    let cleaned = mdm_engine::naming::sanitize(title);
    if cleaned.trim().is_empty() {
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
    let media = |ext: &str| {
        mdm_engine::naming::TYPES.iter().any(|(kind, e)| {
            e.eq_ignore_ascii_case(ext)
                && (kind.starts_with("video/")
                    || kind.starts_with("audio/")
                    || *kind == "application/ogg")
        })
    };
    let mut stem = safe_stem(name);
    loop {
        let Some((head, ext)) = stem.rsplit_once('.') else {
            break;
        };
        if head.is_empty() || !media(ext) {
            break;
        }
        stem = head.to_string();
    }
    stem
}

/// A short size label for one quality line.
pub(crate) fn quality_size(size: Option<u64>, approx: bool) -> String {
    match size {
        Some(bytes) => {
            let prefix = if approx { "~" } else { "" };
            format!("{}{}", prefix, mdm_core::bytes(bytes))
        }
        None => String::new(),
    }
}

/// The name a URL suggests, before the engine settles the real one: the
/// engine's own address naming (`mdm_engine::naming::file_name`), so a
/// percent-encoded name, a `?file=` parameter and a site's special link
/// shape (`/file/<key>/<name>/file`) are read the same way the download is.
pub(crate) fn file_hint(url: &str) -> String {
    mdm_core::address::parse_address(url)
        .map(|url| mdm_engine::naming::file_name(None, &url))
        .unwrap_or_else(|_| "download".to_string())
}

/// The host of a URL, for the detail panel's server line.
pub(crate) fn host_of(url: &str) -> String {
    mdm_ipc::capture::host_of(url)
}
