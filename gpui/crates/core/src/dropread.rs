//! What was dropped on the window, looked at beside it (#2684, #2716).
//!
//! A dropped internet shortcut (a Windows `.url`, a Linux desktop's
//! `.desktop` link) is a file to read, and a dropped list of addresses
//! (`.txt`, `.ef2`, `.htm`, `.csv`) a file to look for: both are file calls,
//! which the window's thread never makes. A shortcut on a network share that
//! doesn't answer, or on a drive waking up, would hold the window for as
//! long; the window looks the drop over on a thread of its own and takes
//! what was found on a later frame.

use std::path::Path;

/// The most of a shortcut file read: Explorer's own `.url` files and a
/// desktop's `.desktop` links are a few lines, so a file grown past this is
/// not one.
pub const SHORTCUT_LIMIT: u64 = 64 * 1024;

/// A dropped file read as an internet shortcut: a Windows Internet Shortcut
/// (`.url`, from the desktop or Favorites) or a Linux desktop's link
/// (`.desktop` with `Type=Link`, from GNOME's or KDE's desktop and file
/// managers), on every system.
#[derive(Debug, PartialEq, Eq)]
pub enum Shortcut {
    /// Not a shortcut (another file, one that can't be read, a `.desktop`
    /// that starts a program): it goes on as any dropped file.
    NotOne,
    /// The address it points to, one MDM downloads: it goes the way a
    /// dropped link goes.
    Address(String),
    /// A shortcut MDM doesn't follow, and why, for the user.
    Refused(String),
}

/// Which kind of shortcut a dropped file is, by its name.
#[derive(Clone, Copy)]
enum ShortcutKind {
    /// `.url`: Windows' Internet Shortcut.
    Windows,
    /// `.desktop`: a Linux desktop entry, a link when its `Type` is `Link`.
    Desktop,
}

/// Reads `s`, a dropped path, as an internet shortcut ([`Shortcut`]). The
/// file is untrusted: only its first [`SHORTCUT_LIMIT`] bytes are read, only
/// its address line is looked at (`URL=` in `[InternetShortcut]`, or in a
/// `.desktop` link's `[Desktop Entry]`), and only an address MDM downloads is
/// taken (http, https, ftp, a magnet link); nothing in it is run or opened.
/// A file call: on a thread beside the window only.
pub fn read_shortcut(s: &str) -> Shortcut {
    use std::io::Read as _;
    let path = Path::new(s.trim().trim_matches('"'));
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let kind = match ext.as_deref() {
        Some("url") => ShortcutKind::Windows,
        Some("desktop") => ShortcutKind::Desktop,
        _ => return Shortcut::NotOne,
    };
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(SHORTCUT_LIMIT + 1).read_to_end(&mut bytes));
    if read.is_err() {
        return Shortcut::NotOne;
    }
    let name = path
        .file_name()
        .map_or_else(|| s.to_owned(), |n| n.to_string_lossy().into_owned());
    let refused = |template: &str| {
        Shortcut::Refused(crate::i18n::fmt(
            template,
            &[("item", &crate::i18n::isolate(&name))],
        ))
    };
    if bytes.len() as u64 > SHORTCUT_LIMIT {
        return refused(crate::i18n::t(
            "Not added: {item} is too large to be an internet shortcut.",
        ));
    }
    let text = crate::transfer::list_text(&bytes);
    let url = match kind {
        ShortcutKind::Windows => shortcut_key(&text, "InternetShortcut"),
        ShortcutKind::Desktop => {
            // A .desktop file is a link only with Type=Link; others start a
            // program.
            if !shortcut_key_named(&text, "Desktop Entry", "Type")
                .is_some_and(|t| t.eq_ignore_ascii_case("Link"))
            {
                return Shortcut::NotOne;
            }
            shortcut_key(&text, "Desktop Entry")
        }
    };
    let Some(url) = url else {
        return refused(crate::i18n::t(
            "Not added: the shortcut {item} has no address in it.",
        ));
    };
    // Only an address MDM downloads (http, https, ftp, a magnet link).
    // Anything else (a `file://` link, `javascript:`, a path on this
    // computer) is refused, saying why: a shortcut never stands in for a local
    // file nobody dropped, nor for a script.
    let parsed = url::Url::parse(&url);
    if parsed.as_ref().is_ok_and(mdm_engine::supported)
        || mdm_torrent::Source::magnet(&url).is_some()
    {
        return Shortcut::Address(url);
    }
    match parsed {
        // `C:\x` reads as an address whose scheme is the drive letter: a
        // path, below.
        Ok(u) if u.scheme().len() > 1 => Shortcut::Refused(crate::i18n::fmt(
            crate::i18n::t(
                "Not added: the shortcut {item} points to a {scheme} address. MDM downloads only http, https, ftp and magnet links.",
            ),
            &[
                ("item", &crate::i18n::isolate(&name)),
                ("scheme", &crate::i18n::isolate(&format!("{}:", u.scheme()))),
            ],
        )),
        _ => refused(crate::i18n::t(
            "Not added: the shortcut {item} doesn't point to a web address. MDM downloads only http, https, ftp and magnet links.",
        )),
    }
}

/// What one drop was found to hold, in the order dropped.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The lists of addresses dropped (files to import).
    pub lists: Vec<String>,
    /// Everything else that goes on: addresses, magnet links and files as
    /// dropped, a shortcut's address in its place.
    pub items: Vec<String>,
    /// The shortcuts not followed, each with why, for the user.
    pub refused: Vec<String>,
}

/// What was dropped, looked at on a thread beside the window: a shortcut
/// dragged off the desktop or out of Favorites names its address inside, and
/// goes on as if that address itself had been dropped; one pointing
/// elsewhere (a file on this computer, a script) is refused, and the notice
/// says why. A list of addresses (`.txt`, `.ef2`, `.htm`, `.csv`) is a file
/// there, to import.
pub fn look_at_drop(dropped: Vec<String>) -> Found {
    let mut found = Found::default();
    for s in dropped {
        let s = match read_shortcut(&s) {
            Shortcut::NotOne => s,
            Shortcut::Address(url) => url,
            Shortcut::Refused(why) => {
                found.refused.push(why);
                continue;
            }
        };
        let p = Path::new(&s);
        let list = p.extension().is_some_and(|e| {
            ["txt", "ef2", "htm", "html", "csv"]
                .contains(&e.to_string_lossy().to_ascii_lowercase().as_str())
        }) && p.is_file();
        if list {
            found.lists.push(s);
        } else {
            found.items.push(s);
        }
    }
    found
}

/// The `URL` key of a shortcut's text in its section `section`
/// (`InternetShortcut` for a `.url`, `Desktop Entry` for a `.desktop` link),
/// trimmed; `None` when the section or the key isn't there or is empty. KDE
/// writes a link's address as `URL[$e]` (`$e`: expand variables), read as the
/// same key; nothing is expanded.
fn shortcut_key(text: &str, section: &str) -> Option<String> {
    shortcut_key_named(text, section, "URL")
        .or_else(|| shortcut_key_named(text, section, "URL[$e]"))
}

/// The first non-empty value of `key` in section `section` of an INI-like
/// text (a `.url` or a `.desktop` file), trimmed. Sections and keys are taken
/// without case, as Windows reads them; no other key is looked at.
fn shortcut_key_named(text: &str, section: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.trim();
        } else if current.eq_ignore_ascii_case(section)
            && let Some((k, value)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-drop-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn windows_and_desktop_shortcuts_name_their_address() {
        let dir = temp_dir("shortcut");
        let url = dir.join("link.url");
        std::fs::write(
            &url,
            "[InternetShortcut]\r\nURL=https://example.org/file.zip\r\nIconIndex=0\r\n",
        )
        .unwrap();
        assert_eq!(
            read_shortcut(url.to_str().unwrap()),
            Shortcut::Address("https://example.org/file.zip".into())
        );

        let link = dir.join("link.desktop");
        std::fs::write(
            &link,
            "[Desktop Entry]\nType=Link\nName=Mirror\nURL[$e]=https://mirror.example.org/a.iso\n",
        )
        .unwrap();
        assert_eq!(
            read_shortcut(link.to_str().unwrap()),
            Shortcut::Address("https://mirror.example.org/a.iso".into())
        );

        let app = dir.join("app.desktop");
        std::fs::write(&app, "[Desktop Entry]\nType=Application\nName=App\nURL=https://x.org/\n").unwrap();
        assert_eq!(read_shortcut(app.to_str().unwrap()), Shortcut::NotOne);

        let magnet = dir.join("m.url");
        std::fs::write(&magnet, "[InternetShortcut]\nURL=magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01\n").unwrap();
        assert!(matches!(
            read_shortcut(magnet.to_str().unwrap()),
            Shortcut::Address(u) if u.starts_with("magnet:?")
        ));

        let other = dir.join("notes.txt");
        std::fs::write(&other, "https://x.org/file.zip\n").unwrap();
        assert_eq!(read_shortcut(other.to_str().unwrap()), Shortcut::NotOne);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shortcuts_without_a_downloadable_address_are_refused() {
        let dir = temp_dir("refused");
        let empty = dir.join("empty.url");
        std::fs::write(&empty, "[InternetShortcut]\nIconFile=x.ico\n").unwrap();
        let Shortcut::Refused(why) = read_shortcut(empty.to_str().unwrap()) else {
            panic!("an empty shortcut is refused");
        };
        assert!(why.contains("no address"), "{why}");

        let local = dir.join("local.url");
        std::fs::write(&local, "[InternetShortcut]\nURL=file:///Users/me/secret.zip\n").unwrap();
        let Shortcut::Refused(why) = read_shortcut(local.to_str().unwrap()) else {
            panic!("a file:// shortcut is refused");
        };
        assert!(why.contains("file:"), "{why}");
        assert!(why.contains("local.url"), "{why}");

        let script = dir.join("script.url");
        std::fs::write(&script, "[InternetShortcut]\nURL=javascript:alert(1)\n").unwrap();
        let Shortcut::Refused(why) = read_shortcut(script.to_str().unwrap()) else {
            panic!("a script shortcut is refused");
        };
        assert!(why.contains("javascript:"), "{why}");

        let big = dir.join("big.url");
        let mut bytes = b"[InternetShortcut]\nURL=https://x.org/a.zip\n".to_vec();
        bytes.resize(usize::try_from(SHORTCUT_LIMIT).unwrap() + 1, b'a');
        std::fs::write(&big, bytes).unwrap();
        let Shortcut::Refused(why) = read_shortcut(big.to_str().unwrap()) else {
            panic!("an oversized shortcut is refused");
        };
        assert!(why.contains("too large"), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drop_is_split_into_lists_items_and_refusals() {
        let dir = temp_dir("split");
        let list = dir.join("links.txt");
        std::fs::write(&list, "https://a.org/x.zip\n").unwrap();
        let url = dir.join("f.url");
        std::fs::write(&url, "[InternetShortcut]\nURL=https://example.org/a.zip\n").unwrap();
        let bad = dir.join("bad.url");
        std::fs::write(&bad, "[InternetShortcut]\nURL=file:///C:/x.zip\n").unwrap();
        let other = dir.join("photo.jpg");
        std::fs::write(&other, [1u8, 2, 3]).unwrap();
        let found = look_at_drop(vec![
            list.to_string_lossy().into_owned(),
            url.to_string_lossy().into_owned(),
            bad.to_string_lossy().into_owned(),
            other.to_string_lossy().into_owned(),
        ]);
        assert_eq!(found.lists, vec![list.to_string_lossy().into_owned()]);
        assert_eq!(
            found.items,
            vec![
                "https://example.org/a.zip".to_owned(),
                other.to_string_lossy().into_owned()
            ]
        );
        assert_eq!(found.refused.len(), 1);
        assert!(found.refused[0].contains("bad.url"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
