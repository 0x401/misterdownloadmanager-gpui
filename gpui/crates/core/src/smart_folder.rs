//! Smart subfolders for the Video category: recognises a single video file
//! whose name carries a series/episode marker (`Show.S01E32.mp4`,
//! `剧名 第1季 第32集.mkv`, `Show EP12.mp4`) and names the one folder under
//! the Video category's directory after the series.
//!
//! The category gate (the file must be filed under Video) stays in
//! [`crate::settings::Settings::smart_video_destination`]; this module only
//! turns a file name into a safe, single-level folder name.

/// Longest folder name in bytes (UTF-8), kept well under the 255-byte limit
/// of common file systems so a later suffix or extension never tips it over.
const MAX_FOLDER_BYTES: usize = 180;

/// The folder name for a series file, or `None` when the file name does not
/// name both a series and an episode/season marker.
pub fn series_folder_name(file_name: &str) -> Option<String> {
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Only the file's own name counts, never a path that came with it.
    let name = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())?;
    // Drop the extension when there is one; `Show.S01E01` has no extension
    // and keeps its whole name.
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => stem,
        _ => name,
    };
    let marker = find_marker(stem)?;
    let title = clean_title(&stem[..marker]);
    sanitize_folder(&title)
}

/// The byte index where the earliest episode/season marker starts.
fn find_marker(stem: &str) -> Option<usize> {
    let bytes = stem.as_bytes();
    let mut best: Option<usize> = None;
    let mut keep = |at: usize| {
        best = Some(match best {
            Some(old) => old.min(at),
            None => at,
        });
    };
    // ASCII markers: S01E32, S01.E32, S01E32E33, S01E32-E33, EP12, E12.
    for i in 0..bytes.len() {
        let b = bytes[i];
        if b.eq_ignore_ascii_case(&b's') && ascii_season_episode_end(bytes, i).is_some() {
            keep(i);
        } else if b.eq_ignore_ascii_case(&b'e') {
            if ascii_episode_end(bytes, i).is_some() {
                keep(i);
            }
        }
    }
    // Chinese markers: 第32集, 第1季第32集, 第1季.
    let mut chars = stem.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if ch == '第' && chinese_marker_end(stem, at).is_some() {
            keep(at);
        }
    }
    best
}

/// `S01E32` (with optional `.`/`_`/space/`-` between season and episode, and
/// further episodes like `E33` or `-E33`) ending at `start`'s marker.
fn ascii_season_episode_end(bytes: &[u8], start: usize) -> Option<usize> {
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
    let digits = k;
    while k < bytes.len() && bytes[k].is_ascii_digit() && k - digits < 4 {
        k += 1;
    }
    if k == digits {
        return None;
    }
    // More episodes may follow: E33, -E33, .E33, _E33.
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
                k = end;
                continue;
            }
        }
        break;
    }
    if k < bytes.len() && bytes[k].is_ascii_alphanumeric() {
        return None;
    }
    Some(k)
}

/// `EP12` or `E12` ending at `start`'s marker.
fn ascii_episode_end(bytes: &[u8], start: usize) -> Option<usize> {
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = start + 1;
    if j < bytes.len() && bytes[j].eq_ignore_ascii_case(&b'p') {
        j += 1;
    }
    let digits = j;
    while j < bytes.len() && bytes[j].is_ascii_digit() && j - digits < 4 {
        j += 1;
    }
    if j == digits {
        return None;
    }
    if j < bytes.len() && bytes[j].is_ascii_alphanumeric() {
        return None;
    }
    Some(j)
}

/// `第32集`, `第1季第32集`, `第1季` starting at `start`'s `第`.
fn chinese_marker_end(stem: &str, start: usize) -> Option<usize> {
    let rest = &stem[start..];
    let mut chars = rest.char_indices().peekable();
    if !matches!(chars.next(), Some((_, '第'))) {
        return None;
    }
    // Digits after 第.
    let mut count = 0;
    while let Some(&(_, ch)) = chars.peek() {
        if ch.is_ascii_digit() && count < 4 {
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
        return Some(start + at + ch.len_utf8());
    }
    if ch != '季' {
        return None;
    }
    let mut end = at + ch.len_utf8();
    chars.next();
    // Skip spaces after 季 and allow a following 第N集 to be part of the same
    // marker (so "第1季 第32集" is not read as a title ending in 第1季).
    while let Some(&(_, c)) = chars.peek() {
        if c == ' ' || c == '\u{3000}' {
            chars.next();
        } else {
            break;
        }
    }
    if let Some(&(at, '第')) = chars.peek() {
        let mut inner = chars.clone();
        inner.next();
        let mut digits = 0;
        while let Some(&(_, c)) = inner.peek() {
            if c.is_ascii_digit() && digits < 4 {
                digits += 1;
                inner.next();
            } else {
                break;
            }
        }
        if digits > 0 && matches!(inner.peek(), Some(&(_, '集'))) {
            let (ep_at, _) = inner.peek().unwrap();
            end = at + ep_at + '集'.len_utf8();
        }
    }
    Some(start + end)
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

#[cfg(test)]
mod tests {
    use super::series_folder_name;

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
}
