//! Settings as a portable text (#1891): Options → Export / Import settings
//! write them to a file or copy them as text, and read either back. One format
//! for both, readable JSON that survives a chat or a mail:
//!
//! ```json
//! { "mdm_settings": 1, "mdm_version": "0.6.0", "settings": { "max_connections": 16, ... } }
//! ```
//!
//! Never in it ([`LEFT_OUT`]): the passwords and sign-ins, the download list,
//! and what belongs to one computer (window places, system registrations).
//!
//! Reading is never applying: [`read`] takes the text apart, [`review`] works
//! out what would change, and the person applies the list or not. Settings
//! from a newer MDM are read as far as this one understands them; a value it
//! can't read is left as it is.

use std::path::Path;

use serde_json::{Map, Value};

use crate::settings::Settings;

/// The format written now: `"mdm_settings": 1`. A text with a higher number is
/// read as far as it goes.
pub const FORMAT: u64 = 1;
/// The key that says a text is MDM's settings, its format's number.
const TAG: &str = "mdm_settings";
/// The settings file's name when it is saved (Export).
pub const FILE_NAME: &str = "mdm-settings.json";
/// The largest settings file read: a real one is some kilobytes.
pub const MAX_BYTES: u64 = 1 << 20;

/// Why a setting is never exported or imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// A password, a sign-in, a token: never in a text.
    Secret,
    /// This computer's or this window's own: places, registrations.
    Machine,
}

/// The settings never exported or imported, by their key, and why.
pub const LEFT_OUT: &[(&str, Left)] = &[
    ("archive_passwords", Left::Secret),
    ("aria2_token", Left::Secret),
    ("site_logins", Left::Secret),
    ("debrid_accounts", Left::Secret),
    // The window as it was left on this computer's screen.
    ("window", Left::Machine),
    // Mini mode's window on this computer's screen (#3056).
    ("mini_mode", Left::Machine),
    ("mini_mode_rect", Left::Machine),
    ("mini_mode_on_top", Left::Machine),
    // The system's own registration of .torrent files and magnet links.
    ("torrent_associations", Left::Machine),
    // What this copy asked once: its start check's findings.
    ("start_checks_off", Left::Machine),
];

/// Keys whose names look like a secret's and aren't, and why.
pub const NOT_SECRET: &[(&str, &str)] = &[
    ("show_hide_hotkey", "a keyboard shortcut"),
    (
        "video_cookies",
        "the name of the browser yt-dlp reads cookies from",
    ),
    (
        "video_cookies_profile",
        "that browser's profile name or folder",
    ),
    (
        "video_cookies_file",
        "the place of a cookie file, never its cookies",
    ),
];

/// Whether a key's name looks like it holds a secret.
pub fn secret_like(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    [
        "pass",
        "secret",
        "token",
        "credential",
        "cookie",
        "login",
        "auth",
        "key",
        "session",
    ]
    .iter()
    .any(|w| k.contains(w))
}

fn left_out(key: &str) -> bool {
    LEFT_OUT.iter().any(|(k, _)| *k == key)
}

/// A key that goes into a text and comes out of one: none left out, and an
/// unknown key only when its name doesn't look like a secret's.
fn carried(key: &str, known: bool) -> bool {
    !left_out(key) && (known || !secret_like(key) || NOT_SECRET.iter().any(|(k, _)| *k == key))
}

/// The settings' keys this version knows (every field, by its name in the file).
fn known_keys() -> std::collections::HashSet<String> {
    serde_json::to_value(Settings::default())
        .ok()
        .and_then(|v| v.as_object().map(|o| o.keys().cloned().collect()))
        .unwrap_or_default()
}

/// What a site rule's request header named so may hold: a sign-in.
fn secret_header(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "cookie" || n == "authorization" || n == "proxy-authorization" || secret_like(&n)
}

/// The settings' object as it may be carried: the keys left out gone, the
/// proxy's password gone, site rules without their secret headers. Both ways:
/// what is written, and what is read (a hand-edited text that holds a password
/// never brings it in).
fn carried_object(mut o: Map<String, Value>, known: &std::collections::HashSet<String>) -> Map<String, Value> {
    o.retain(|k, _| carried(k, known.contains(k)));
    if let Some(Value::Object(proxy)) = o.get_mut("proxy") {
        proxy.remove("password");
    }
    if let Some(Value::Array(rules)) = o.get_mut("site_rules") {
        for rule in rules.iter_mut().filter_map(Value::as_object_mut) {
            if let Some(Value::Array(headers)) = rule.get_mut("headers") {
                headers.retain(|h| {
                    !h.get(0)
                        .and_then(Value::as_str)
                        .is_some_and(secret_header)
                });
            }
            rule.remove("proxy_pass");
        }
    }
    o
}

/// `s` with every secret emptied before it is serialized for an export.
fn without_secrets(s: &Settings) -> Settings {
    let mut s = s.clone();
    s.archive_passwords.clear();
    s.aria2_token.clear();
    s.site_logins.clear();
    s.debrid_accounts.clear();
    s.proxy.password.clear();
    for rule in &mut s.site_rules {
        rule.proxy_pass.clear();
    }
    s
}

/// The settings as an export carries them (the object under `"settings"`).
pub fn exported_object(s: &Settings) -> Map<String, Value> {
    let known = known_keys();
    let object = serde_json::to_value(without_secrets(s))
        .ok()
        .and_then(|v| match v {
            Value::Object(o) => Some(o),
            _ => None,
        })
        .unwrap_or_default();
    carried_object(object, &known)
}

/// The settings as the text Export writes and Copy as text copies.
pub fn export(s: &Settings) -> String {
    let mut top = Map::new();
    top.insert(TAG.into(), Value::from(FORMAT));
    top.insert("mdm_version".into(), Value::from(env!("CARGO_PKG_VERSION")));
    top.insert("settings".into(), Value::Object(exported_object(s)));
    let mut text = serde_json::to_string_pretty(&Value::Object(top)).unwrap_or_default();
    text.push('\n');
    text
}

/// A text that was read as MDM's settings ([`read`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    /// Its format's number.
    pub format: u64,
    /// The MDM that wrote it, as it says.
    pub version: Option<String>,
    /// Its settings, by key (those left out already gone).
    pub values: Map<String, Value>,
}

impl Incoming {
    /// Whether a newer MDM wrote it: a newer format, or a newer version.
    pub fn newer(&self) -> bool {
        self.format > FORMAT
            || self
                .version
                .as_deref()
                .is_some_and(|v| newer_version(v, env!("CARGO_PKG_VERSION")))
    }
}

/// Whether version `a` (`0.6.1`, `0.7.0-beta.2`) is newer than `b`, by its numbers.
pub fn newer_version(a: &str, b: &str) -> bool {
    let numbers = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    numbers(a) > numbers(b)
}

/// Why a text isn't read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Nothing in it.
    Empty,
    /// Something else than MDM's settings.
    NotSettings,
    /// More than a settings file could be ([`MAX_BYTES`]).
    TooLarge,
}

impl Refused {
    /// What to tell the person.
    pub fn text(self) -> &'static str {
        match self {
            Refused::Empty => crate::i18n::t("There is nothing to import: the text is empty."),
            Refused::NotSettings => crate::i18n::t(
                "This isn't Mister Download Manager settings. Copy them with Copy as text, or save them with Export to a file, in the other MDM.",
            ),
            Refused::TooLarge => {
                crate::i18n::t("This is too large to be Mister Download Manager settings.")
            }
        }
    }
}

/// `text` read as MDM's settings: the whole text, or the one object in it
/// (pasted from a chat or a mail with words around it, or in a code block).
pub fn read(text: &str) -> Result<Incoming, Refused> {
    if text.len() as u64 > MAX_BYTES {
        return Err(Refused::TooLarge);
    }
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(Refused::Empty);
    }
    let value: Value = serde_json::from_str(text)
        .or_else(|_| {
            let (from, to) = (text.find('{'), text.rfind('}'));
            match (from, to) {
                (Some(a), Some(b)) if a < b => serde_json::from_str(&text[a..=b]),
                _ => serde_json::from_str(""),
            }
        })
        .map_err(|_| Refused::NotSettings)?;
    let top = value.as_object().ok_or(Refused::NotSettings)?;
    let format = top
        .get(TAG)
        .and_then(Value::as_u64)
        .filter(|f| *f >= 1)
        .ok_or(Refused::NotSettings)?;
    let settings = top
        .get("settings")
        .and_then(Value::as_object)
        .ok_or(Refused::NotSettings)?;
    let known = known_keys();
    Ok(Incoming {
        format,
        version: top
            .get("mdm_version")
            .and_then(Value::as_str)
            .map(str::to_owned),
        values: carried_object(settings.clone(), &known),
    })
}

/// One setting the import would change, as the review lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The setting's key in the file.
    pub key: String,
    /// Its name as the review shows it.
    pub label: String,
    /// What it is here now, in words.
    pub before: String,
    /// What it would become, in words.
    pub after: String,
    /// Its new value can't be read by this version: it stays as it is.
    pub unreadable: bool,
}

/// What an import would change, beside the current settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// Whether a newer MDM wrote the settings.
    pub newer: bool,
    /// The settings that would change, sorted by their key.
    pub changes: Vec<Change>,
}

impl Review {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// Deep-merges `incoming` into `current` (objects field by field, values
/// replaced): a missing field of an incoming record (the proxy's password)
/// keeps the value this computer has.
fn merge_into(current: &mut Value, incoming: &Value) {
    match (current, incoming) {
        (Value::Object(cur), Value::Object(new)) => {
            for (k, v) in new {
                match cur.get_mut(k) {
                    Some(slot) => merge_into(slot, v),
                    None => {
                        cur.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (cur, new) => *cur = new.clone(),
    }
}

/// Applies one settings key from an incoming text onto `current`, keeping
/// everything the text doesn't carry (secrets, machine keys). `None` when this
/// version can't read the new value.
pub fn apply_one(current: &Settings, key: &str, value: &Value) -> Option<Settings> {
    let mut merged = serde_json::to_value(current).ok()?;
    let object = merged.as_object_mut()?;
    match object.get_mut(key) {
        Some(slot) => merge_into(slot, value),
        None => {
            object.insert(key.to_owned(), value.clone());
        }
    }
    serde_json::from_value::<Settings>(merged).ok()
}

/// Works out what `incoming` would change beside `current`: each setting
/// whose carried value differs, its value now and the new one.
pub fn review(current: &Settings, incoming: &Incoming) -> Review {
    let now = exported_object(current);
    let mut changes = Vec::new();
    for (key, value) in &incoming.values {
        let Some(old) = now.get(key) else {
            continue;
        };
        if old == value {
            continue;
        }
        let label = label(key).to_owned();
        let before = words(old);
        let after = words(value);
        let unreadable = apply_one(current, key, value).is_none();
        changes.push(Change {
            key: key.clone(),
            label,
            before,
            after,
            unreadable,
        });
    }
    changes.sort_by(|a, b| a.key.cmp(&b.key));
    Review {
        newer: incoming.newer(),
        changes,
    }
}

/// Applies the settings behind `changes` (those ticked) onto `current`.
/// Returns the new settings and how many settings changed.
pub fn apply(
    current: &Settings,
    incoming: &Incoming,
    changes: &[Change],
    ticked: &[bool],
) -> (Settings, usize) {
    let mut out = current.clone();
    let mut count = 0;
    for (change, on) in changes.iter().zip(ticked) {
        if !on || change.unreadable {
            continue;
        }
        let Some(value) = incoming.values.get(&change.key) else {
            continue;
        };
        if let Some(next) = apply_one(&out, &change.key, value) {
            out = next;
            count += 1;
        }
    }
    (out, count)
}

/// A setting's name in the review: Options' own wording where it has one,
/// else a plain name made from its key.
fn label(key: &str) -> &'static str {
    match key {
        "save_to" => "Default download directory",
        "max_connections" => "Maximum number of connections",
        "max_active" => "Maximum number of downloads at the same time",
        "speed_limit" => "Speed limit",
        "speed_bits" => "Show speeds in bits per second",
        "show_duration" => "Show time taken in the list",
        "show_avg_speed" => "Show average speed",
        "show_progress" => "Show download progress",
        "hold_popups" => "Hold pop-ups while full-screen",
        "only_add_to_queue" => "Add downloads to the queue pane",
        "start_immediately" => "Start downloading immediately while displaying Download File Info",
        "ignore_mtime" => "Ignore the server's last-modified time",
        "retry_failed" => "Retry failed downloads automatically",
        "exit_when_all_done" => "Exit MDM when all downloads finish",
        "duplicate_action" => "When a download is already in the list",
        "user_agent" => "User-Agent for manually added downloads",
        "sounds" => "Sounds",
        "auto_extract" => "Extract archives automatically",
        "keep_archive" => "Keep the archive after extracting",
        "extract_subfolder" => "Extract into a folder named after the archive",
        "test_archives" => "Test archives after downloading",
        "seven_zip_path" => "7-Zip program",
        "schedule" => "Scheduler",
        "rules" => "Category folder rules",
        "custom_categories" => "Custom categories",
        "builtin_categories" => "Built-in category changes",
        "site_rules" => "Site rules",
        "excluded_sites" => "Sites not downloaded automatically",
        "auto_types" => "File types downloaded automatically",
        "excluded_addresses" => "Addresses not downloaded automatically",
        "one_folder" => "Save every download in General's folder",
        "change_folder_on_last" => "Remember the last folder chosen for a category",
        "set_creation_date" => "Set the file's creation date",
        "mark_downloads" => "Mark downloaded files",
        "proxy" => "Proxy / Socks",
        "automation_api" => "Local automation API",
        "remote_on" => "Remote control",
        "remote_port" => "Remote control port",
        "remote_listen" => "Remote control listen address",
        "confirm_delete" => "Ask before deleting downloads",
        "delete_for_good" => "Delete files for good instead of moving them to the Trash",
        "launch_on_startup" => "Launch Mister Download Manager on startup",
        "stats_record" => "Keep download statistics",
        "video_chapters" => "Download video chapters",
        "video_split_chapters" => "Split the video at chapter marks",
        "video_container" => "Video file format",
        "playlist_name_template" => "Playlist file names",
        "video_subs" => "Subtitles",
        "video_cookies" => "Cookies for video sites",
        "video_cookies_profile" => "Browser profile for video sites' cookies",
        "video_cookies_file" => "Cookie file for video sites",
        "torrent_extra_trackers" => "Custom trackers",
        "torrent_banned" => "Banned peers",
        "torrent_stop_seeds_on" => "Stop once enough other seeds share it",
        "torrent_stop_seeds" => "Other seeds",
        "torrent_watch_dir" => "Watched folder for .torrent files",
        "torrent_watch_quiet" => "Add .torrent files from the watched folder without asking",
        "torrent_keep_sharing" => "Keep sharing torrents after they finish",
        "torrent_share_asked" => "Keep sharing was asked and answered",
        "torrent_upload_auto" => "Use at most half of my upload speed",
        "torrent_upload_measured" => "Measured upload speeds",
        "torrent_metered_pause" => "Pause sharing on metered connections",
        "torrent_incoming" => "Accept incoming connections",
        "torrent_create_folder" => "Create a folder for this torrent",
        "torrent_no_magnets" => "Leave magnet links to another program",
        "torrent_excluded" => "Excluded file names",
        "torrent_upnp" => "Map the port on the router (UPnP)",
        "torrent_port" => "Listening port",
        "torrent_utp" => "Connect over uTP too (UDP)",
        "torrent_dht" => "Find peers through the DHT",
        "torrent_lsd" => "Find peers on the local network",
        "torrent_stop_idle" => "Stop the torrent engine when no torrent is running",
        "torrent_blocklist" => "Blocklist address",
        "torrent_proxy" => "Torrents use the SOCKS5 proxy",
        "torrent_encryption" => "Encryption",
        "torrent_stop_ratio_on" => "Stop sharing at a share ratio of",
        "torrent_stop_ratio" => "Share ratio limit",
        "torrent_stop_minutes_on" => "Stop sharing after sharing for",
        "torrent_stop_minutes" => "Sharing minutes limit",
        "torrent_upload_on" => "Limit uploading for all torrents to",
        "torrent_upload_kb" => "Upload limit (KBytes/sec)",
        "keep_private_downloads" => "Keep private-window downloads in the list",
        "close_to_tray" => "Keep running when closing the window",
        "tray_panel" => "Show downloads when the notification area icon is clicked",
        "minimize_to_tray" => "Minimize to the notification area",
        "clipboard_autostart" => "Offer to download links copied to the clipboard",
        "advanced_integration" => "Advanced browser integration",
        "browsers" => "Browsers to capture downloads from",
        "show_start_dialog" => "Show the start download dialog",
        "video_panel" => "Download panels in browsers",
        "video_panel_sites" => "Sites without the download button",
        "capture_opened" => "Also take files the browser would open",
        "show_hide_hotkey" => "Shortcut to show or hide window",
        "lang" => "Language",
        "debrid_on" => "Debrid accounts",
        _ => "Setting",
    }
}

/// A setting's value in words: On/Off, a text as it is, empty, or a short
/// list of its values.
fn words(value: &Value) -> String {
    match value {
        Value::Bool(true) => crate::i18n::t("On").to_owned(),
        Value::Bool(false) => crate::i18n::t("Off").to_owned(),
        Value::String(s) if s.is_empty() => crate::i18n::t("(empty)").to_owned(),
        Value::String(s) => s.clone(),
        Value::Null => crate::i18n::t("(empty)").to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Array(list) if list.is_empty() => crate::i18n::t("(empty)").to_owned(),
        other => {
            let text = serde_json::to_string(other).unwrap_or_default();
            if text.chars().count() > 120 {
                let cut: String = text.chars().take(119).collect();
                format!("{cut}…")
            } else {
                text
            }
        }
    }
}

/// The settings file at `path`, as text: no more than a settings file could
/// be and one byte, so a larger file is said to be too large ([`read`])
/// rather than not settings.
pub fn read_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_leaves_secrets_and_machine_settings_out() {
        let mut s = Settings::default();
        s.proxy.password = "hunter2".into();
        s.archive_passwords = "zip-pass".into();
        s.aria2_token = "0123456789abcdef".into();
        s.window = Some((10.0, 20.0, 900.0, 600.0));
        let text = export(&s);
        assert!(!text.contains("hunter2"));
        assert!(!text.contains("zip-pass"));
        assert!(!text.contains("0123456789abcdef"));
        assert!(!text.contains("\"window\""));
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v[TAG], serde_json::json!(FORMAT));
        assert!(v["settings"]["proxy"].get("password").is_none());
        // Read back: the same settings are already the same here.
        let incoming = read(&text).unwrap();
        assert!(!incoming.newer());
        assert!(review(&s, &incoming).is_empty());
    }

    #[test]
    fn a_secret_like_setting_is_left_out_or_listed_as_not_secret() {
        let keys: Vec<String> = exported_object(&Settings::default())
            .keys()
            .cloned()
            .collect();
        let known = known_keys();
        let leaked: Vec<&String> = keys
            .iter()
            .filter(|k| secret_like(k))
            .filter(|k| {
                carried(k, known.contains(*k))
                    && !NOT_SECRET.iter().any(|(n, _)| *n == k.as_str())
            })
            .collect();
        assert!(leaked.is_empty(), "secret-like settings exported: {leaked:?}");
    }

    #[test]
    fn reading_refuses_what_is_not_settings() {
        assert_eq!(read("   "), Err(Refused::Empty));
        assert_eq!(read("hello"), Err(Refused::NotSettings));
        assert_eq!(read("{\"settings\":{}}"), Err(Refused::NotSettings));
        assert_eq!(read("{\"mdm_settings\":0,\"settings\":{}}"), Err(Refused::NotSettings));
        let big = "x".repeat((MAX_BYTES as usize) + 1);
        assert_eq!(read(&big), Err(Refused::TooLarge));
        // Settings surrounded by words (pasted from a mail) are still read.
        let text = format!("Here you go:\n{}\nthanks", export(&Settings::default()));
        assert!(read(&text).is_ok());
    }

    #[test]
    fn review_lists_what_would_change_and_apply_takes_the_ticked_ones() {
        let mut a = Settings::default();
        a.max_connections = 16;
        a.speed_limit = 0;
        let mut b = Settings::default();
        b.max_connections = 4;
        b.speed_limit = 5000;
        let incoming = read(&export(&b)).unwrap();
        let listed = review(&a, &incoming);
        let keys: Vec<&str> = listed.changes.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["max_connections", "speed_limit"]);
        assert_eq!(listed.changes[0].before, "16");
        assert_eq!(listed.changes[0].after, "4");
        // Only the ticked one changes.
        let (out, count) = apply(&a, &incoming, &listed.changes, &[false, true]);
        assert_eq!(count, 1);
        assert_eq!(out.max_connections, 16);
        assert_eq!(out.speed_limit, 5000);
        // The one left unticked still differs; ticking it clears the list.
        let left = review(&out, &incoming);
        assert_eq!(left.changes.len(), 1);
        assert_eq!(left.changes[0].key, "max_connections");
        let (out, count) = apply(&out, &incoming, &left.changes, &[true]);
        assert_eq!(count, 1);
        assert!(review(&out, &incoming).is_empty());
    }

    #[test]
    fn a_value_this_version_cannot_read_is_left_as_it_is() {
        let a = Settings::default();
        let incoming = Incoming {
            format: FORMAT,
            version: Some("9.0.0".into()),
            values: Map::from_iter([
                ("max_connections".to_owned(), serde_json::json!("lots")),
                ("speed_limit".to_owned(), serde_json::json!(1234)),
            ]),
        };
        let listed = review(&a, &incoming);
        assert!(listed.newer);
        let bad = listed.changes.iter().find(|c| c.key == "max_connections").unwrap();
        assert!(bad.unreadable);
        let (out, count) = apply(&a, &incoming, &listed.changes, &[true, true]);
        assert_eq!(count, 1);
        assert_eq!(out.max_connections, a.max_connections);
        assert_eq!(out.speed_limit, 1234);
    }

    #[test]
    fn passwords_never_come_in_from_a_hand_edited_text() {
        let a = Settings::default();
        let text = r#"{"mdm_settings":1,"settings":{
            "proxy":{"mode":"Manual","url":"http://x:1","user":"me","password":"evil","http":true,"https":true,"script":""},
            "archive_passwords":"evil",
            "site_rules":[{"site":"a.com","connections":2,"user_agent":"","browser_like":false,
                "headers":[["Cookie","sid=1"],["X-Test","ok"]]}]
        }}"#;
        let incoming = read(text).unwrap();
        assert!(!incoming.values.contains_key("archive_passwords"));
        let proxy = incoming.values.get("proxy").unwrap();
        assert!(proxy.get("password").is_none());
        let (out, _) = apply(&a, &incoming, &review(&a, &incoming).changes, &vec![true; review(&a, &incoming).changes.len()]);
        assert!(out.proxy.password.is_empty());
        assert!(out.archive_passwords.is_empty());
        let rule = &out.site_rules[0];
        assert_eq!(rule.headers, vec![("X-Test".to_owned(), "ok".to_owned())]);
    }
}
