//! Inline wildcard ranges for the new-task box: one pasted address may stand
//! for a group of files by writing a numeric or letter range where a part of
//! the address changes.
//!
//! - `https://example.com/ep{01-12}.mp4` → ep01 … ep12 (zero padding kept)
//! - `https://example.com/img[1..5].jpg` → img1 … img5
//! - `https://example.com/{a-c}/file.zip` → a, b, c
//!
//! `{...}` and `[...]` are both accepted and ranges may be separated by `-`
//! or `..`. A token without a range is left to the caller (`None`).

/// Most addresses one pattern may stand for, so a huge range cannot freeze
/// the interface. A range asking for more gives an empty expansion.
pub const MAX_EXPANDED: usize = 1_000;

/// Expands every range in `token`. `None` when `token` has no wildcard range;
/// `Some(addresses)` otherwise (empty when a range is invalid or too large).
pub fn expand(token: &str) -> Option<Vec<String>> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut literal = String::new();
    let mut saw_range = false;
    let mut chars = token.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        let close = match ch {
            '{' => '}',
            '[' => ']',
            _ => {
                literal.push(ch);
                continue;
            }
        };
        let rest = &token[at + ch.len_utf8()..];
        let Some(end) = rest.find(close) else {
            literal.push(ch);
            continue;
        };
        let inner = &rest[..end];
        let Some(values) = range_values(inner) else {
            // Not a numeric/letter range (`[1080p]`, `[::1]`): keep the text.
            literal.push(ch);
            continue;
        };
        saw_range = true;
        if !literal.is_empty() {
            pieces.push(Piece::Literal(std::mem::take(&mut literal)));
        }
        pieces.push(Piece::Values(values));
        // Skip through the closing delimiter.
        let skip_to = at + ch.len_utf8() + end + close.len_utf8();
        while let Some(&(next, _)) = chars.peek() {
            if next < skip_to {
                chars.next();
            } else {
                break;
            }
        }
    }
    if !saw_range {
        return None;
    }
    if !literal.is_empty() {
        pieces.push(Piece::Literal(literal));
    }
    let mut total: usize = 1;
    for piece in &pieces {
        if let Piece::Values(values) = piece {
            if values.is_empty() {
                return Some(Vec::new());
            }
            total = total.saturating_mul(values.len());
        }
    }
    if total > MAX_EXPANDED {
        return Some(Vec::new());
    }
    let mut out = vec![String::new()];
    for piece in pieces {
        match piece {
            Piece::Literal(text) => {
                for item in &mut out {
                    item.push_str(&text);
                }
            }
            Piece::Values(values) => {
                let mut next = Vec::with_capacity(out.len() * values.len());
                for prefix in &out {
                    for value in &values {
                        let mut item = String::with_capacity(prefix.len() + value.len());
                        item.push_str(prefix);
                        item.push_str(value);
                        next.push(item);
                    }
                }
                out = next;
            }
        }
    }
    Some(out)
}

enum Piece {
    Literal(String),
    Values(Vec<String>),
}

/// The values a range like `01-12`, `1..5`, `a-z` or `A..C` stands for;
/// `None` when the text is not a valid range.
fn range_values(inner: &str) -> Option<Vec<String>> {
    let inner = inner.trim();
    let (start, end) = inner
        .split_once("..")
        .or_else(|| inner.split_once('-'))?;
    let start = start.trim();
    let end = end.trim();
    if start.is_empty() || end.is_empty() {
        return None;
    }
    // Numbers, keeping leading zeros when either end has them.
    if start.bytes().all(|b| b.is_ascii_digit()) && end.bytes().all(|b| b.is_ascii_digit()) {
        let a: u64 = start.parse().ok()?;
        let b: u64 = end.parse().ok()?;
        if a > b || b - a >= MAX_EXPANDED as u64 {
            return None;
        }
        let padded = (start.len() > 1 && start.starts_with('0'))
            || (end.len() > 1 && end.starts_with('0'));
        let width = if padded {
            start.len().max(end.len())
        } else {
            0
        };
        return Some(
            (a..=b)
                .map(|n| {
                    if width > 0 {
                        format!("{n:0width$}")
                    } else {
                        n.to_string()
                    }
                })
                .collect(),
        );
    }
    // Single ASCII letters: a-z, A-C; the end follows the start's case.
    let mut a_iter = start.chars();
    let mut b_iter = end.chars();
    let (Some(a), None, Some(b), None) = (a_iter.next(), a_iter.next(), b_iter.next(), b_iter.next())
    else {
        return None;
    };
    if !a.is_ascii_alphabetic() || !b.is_ascii_alphabetic() {
        return None;
    }
    let b = if a.is_ascii_uppercase() {
        b.to_ascii_uppercase()
    } else {
        b.to_ascii_lowercase()
    };
    if a > b {
        return None;
    }
    Some((a..=b).map(|c| c.to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::expand;

    #[test]
    fn numeric_ranges_expand_in_order_and_keep_padding() {
        assert_eq!(
            expand("https://x.test/ep{01-04}.mp4").unwrap(),
            ["https://x.test/ep01.mp4", "https://x.test/ep02.mp4", "https://x.test/ep03.mp4", "https://x.test/ep04.mp4"]
        );
        assert_eq!(
            expand("https://x.test/img[1..3].jpg").unwrap(),
            ["https://x.test/img1.jpg", "https://x.test/img2.jpg", "https://x.test/img3.jpg"]
        );
        assert_eq!(
            expand("https://x.test/ep{9-11}.mkv").unwrap(),
            ["https://x.test/ep9.mkv", "https://x.test/ep10.mkv", "https://x.test/ep11.mkv"]
        );
        assert_eq!(
            expand("https://x.test/{001-002}.bin").unwrap(),
            ["https://x.test/001.bin", "https://x.test/002.bin"]
        );
    }

    #[test]
    fn letter_ranges_and_several_ranges_work_together() {
        assert_eq!(
            expand("https://x.test/{a-c}.txt").unwrap(),
            ["https://x.test/a.txt", "https://x.test/b.txt", "https://x.test/c.txt"]
        );
        assert_eq!(
            expand("https://x.test/{A-C}/{1-2}.txt").unwrap(),
            ["https://x.test/A/1.txt", "https://x.test/A/2.txt", "https://x.test/B/1.txt", "https://x.test/B/2.txt", "https://x.test/C/1.txt", "https://x.test/C/2.txt"]
        );
    }

    #[test]
    fn plain_links_and_non_ranges_are_not_wildcards() {
        assert_eq!(expand("https://x.test/a.mp4"), None);
        assert_eq!(expand("https://x.test/[1080p]/a.mp4"), None);
        assert_eq!(expand("http://[::1]/a.mp4"), None);
        assert_eq!(expand("https://x.test/{not-a-range}.mp4"), None);
        assert_eq!(expand("https://x.test/ep{5-1}.mp4"), None);
        assert_eq!(expand("https://x.test/ep{1-2000}.mp4"), None);
    }
}
