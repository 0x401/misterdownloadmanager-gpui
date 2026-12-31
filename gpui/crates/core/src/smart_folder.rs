//! Smart subfolders for the Video category: recognises a single video file
//! whose name carries a series/episode marker (`Show.S01E32.mp4`,
//! `剧名 第1季 第32集.mkv`, `Show EP12.mp4`) and names the one folder under
//! the Video category's directory after the series.
//!
//! The category gate (the file must be filed under Video) stays in
//! [`crate::settings::Settings::smart_video_destination`]; this module only
//! turns a file name into a safe, single-level folder name and locates the
//! episode number in a link so the new-task box can write a wildcard range.

/// Longest folder name in bytes (UTF-8), kept well under the 255-byte limit
/// of common file systems so a later suffix or extension never tips it over.
const MAX_FOLDER_BYTES: usize = 180;

/// A file name's series folder and, when it names one episode, the episode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesEpisode {
    pub series: String,
    pub episode: u32,
    /// The episode's digits as written (`02` keeps its zero).
    pub digits: String,
    /// The episode digits' byte range in the file name passed in.
    pub digits_start: usize,
    pub digits_end: usize,
}

/// The same episode location as byte offsets in the original link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkEpisode {
    pub series: String,
    pub episode: u32,
    pub digits: String,
    pub span_start: usize,
    pub span_end: usize,
}

/// The folder name for a series file, or `None` when the file name does not
/// name both a series and an episode/season marker.
pub fn series_folder_name(file_name: &str) -> Option<String> {
    parse_file_name(file_name).map(|parsed| parsed.folder)
}

/// The series and episode number a file name names, with the episode digits'
/// byte range in that name.
pub fn series_episode(file_name: &str) -> Option<SeriesEpisode> {
    let parsed = parse_file_name(file_name)?;
    let (episode, digits, start, end) = parsed.episode?;
    Some(SeriesEpisode {
        series: parsed.folder,
        episode,
        digits,
        digits_start: start,
        digits_end: end,
    })
}

/// Finds the series and the episode number in the last path segment of an
/// http/https/ftp link (percent-decoded while keeping each digit's byte span
/// in the original link).
pub fn link_episode(link: &str) -> Option<LinkEpisode> {
    let (seg_start, seg_end) = last_path_segment_bounds(link)?;
    let raw = &link[seg_start..seg_end];
    let (decoded, starts) = decode_with_starts(raw)?;
    let ep = series_episode(&decoded)?;
    let raw_from = *starts.get(ep.digits_start)?;
    let raw_to = if ep.digits_end < starts.len() {
        starts[ep.digits_end]
    } else {
        raw.len()
    };
    Some(LinkEpisode {
        series: ep.series,
        episode: ep.episode,
        digits: ep.digits,
        span_start: seg_start + raw_from,
        span_end: seg_start + raw_to,
    })
}

/// Rewrites the episode digits of `link` into a wildcard range
/// (`S03E02` → `S03E{01-04}`), keeping the original zero padding. The result
/// is what [`crate::wildcard::expand`] turns back into links.
pub fn link_with_episode_range(link: &str, from: u32, to: u32) -> Option<String> {
    let ep = link_episode(link)?;
    let padded = ep.digits.len() > 1 && ep.digits.starts_with('0');
    let width = ep.digits.len();
    let number = |n: u32| {
        if padded {
            format!("{n:0width$}")
        } else {
            n.to_string()
        }
    };
    let mut out = String::with_capacity(link.len() + 8);
    out.push_str(&link[..ep.span_start]);
    out.push('{');
    out.push_str(&number(from));
    out.push('-');
    out.push_str(&number(to));
    out.push('}');
    out.push_str(&link[ep.span_end..]);
    Some(out)
}

struct Parsed {
    folder: String,
    /// (episode number, digits, digit byte start, digit byte end)
    episode: Option<(u32, String, usize, usize)>,
}

/// The earliest marker found in a stem.
#[derive(Clone, Copy)]
struct Marker {
    start: usize,
    /// Byte range of one episode number inside the stem, when there is a
    /// single episode to point at (multi-episode markers have none).
    episode: Option<(usize, usize)>,
}

fn parse_file_name(file_name: &str) -> Option<Parsed> {
    let lead = file_name.len() - file_name.trim_start().len();
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Only the file's own name counts, never a path that came with it.
    let name_at = trimmed.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let name = &trimmed[name_at..];
    let name_start = lead + name_at;
    if name.is_empty() {
        return None;
    }
    // Drop the extension when there is one; `Show.S01E01` has no extension
    // and keeps its whole name.
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => stem,
        _ => name,
    };
    let marker = find_marker(stem)?;
    let title = clean_title(&stem[..marker.start]);
    let folder = sanitize_folder(&title)?;
    let episode = marker.episode.and_then(|(a, b)| {
        let digits = stem[a..b].to_owned();
        let number: u32 = digits.parse().ok()?;
        Some((number, digits, name_start + a, name_start + b))
    });
    Some(Parsed { folder, episode })
}

/// The earliest episode/season marker in `stem`.
fn find_marker(stem: &str) -> Option<Marker> {
    let bytes = stem.as_bytes();
    let mut best: Option<Marker> = None;
    let mut keep = |marker: Marker| {
        if best.is_none_or(|old| marker.start < old.start) {
            best = Some(marker);
        }
    };
    // ASCII markers: S01E32, S01.E32, S01E32E33, S01E32-E33, EP12, E12.
    for i in 0..bytes.len() {
        let b = bytes[i];
        if b.eq_ignore_ascii_case(&b's') {
            if let Some((_, episode)) = ascii_season_episode_end(bytes, i) {
                keep(Marker {
                    start: i,
                    episode,
                });
            }
        } else if b.eq_ignore_ascii_case(&b'e') {
            if let Some((_, episode)) = ascii_episode_end(bytes, i) {
                keep(Marker {
                    start: i,
                    episode,
                });
            }
        }
    }
    // Chinese markers: 第32集, 第1季第32集, 第1季.
    for (at, ch) in stem.char_indices() {
        if ch == '第' {
            if let Some((_, episode)) = chinese_marker_end(stem, at) {
                keep(Marker {
                    start: at,
                    episode,
                });
            }
        }
    }
    best
}

/// `S01E32` (with optional `.`/`_`/space/`-` between season and episode, and
/// further episodes like `E33` or `-E33`). Returns the marker's end and the
/// first episode's digit range; a multi-episode marker maps no single number.
fn ascii_season_episode_end(bytes: &[u8], start: usize) -> Option<(usize, Option<(usize, usize)>)> {
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = start + 1;
    let digits = j;
    while j < bytes.len() && bytes[j].is_ascii_digit() && j - digits < 2 {
        j += 1;
    }
    if j == digits {
        return None;
    }
    let mut k = j;
    if k < bytes.len() && matches!(bytes[k], b'.' | b'_' | b'-' | b' ') {
        k += 1;
    }
    if k >= bytes.len() || !bytes[k].eq_ignore_ascii_case(&b'e') {
        return None;
    }
    k += 1;
    let ep_start = k;
    while k < bytes.len() && bytes[k].is_ascii_digit() && k - ep_start < 4 {
        k += 1;
    }
    if k == ep_start {
        return None;
    }
    let ep_end = k;
    // More episodes may follow: E33, -E33, .E33, _E33.
    let mut extra = false;
    loop {
        let mut next = k;
        if next < bytes.len() && matches!(bytes[next], b'.' | b'_' | b'-' | b' ') {
            next += 1;
        }
        if next < bytes.len() && bytes[next].eq_ignore_ascii_case(&b'e') {
            let mut end = next + 1;
            let digits = end;
            while end < bytes.len() && bytes[end].is_ascii_digit() && end - digits < 4 {
                end += 1;
            }
            if end > digits {
                extra = true;
                k = end;
                continue;
            }
        }
        break;
    }
    if k < bytes.len() && bytes[k].is_ascii_alphanumeric() {
        return None;
    }
    Some((
        k,
        if extra {
            None
        } else {
            Some((ep_start, ep_end))
        },
    ))
}

/// `EP12` or `E12`, returning the marker's end and the digit range.
fn ascii_episode_end(bytes: &[u8], start: usize) -> Option<(usize, Option<(usize, usize)>)> {
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = start + 1;
    if j < bytes.len() && bytes[j].eq_ignore_ascii_case(&b'p') {
        j += 1;
    }
    let ep_start = j;
    while j < bytes.len() && bytes[j].is_ascii_digit() && j - ep_start < 4 {
        j += 1;
    }
    if j == ep_start {
        return None;
    }
    let ep_end = j;
    if j < bytes.len() && bytes[j].is_ascii_alphanumeric() {
        return None;
    }
    Some((j, Some((ep_start, ep_end))))
}

/// `第32集`, `第1季第32集`, `第1季` starting at `start`'s `第`, returning the
/// marker's end and the episode digits' range when it names an episode.
fn chinese_marker_end(stem: &str, start: usize) -> Option<(usize, Option<(usize, usize)>)> {
    let rest = &stem[start..];
    let mut chars = rest.char_indices().peekable();
    if !matches!(chars.next(), Some((_, '第'))) {
        return None;
    }
    let mut digit_start = None;
    let mut digit_end = 0;
    let mut count = 0;
    while let Some(&(at, ch)) = chars.peek() {
        if ch.is_ascii_digit() && count < 4 {
            if digit_start.is_none() {
                digit_start = Some(start + at);
            }
            digit_end = start + at + ch.len_utf8();
            count += 1;
            chars.next();
        } else {
            break;
        }
    }
    if count == 0 {
        return None;
    }
    let &(at, ch) = chars.peek()?;
    if ch == '集' {
        let end = start + at + ch.len_utf8();
        return Some((end, Some((digit_start?, digit_end))));
    }
    if ch != '季' {
        return None;
    }
    let mut end = start + at + ch.len_utf8();
    chars.next();
    // Skip spaces after 季 and include a following 第N集 in the same marker
    // (so "第1季 第32集" is not read as a title ending in 第1季).
    while let Some(&(_, c)) = chars.peek() {
        if c == ' ' || c == '\u{3000}' {
            chars.next();
        } else {
            break;
        }
    }
    let mut season_episode = None;
    if let Some(&(_, '第')) = chars.peek() {
        let mut inner = chars.clone();
        inner.next();
        let mut ep_start = None;
        let mut ep_end = 0;
        let mut digits = 0;
        while let Some(&(ep_at, c)) = inner.peek() {
            if c.is_ascii_digit() && digits < 4 {
                if ep_start.is_none() {
                    ep_start = Some(start + ep_at);
                }
                ep_end = start + ep_at + c.len_utf8();
                digits += 1;
                inner.next();
            } else {
                break;
            }
        }
        if digits > 0 && let Some(&(ep_at, '集')) = inner.peek() {
            end = start + ep_at + '集'.len_utf8();
            season_episode = Some((ep_start?, ep_end));
        }
    }
    Some((end, season_episode))
}

/// Cleans the text before the marker into a displayable series name:
/// strips leading release-group brackets, turns dot/underscore separators
/// into spaces and trims stray separators.
fn clean_title(prefix: &str) -> String {
    let mut text = prefix.trim();
    loop {
        let trimmed = text.trim_start_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '–' | '—' | '.' | '_')
        });
        let Some(close) = trimmed.chars().next().and_then(|open| match open {
            '[' => Some(']'),
            '【' => Some('】'),
            '(' => Some(')'),
            _ => None,
        }) else {
            text = trimmed;
            break;
        };
        let Some(end) = trimmed.find(close) else {
            text = trimmed;
            break;
        };
        text = &trimmed[end + close.len_utf8()..];
    }
    // Dots and underscores between words read as spaces; hyphens stay part of
    // names like "Spider-Man".
    let mut out = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.chars() {
        let ch = match ch {
            '.' | '_' => ' ',
            other => other,
        };
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | '_' | '-' | '–' | '—' | '[' | ']' | '(' | ')')
    })
    .to_string()
}

/// Makes a single safe folder name out of a cleaned title (no separators,
/// control characters, trailing dots/spaces, Windows device names or
/// overlong names). `None` when nothing usable is left.
fn sanitize_folder(title: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(title.len());
    for ch in title.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let mut collapsed = String::with_capacity(cleaned.len());
    let mut last_space = false;
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            if !last_space && !collapsed.is_empty() {
                collapsed.push(' ');
            }
            last_space = true;
        } else {
            collapsed.push(ch);
            last_space = false;
        }
    }
    let mut name = collapsed
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_string();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    if name.len() > MAX_FOLDER_BYTES {
        let mut end = MAX_FOLDER_BYTES;
        while end > 0 && !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name = name
            .trim_matches(|c: char| c.is_whitespace() || c == '.')
            .to_string();
    }
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    if is_windows_reserved(&name) {
        name.push('_');
    }
    Some(name)
}

fn is_windows_reserved(name: &str) -> bool {
    let upper = name.trim_end_matches(['.', ' ']).to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

/// Byte bounds `(start, end)` of the last path segment of an http/https/ftp
/// link in the original string (excluding the query and fragment).
fn last_path_segment_bounds(link: &str) -> Option<(usize, usize)> {
    let scheme = link.find("://")?;
    let after = &link[scheme + 3..];
    let slash = after.find('/')?;
    let path_start = scheme + 3 + slash;
    let tail = &link[path_start..];
    let path_end = path_start + tail.find(['?', '#']).unwrap_or(tail.len());
    let path = &link[path_start..path_end];
    if path.ends_with('/') {
        return None;
    }
    let seg_rel = path.rfind('/').map_or(0, |i| i + 1);
    Some((path_start + seg_rel, path_end))
}

/// Percent-decodes a path segment, returning each decoded byte's byte offset
/// in the original segment so a decoded range can be spliced back.
fn decode_with_starts(raw: &str) -> Option<(String, Vec<usize>)> {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut starts: Vec<usize> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex = |b: u8| (b as char).to_digit(16);
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi * 16 + lo) as u8);
            starts.push(i);
            i += 3;
        } else {
            let ch = raw[i..].chars().next()?;
            let mut buf = [0u8; 4];
            let encoded = ch.encode_utf8(&mut buf);
            for (k, byte) in encoded.as_bytes().iter().enumerate() {
                out.push(*byte);
                starts.push(i + k);
            }
            i += ch.len_utf8();
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    Some((decoded, starts))
}

#[cfg(test)]
mod tests {
    use super::{
        link_episode, link_with_episode_range, series_episode, series_folder_name,
    };

    #[test]
    fn season_episode_names_become_series_folders() {
        assert_eq!(
            series_folder_name("庆余年.S01E32.1080p.WEB-DL.mp4").as_deref(),
            Some("庆余年")
        );
        assert_eq!(
            series_folder_name("[字幕组] 三体 S01E05 [1080p].mkv").as_deref(),
            Some("三体")
        );
        assert_eq!(
            series_folder_name("Show.Name.S01E32E33.720p.mkv").as_deref(),
            Some("Show Name")
        );
        assert_eq!(
            series_folder_name("Show_Name_S1E2.avi").as_deref(),
            Some("Show Name")
        );
        assert_eq!(
            series_folder_name("Some.Show.S01E32-E33.mkv").as_deref(),
            Some("Some Show")
        );
        assert_eq!(
            series_folder_name("Some.Show.S01.E32.mkv").as_deref(),
            Some("Some Show")
        );
        assert_eq!(
            series_folder_name("Another Show EP12.mp4").as_deref(),
            Some("Another Show")
        );
        assert_eq!(
            series_folder_name("file.E05.mp4").as_deref(),
            Some("file")
        );
        assert_eq!(
            series_folder_name("某剧S01E32.mp4").as_deref(),
            Some("某剧")
        );
    }

    #[test]
    fn chinese_markers_name_series_folders() {
        assert_eq!(
            series_folder_name("进击的巨人 第1季 第32集.mp4").as_deref(),
            Some("进击的巨人")
        );
        assert_eq!(
            series_folder_name("show.第32集.mp4").as_deref(),
            Some("show")
        );
        assert_eq!(
            series_folder_name("三体 第1季.mkv").as_deref(),
            Some("三体")
        );
    }

    #[test]
    fn names_without_a_title_or_marker_are_not_recognised() {
        assert_eq!(series_folder_name("S01E32.mp4"), None);
        assert_eq!(series_folder_name("第32集.mp4"), None);
        assert_eq!(series_folder_name("ubuntu-24.04.iso"), None);
        assert_eq!(series_folder_name("Movie.1920x1080.mkv"), None);
        assert_eq!(series_folder_name("report.2024.pdf"), None);
        assert_eq!(series_folder_name(""), None);
        assert_eq!(series_folder_name(".mp4"), None);
    }

    #[test]
    fn folder_names_are_made_safe() {
        assert_eq!(
            series_folder_name("Bad:Name?.S01E01.mkv").as_deref(),
            Some("Bad Name")
        );
        assert_eq!(
            series_folder_name("CON.S01E01.mkv").as_deref(),
            Some("CON_")
        );
        assert_eq!(
            series_folder_name("../etc/passwd.S01E01.mkv").as_deref(),
            Some("passwd")
        );
        let long = format!("{}.S01E01.mp4", "很长的剧名".repeat(30));
        let folder = series_folder_name(&long).expect("long name keeps a folder");
        assert!(folder.len() <= 180);
        assert!(folder.is_char_boundary(folder.len()));
    }

    #[test]
    fn episode_numbers_are_located_in_file_names() {
        let name = "Silo.S03E02.Its.All.Good.2160p.Apple.TV+.WEB-DL.DDP.5.1.Atmos.H.265-CHDWEB.mkv";
        let ep = series_episode(name).expect("Silo episode");
        assert_eq!(ep.series, "Silo");
        assert_eq!(ep.episode, 2);
        assert_eq!(ep.digits, "02");
        assert_eq!(&name[ep.digits_start..ep.digits_end], "02");

        let cn = "进击的巨人 第1季 第32集.mp4";
        let ep = series_episode(cn).expect("Chinese episode");
        assert_eq!(ep.episode, 32);
        assert_eq!(&cn[ep.digits_start..ep.digits_end], "32");
        // A season without an episode has a folder but no episode number.
        assert!(series_episode("三体 第1季.mkv").is_none());
        // Multi-episode names do not map one number.
        assert!(series_episode("Show.S01E32E33.mkv").is_none());
    }

    #[test]
    fn a_link_episode_is_rewritten_into_a_wildcard_range() {
        let link = "https://ftp.smbd.me:8989/Silo.S03E02.Its.All.Good.2160p.Apple.TV+.WEB-DL.DDP.5.1.Atmos.H.265-CHDWEB.mkv";
        let ep = link_episode(link).expect("link episode");
        assert_eq!(ep.series, "Silo");
        assert_eq!(ep.episode, 2);
        assert_eq!(&link[ep.span_start..ep.span_end], "02");
        let pattern = link_with_episode_range(link, 1, 4).expect("pattern");
        assert_eq!(
            pattern,
            "https://ftp.smbd.me:8989/Silo.S03E{01-04}.Its.All.Good.2160p.Apple.TV+.WEB-DL.DDP.5.1.Atmos.H.265-CHDWEB.mkv"
        );
        let links = crate::wildcard::expand(&pattern).expect("wildcard");
        assert_eq!(links.len(), 4);
        assert!(links[0].ends_with("S03E01.Its.All.Good.2160p.Apple.TV+.WEB-DL.DDP.5.1.Atmos.H.265-CHDWEB.mkv"));
        assert!(links[3].ends_with("S03E04.Its.All.Good.2160p.Apple.TV+.WEB-DL.DDP.5.1.Atmos.H.265-CHDWEB.mkv"));
    }

    #[test]
    fn percent_encoded_link_segments_keep_their_raw_span() {
        let link = "https://example.test/%E4%B8%89%E4%BD%93.S01E02.mkv?x=1";
        let ep = link_episode(link).expect("encoded link episode");
        assert_eq!(ep.series, "三体");
        assert_eq!(ep.episode, 2);
        assert_eq!(&link[ep.span_start..ep.span_end], "02");
        assert_eq!(
            link_with_episode_range(link, 2, 5).as_deref(),
            Some("https://example.test/%E4%B8%89%E4%BD%93.S01E{02-05}.mkv?x=1")
        );
    }
}
