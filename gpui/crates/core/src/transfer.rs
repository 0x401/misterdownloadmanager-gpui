//! Tasks → Export / Import (#2913, D-021): the list's addresses to the
//! clipboard or a text file, and downloads from either. IDM's import finds
//! every web address in a file and shows them to check before they are added;
//! so does this program's. An `.ef2` file holds one block per download — `<`,
//! the address, `referer: …` / `cookie: …` / `User-Agent: …` lines, `>` — so
//! a list moves between IDM and MDM with its request context.

use std::collections::HashSet;

use base64::Engine as _;

use crate::task::Task;

/// A download read from a file or copied text: its address and what the
/// browser sent with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub url: String,
    /// A file name the list gave (#1963: an `.ef2` block's `filename:` line),
    /// sanitized to one file name with any folder parts stripped; `None` lets
    /// the URL/server name the download.
    pub name: Option<String>,
    pub referer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
}

/// The most Import reads from one file (64 MiB): a larger file is not a list
/// of addresses.
pub const IMPORT_LIMIT: u64 = 64 * 1024 * 1024;

/// What reading a list file found (#2913, #2684).
#[derive(Debug, PartialEq, Eq)]
pub enum ListRead {
    /// The downloads in it (none: no web address in it).
    Found(Vec<Imported>),
    /// Past [`IMPORT_LIMIT`]: its size, unread.
    TooBig(u64),
    /// It couldn't be read: why, in English (the system's words).
    Failed(String),
}

/// Read `path` as Import does: at most [`IMPORT_LIMIT`] bytes, its downloads
/// found. May wait (a sleeping disk, a network folder) and takes a moment on
/// a large file: never on the window's thread.
pub fn read_list(path: &std::path::Path) -> ListRead {
    read_list_within(path, IMPORT_LIMIT)
}

fn read_list_within(path: &std::path::Path, limit: u64) -> ListRead {
    use std::io::Read as _;
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => return ListRead::Failed(e.to_string()),
    };
    // Its size as the disk tells it, then never more than the limit read (a
    // file that grows meanwhile, or one whose size is not told, can't fill
    // the memory either).
    if let Ok(m) = file.metadata()
        && m.len() > limit
    {
        return ListRead::TooBig(m.len());
    }
    let mut bytes = Vec::new();
    if let Err(e) = file.take(limit + 1).read_to_end(&mut bytes) {
        return ListRead::Failed(e.to_string());
    }
    if bytes.len() as u64 > limit {
        return ListRead::TooBig(bytes.len() as u64);
    }
    ListRead::Found(import(&list_text(&bytes)))
}

/// Windows text editors and Windows PowerShell can save lists in UTF-16, and
/// Explorer a `.url` shortcut too. Only switch encodings when the file
/// declares its byte order, after enforcing the same limit on bytes read.
pub(crate) fn list_text(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    let (data, little_endian) = match bytes {
        [0xff, 0xfe, rest @ ..] => (rest, true),
        [0xfe, 0xff, rest @ ..] => (rest, false),
        _ => return String::from_utf8_lossy(bytes),
    };
    let read_unit = if little_endian {
        u16::from_le_bytes
    } else {
        u16::from_be_bytes
    };
    let pairs = data.chunks_exact(2).map(|c| read_unit([c[0], c[1]]));
    let mut text: String = char::decode_utf16(pairs)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if data.len() % 2 != 0 {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text.into()
}

/// One address per line, as Tasks → Export → To clipboard copies them.
pub fn export_text(tasks: &[Task]) -> String {
    let mut out = String::new();
    for task in tasks {
        if task.source.is_empty() {
            continue;
        }
        out.push_str(&task.source);
        out.push_str("\r\n");
    }
    out
}

/// IDM's export format.
pub fn export_ef2(tasks: &[Task]) -> String {
    let mut out = String::new();
    for task in tasks {
        if task.source.is_empty() {
            continue;
        }
        out.push_str("<\r\n");
        out.push_str(&task.source);
        out.push_str("\r\n");
        if let Some(r) = task.referer.as_deref().filter(|r| !r.is_empty()) {
            out.push_str(&format!("referer: {r}\r\n"));
        }
        if let Some(k) = task.cookies.as_deref().filter(|k| !k.is_empty()) {
            out.push_str(&format!("cookie: {k}\r\n"));
        }
        if let Some(u) = task.user_agent.as_deref().filter(|u| !u.is_empty()) {
            out.push_str(&format!("User-Agent: {u}\r\n"));
        }
        out.push_str(">\r\n");
    }
    out
}

/// Download links in the HTML flavor of a rich-text clipboard (a copied web
/// page or part of one): each `<a href>` / area / media source, in order, once.
/// Relative links without a `<base href>` are skipped because the source page
/// is unknown; absolute links (what browsers put on the clipboard) are kept.
pub fn html_links(html: &str) -> Vec<String> {
    let Ok(base) = url::Url::parse("https://clipboard.invalid/") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    mdm_engine::html::links(html, &base)
        .into_iter()
        .filter(|url| url.host_str() != Some("clipboard.invalid"))
        .map(String::from)
        .filter(|url| seen.insert(same_key(url)))
        .collect()
}

/// Links in a rich-text clipboard: its HTML source's links (where the visible
/// text is often not the address) and then any addresses plainly present in
/// its text, each once, in order.
pub fn import_rich(html: Option<&str>, text: &str) -> Vec<Imported> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if let Some(html) = html {
        for url in html_links(html) {
            if seen.insert(same_key(&url)) {
                out.push(Imported { url, ..Default::default() });
            }
        }
    }
    for link in import(text) {
        if seen.insert(same_key(&link.url)) {
            out.push(link);
        }
    }
    out
}

/// The downloads in a file or a copied text: `.ef2` blocks when it has them,
/// else every download address in the text ([`addresses`]), each once, in
/// order.
pub fn import(text: &str) -> Vec<Imported> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let blocks = ef2_blocks(text);
    if !blocks.is_empty() {
        return blocks;
    }
    let mut seen = HashSet::new();
    addresses(text)
        .into_iter()
        .filter(|u| seen.insert(same_key(u)))
        .map(|url| Imported {
            url,
            ..Default::default()
        })
        .collect()
}

fn ef2_blocks(text: &str) -> Vec<Imported> {
    let mut out = Vec::new();
    let mut cur: Option<Imported> = None;
    for line in text.lines().map(str::trim) {
        match line {
            "<" => cur = Some(Imported::default()),
            ">" => {
                let Some(mut d) = cur.take() else { continue };
                // A torrent's address is its magnet link (#3847).
                let magnet = magnet_link(&d.url);
                if magnet.is_some() || downloadable(&d.url) {
                    d.url = magnet.unwrap_or(d.url);
                    out.push(d);
                }
            }
            _ => {
                let Some(d) = cur.as_mut() else { continue };
                if d.url.is_empty() {
                    d.url = line.to_owned();
                } else if let Some((k, v)) = line.split_once(':') {
                    let v = v.trim().to_owned();
                    match k.trim().to_ascii_lowercase().as_str() {
                        "referer" => d.referer = Some(v),
                        "cookie" => d.cookies = Some(v),
                        "user-agent" => d.user_agent = Some(v),
                        "filename" => d.name = mdm_engine::naming::single_file_name(&v),
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

fn downloadable(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| mdm_engine::supported(&u))
}

/// Every download address in free text (a page saved as text, a list, a
/// mail, a forum post): http(s), ftp(s) and magnet links, one per line or
/// inside sentences, Markdown links (`[name](address)`), angle brackets
/// (`<address>`) or HTML (`href="address"`). What ends a sentence (`.`, `,`,
/// `!`…), a closing bracket the address didn't open and Markdown's `**` are
/// not part of the address; a pair of brackets inside it is
/// (`…/wiki/Name_(film)`). A `thunder://`, `flashget://` or `qqdl://` link
/// is the address wrapped in it ([`unwrapped`], #1782), so a link found
/// wrapped and plain is one download.
fn addresses(text: &str) -> Vec<String> {
    // ASCII lower case keeps every byte where it was.
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    // The next of each, found again only once passed: a long list without
    // magnet links (or with nothing but them) is read once, not once per
    // address (#805).
    let (mut web, mut magnet) = (Next::default(), Next::default());
    loop {
        let web = web.from(&lower, "://", at);
        let magnet = magnet.from(&lower, "magnet:?", at);
        let (pos, is_magnet) = match (web, magnet) {
            (Some(w), Some(m)) if m < w => (m, true),
            (Some(w), _) => (w, false),
            (None, Some(m)) => (m, true),
            (None, None) => break,
        };
        let start = if is_magnet {
            pos
        } else {
            scheme_start(&lower, pos)
        };
        let rest = &text[start..];
        let len = address_len(rest);
        let before = text[..start].chars().next_back();
        let cand = trim_address(&rest[..len], before);
        let found = if is_magnet {
            magnet_link(cand)
        } else {
            match unwrapped(cand) {
                Wrapped::No => web_address(cand),
                Wrapped::Address(inner) => Some(inner),
                Wrapped::Unsupported => None,
            }
        };
        out.extend(found);
        at = (start + len).max(pos + 3);
    }
    out
}

/// Where a text's next match of a needle is, kept between looks.
#[derive(Default)]
struct Next(Option<Option<usize>>);

impl Next {
    /// The first match at or after `at`: the one found last time while it
    /// isn't behind `at`.
    fn from(&mut self, text: &str, needle: &str, at: usize) -> Option<usize> {
        match self.0 {
            Some(None) => None,
            Some(Some(p)) if p >= at => Some(p),
            _ => {
                let p = text[at..].find(needle).map(|i| at + i);
                self.0 = Some(p);
                p
            }
        }
    }
}

/// Where the scheme before the "://" at `sep` starts: the letters right
/// before it, or only their end when it is a scheme MDM downloads glued to a
/// word (`Linkhttps://…`).
fn scheme_start(lower: &str, sep: usize) -> usize {
    let start = lower[..sep]
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_ascii_alphabetic())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let word = &lower[start..sep];
    ["https", "http", "ftpes", "ftps", "ftp"]
        .iter()
        .find(|s| word.len() > s.len() && word.ends_with(*s))
        .map_or(start, |s| sep - s.len())
}

/// How long the address at the start of `rest` is: up to a space, a quote, an
/// angle bracket, a closing bracket it didn't open, or a sign of punctuation
/// from another script (`，`, `」`).
fn address_len(rest: &str) -> usize {
    let (mut round, mut square) = (0u32, 0u32);
    for (i, c) in rest.char_indices() {
        match c {
            '(' => round += 1,
            '[' => square += 1,
            ')' if round == 0 => return i,
            ')' => round -= 1,
            ']' if square == 0 => return i,
            ']' => square -= 1,
            '\u{22}' | '\'' | '<' | '>' | '`' | '{' | '}' | '|' | '\\' | '^' => return i,
            '\u{200b}' | '\u{feff}' | '“' | '”' | '‘' | '’' | '«' | '»' | '‹' | '›' | '「'
            | '」' | '『' | '』' | '（' | '）' | '【' | '】' | '《' | '》' | '〈' | '〉' | '，'
            | '。' | '、' | '；' | '：' | '！' | '？' | '…' => return i,
            c if c.is_whitespace() || c.is_control() => return i,
            _ => {}
        }
    }
    rest.len()
}

/// The address without what ends the sentence round it (`.`, `,`, `:`, `!`,
/// `?`, `;`), nor the closing `**`, `__` or `~~` of the Markdown that opened
/// before it (`before`).
fn trim_address(cand: &str, before: Option<char>) -> &str {
    let mut cand = cand;
    loop {
        let trimmed = cand.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        let trimmed = match before {
            Some(m @ ('*' | '_' | '~')) => trimmed.trim_end_matches(m),
            _ => trimmed,
        };
        if trimmed.len() == cand.len() {
            return cand;
        }
        cand = trimmed;
    }
}

/// An http(s) or ftp(s) address MDM downloads, as the address bar writes it;
/// `&amp;` read as `&` (an address copied out of a page's HTML).
fn web_address(cand: &str) -> Option<String> {
    let cand = cand.replace("&amp;", "&");
    url::Url::parse(&cand)
        .ok()
        .filter(|u| mdm_engine::supported(u) && u.host_str().is_some_and(|h| !h.is_empty()))
        .map(String::from)
}

/// A magnet link to a torrent (one with its BitTorrent hash,
/// `xt=urn:btih:` or `urn:btmh:`).
fn magnet_link(cand: &str) -> Option<String> {
    let cand = cand.replace("&amp;", "&");
    (mdm_torrent::Source::magnet(&cand).is_some() && magnet_hash(&cand).is_some()).then_some(cand)
}

/// What [`unwrapped`] made of a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrapped {
    /// Not a `thunder://`, `flashget://` or `qqdl://` link: read as it is
    /// written.
    No,
    /// One of them: the address inside, which MDM downloads.
    Address(String),
    /// One of them without an address MDM downloads inside: nothing to
    /// download.
    Unsupported,
}

/// How a wrapped link's base64 is read (#1782): with or without its `=` at
/// the end, and with the spare bits some programs leave in the last letter.
/// These links are written by many programs, not all of them careful.
const WRAPPED_BASE64: base64::engine::GeneralPurpose = base64::engine::GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    base64::engine::GeneralPurposeConfig::new()
        .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// The address inside a `thunder://`, `flashget://` or `qqdl://` link
/// (#1782). Each is an ordinary address in base64: Thunder writes
/// `AA<address>ZZ`, FlashGet `[FLASHGET]<address>[FLASHGET]` (and sometimes
/// `&<something>` after the base64), QQ the address alone. The scheme is read
/// in any case; a `/` after the base64 is left out.
///
/// Only an address MDM downloads comes out (http, https, ftp, a magnet link
/// to a torrent). Base64 that can't be read, missing marks, bytes that are
/// not UTF-8 (old links hold GBK text) and any other address inside are
/// [`Wrapped::Unsupported`]. A wrapped link inside another is one of those
/// too: a link is unwrapped once and never again, so no link can make MDM
/// unwrap for ever.
pub fn unwrapped(link: &str) -> Wrapped {
    let link = link.trim();
    let Some((scheme, rest)) = link.split_once("://") else {
        return Wrapped::No;
    };
    let (head, tail) = match scheme.to_ascii_lowercase().as_str() {
        "thunder" => ("AA", "ZZ"),
        "flashget" => ("[FLASHGET]", "[FLASHGET]"),
        "qqdl" => ("", ""),
        _ => return Wrapped::No,
    };
    // `&` is no base64 letter: what follows it (FlashGet's) is not part of the
    // address.
    let code = rest.split('&').next().unwrap_or(rest).trim();
    // `/` is a base64 letter, so the base64 is read as written first, and
    // without its last `/` only when that gave nothing.
    let inside = |code: &str| {
        let text = String::from_utf8(WRAPPED_BASE64.decode(code).ok()?).ok()?;
        let inner = text.strip_prefix(head)?.strip_suffix(tail)?.trim();
        if inner.to_ascii_lowercase().starts_with("magnet:?") {
            magnet_link(inner)
        } else {
            web_address(inner)
        }
    };
    inside(code)
        .or_else(|| code.strip_suffix('/').and_then(inside))
        .map_or(Wrapped::Unsupported, Wrapped::Address)
}

pub use crate::address::magnet_hash;

/// What makes two found addresses one download: the same rule the clipboard
/// watch uses (`address::download_key`).
pub fn same_key(address: &str) -> String {
    crate::address::download_key(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(url: &str) -> Task {
        let mut task = Task::new(1, "a.zip", "/tmp");
        task.source = url.to_owned();
        task
    }

    fn found(text: &str) -> Vec<String> {
        import(text).into_iter().map(|d| d.url).collect()
    }

    #[test]
    fn idm_export_files_round_trip() {
        let mut a = task("https://x.org/a.zip");
        a.referer = Some("https://x.org/".into());
        a.cookies = Some("sid=1".into());
        a.user_agent = Some("TestUA/1".into());
        let b = task("https://y.org/b.iso");
        let text = export_ef2(&[a, b]);
        assert_eq!(
            import(&text),
            vec![
                Imported {
                    url: "https://x.org/a.zip".into(),
                    referer: Some("https://x.org/".into()),
                    cookies: Some("sid=1".into()),
                    user_agent: Some("TestUA/1".into()),
                    name: None,
                },
                Imported {
                    url: "https://y.org/b.iso".into(),
                    ..Default::default()
                },
            ]
        );
        assert_eq!(export_text(&[]), "");
        assert_eq!(
            export_text(&[task("https://x.org/a.zip")]),
            "https://x.org/a.zip\r\n"
        );
    }

    #[test]
    fn ef2_filename_lines_set_sanitized_single_name() {
        let ef2 = "<\r\nhttps://cdn.example.org/1.m4s\r\nfilename: 01 - Title.mp4\r\nreferer: https://www.example.com/\r\n>\r\n\
                   <\r\nhttps://cdn.example.org/2.m4s\r\nFileName: C:\\Users\\me\\..\\out\\01: Title?.m4a\r\n>\r\n\
                   <\r\nhttps://cdn.example.org/plain.zip\r\nfilename: D:sub/dir/\r\n>\r\n";
        let got = import(ef2);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].name.as_deref(), Some("01 - Title.mp4"));
        assert_eq!(got[1].name.as_deref(), Some("01_ Title_.m4a"));
        assert_eq!(got[2].name, None);
    }

    #[test]
    fn addresses_are_found_in_any_text() {
        let text = "See https://a.org/x.zip, and (http://b.org/y.rar). Again: https://a.org/x.zip\n\
                    <a href=\"https://c.org/z.7z\">z</a> ftp://f.org/f mailto://x httpnot";
        let urls: Vec<String> = import(text).into_iter().map(|d| d.url).collect();
        assert_eq!(
            urls,
            [
                "https://a.org/x.zip",
                "http://b.org/y.rar",
                "https://c.org/z.7z",
                "ftp://f.org/f"
            ]
        );
    }

    #[test]
    fn rich_text_clipboard_links_come_from_html_and_plain_text() {
        let html = r#"<meta charset="utf-8"><a href="https://dl.example.org/ep01.mkv">第1集</a>
            <a href="/relative/skip.zip">relative</a>
            <a href="https://dl.example.org/ep02.mkv#part">第2集</a>"#;
        assert_eq!(
            html_links(html),
            vec![
                "https://dl.example.org/ep01.mkv".to_owned(),
                "https://dl.example.org/ep02.mkv".to_owned(),
            ]
        );
        let got = import_rich(Some(html), "第1集\nhttps://dl.example.org/extra.zip");
        let urls: Vec<String> = got.into_iter().map(|d| d.url).collect();
        assert_eq!(
            urls,
            [
                "https://dl.example.org/ep01.mkv",
                "https://dl.example.org/ep02.mkv",
                "https://dl.example.org/extra.zip",
            ]
        );
    }

    #[test]
    fn addresses_in_a_forum_post_and_wrappers() {
        let post = "Mirror 1: **https://dl.example.org/pack/part1.rar**\n\
            Mirror 2: [part 2](https://dl.example.org/pack/part2.rar \"title\")\n\
            Old: <https://old.example.org/notes.txt>, wiki (https://wiki.example.org/Film_(1999)).\n\
            Torrent: magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&dn=Show&amp;tr=udp://t.example:80/announce.\n\
            Same torrent: magnet:?xt=urn:btih:abcdef0123456789abcdef0123456789abcdef01\n\
            Twice: https://DL.example.org/pack/part1.rar#again\n\
            Not these: mailto:a@b.org, magnet:?dn=no-hash, file:///C:/x.zip";
        let urls = found(post);
        assert_eq!(
            urls,
            [
                "https://dl.example.org/pack/part1.rar",
                "https://dl.example.org/pack/part2.rar",
                "https://old.example.org/notes.txt",
                "https://wiki.example.org/Film_(1999)",
                "magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&dn=Show&tr=udp://t.example:80/announce",
            ]
        );
        assert_eq!(magnet_hash("MAGNET:?dn=x&xt=urn:btih:ABC"), None);
        // A base32 hash names the same torrent as its hex spelling.
        assert_eq!(
            magnet_hash("magnet:?xt=urn:btih:AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH").as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(found(""), Vec::<String>::new());
        let inner = "https://wrapped.example.org/file.zip";
        let b64 = base64::engine::general_purpose::STANDARD
            .encode(format!("AA{inner}ZZ"));
        assert_eq!(
            found(&format!("Link: thunder://{b64} done")),
            vec![inner.to_owned()]
        );
    }

    /// #2684/#2913: a list file read as Import does: UTF-16 declared with a
    /// byte-order mark, the size limit enforced before and while reading, a
    /// file that can't be read said in the system's words.
    #[test]
    fn lists_are_read_with_the_limit_and_utf16() {
        let dir = std::env::temp_dir().join(format!("mdm-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let list = dir.join("links.txt");
        std::fs::write(&list, "https://a.org/x.zip\r\nhttps://b.org/y.zip\r\n").unwrap();
        assert_eq!(
            read_list(&list),
            ListRead::Found(vec![
                Imported {
                    url: "https://a.org/x.zip".into(),
                    ..Default::default()
                },
                Imported {
                    url: "https://b.org/y.zip".into(),
                    ..Default::default()
                },
            ])
        );
        let size = std::fs::metadata(&list).unwrap().len();
        assert_eq!(read_list_within(&list, size - 1), ListRead::TooBig(size));

        // UTF-16LE with a BOM, as Windows PowerShell writes a list.
        let wide: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain("https://c.org/z.zip".encode_utf16().flat_map(|u| u.to_le_bytes()))
            .collect();
        assert_eq!(list_text(&wide), "https://c.org/z.zip");
        assert_eq!(list_text(&[0xff, 0xfe, 0x61, 0x00, 0x7f]), "a\u{fffd}");

        let bin = dir.join("bin.txt");
        std::fs::write(&bin, [0u8, 1, 2, 3]).unwrap();
        assert_eq!(read_list(&bin), ListRead::Found(Vec::new()));
        assert!(matches!(read_list(&dir.join("missing.txt")), ListRead::Failed(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #4016: an address glued to the word before it is found for every scheme
    /// MDM downloads, including explicit-TLS FTP.
    #[test]
    fn an_address_glued_to_a_word_is_found() {
        for scheme in ["http", "https", "ftp", "ftps", "ftpes"] {
            let url = format!("{scheme}://files.example/a.iso");
            assert_eq!(found(&format!("Link{url}")), [url]);
        }
    }

    /// #3847: a torrent's block (its address is its magnet link) comes back
    /// with the others, in the list's order; one MDM can't download still
    /// doesn't.
    #[test]
    fn torrents_in_an_ef2_export_come_back() {
        let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=a.mkv";
        let urls = ["https://x.org/a.zip", magnet, "ftp://y.org/b.iso"];
        let items: Vec<Task> = (1..)
            .zip(urls)
            .map(|(id, u)| {
                let mut t = task(u);
                t.id = id;
                t
            })
            .collect();
        let ef2 = export_ef2(&items);
        assert_eq!(found(&ef2), urls);
        let others = "<\r\nmagnet:?dn=no-hash\r\n>\r\n<\r\nfile:///C:/x.zip\r\n>\r\n";
        assert_eq!(found(&format!("{ef2}{others}")), urls);
        assert_eq!(found(&export_ef2(&items[1..2])), [magnet]);
        // Written with `&amp;` by another program: read as in a text file.
        let written = ef2.replace('&', "&amp;");
        assert_eq!(found(&written), urls);
    }
}
