//! Refresh download address (#1744): a download whose signed link expired waits
//! for a new address from the browser or the clipboard. The candidate is
//! checked against the file already on disk before it replaces the old
//! address; these are the pure parts of that window.

use std::path::Path;

use base64::Engine as _;
use url::Url;

use crate::i18n::{fmt, t};

/// What decoding a wrapped link gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Wrapped {
    /// Not a wrapped link: use the text as it is.
    No,
    /// The address inside a `thunder://`, `flashget://` or `qqdl://` link.
    Address(String),
    /// A wrapped link with nothing MDM downloads inside.
    Unsupported,
}

const WRAPPED_BASE64: base64::engine::GeneralPurpose = base64::engine::GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    base64::engine::GeneralPurposeConfig::new()
        .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

fn web_address(cand: &str) -> Option<String> {
    let cand = cand.replace("&amp;", "&");
    Url::parse(&cand)
        .ok()
        .filter(|u| mdm_engine::supported(u) && u.host_str().is_some_and(|h| !h.is_empty()))
        .map(String::from)
}

/// The address inside a `thunder://`, `flashget://` or `qqdl://` link (#1782).
/// Each is an ordinary address in base64: Thunder writes `AA<address>ZZ`,
/// FlashGet `[FLASHGET]<address>[FLASHGET]` (and sometimes `&<something>`
/// after the base64), QQ the address alone. The scheme is read in any case; a
/// `/` after the base64 is left out.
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
    let code = rest.split('&').next().unwrap_or(rest).trim();
    let inside = |code: &str| {
        let text = String::from_utf8(WRAPPED_BASE64.decode(code).ok()?).ok()?;
        let inner = text.strip_prefix(head)?.strip_suffix(tail)?.trim();
        web_address(inner)
    };
    inside(code)
        .or_else(|| code.strip_suffix('/').and_then(inside))
        .map_or(Wrapped::Unsupported, Wrapped::Address)
}

/// `a` and `b` are of the same site (`freshlink::site`): a download's sign-in,
/// cookies and own headers go to its own site only.
pub fn same_site(a: &Url, b: &Url) -> bool {
    let site = crate::freshlink::site(a);
    site.is_some() && site == crate::freshlink::site(b)
}

/// A candidate download link from copied text, including a wrapped link.
/// None for empty text, several words, or anything MDM doesn't download.
pub fn parse_candidate_url(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let text = match unwrapped(text) {
        Wrapped::No => text.to_owned(),
        Wrapped::Address(inner) => inner,
        Wrapped::Unsupported => return None,
    };
    let url = Url::parse(&text).ok()?;
    (mdm_engine::supported(&url) && url.host_str().is_some_and(|h| !h.is_empty())).then_some(url)
}

/// Validates pasted text in the Refresh download address window: the
/// candidate address, or the window's own error in the interface's words.
pub fn check_pasted(text: &str, old: &str) -> Result<Url, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(t("The clipboard holds no text.").to_owned());
    }
    let Some(url) = parse_candidate_url(trimmed) else {
        return Err(t("The clipboard does not hold a valid download link.").to_owned());
    };
    if Url::parse(old).ok().as_ref() == Some(&url) {
        return Err(t("That is the same address. Get a fresh link from the page.").to_owned());
    }
    Ok(url)
}

/// Why the candidate address is not the same file, as the window says it.
pub fn describe_mismatch(m: &mdm_engine::FreshMismatch) -> String {
    use mdm_engine::FreshMismatch;
    match m {
        FreshMismatch::WebPage => {
            t("That link leads to a web page, not the file.").to_owned()
        }
        FreshMismatch::Size { expected, got } => fmt(
            t("Different file: size is {got}, expected {expected}."),
            &[
                ("got", &crate::bytes(*got)),
                ("expected", &crate::bytes(*expected)),
            ],
        ),
        FreshMismatch::Validators => {
            t("The file at that address has changed on the server.").to_owned()
        }
    }
}

/// Points the saved resume state at the new address: its data so far is of
/// the same file, and the old signed address no longer works. Does nothing
/// when there is no state yet.
pub fn rewrite_state(dest: &Path, url: &Url) -> bool {
    let state = mdm_engine::state::state_path(dest);
    let Ok(mut saved) = mdm_engine::state::ResumeState::load(&state) else {
        return false;
    };
    saved.url = url.clone();
    saved.final_url = url.clone();
    saved.write(&state).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_links_are_plain_or_wrapped() {
        let plain = "https://cdn.example.com/fresh/pack.zip?sig=new";
        assert_eq!(
            parse_candidate_url(&format!("  {plain}\n")).as_ref().map(Url::as_str),
            Some(plain)
        );
        let thunder = format!(
            "thunder://{}",
            base64::engine::general_purpose::STANDARD
                .encode(format!("AA{plain}ZZ"))
        );
        assert_eq!(
            parse_candidate_url(&thunder).as_ref().map(Url::as_str),
            Some(plain)
        );
        for bad in [
            "",
            "   ",
            "not a url",
            "https://a.example/1.zip\nhttps://a.example/2.zip",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "file:///tmp/pack.zip",
        ] {
            assert_eq!(parse_candidate_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn pasted_text_is_checked_against_the_old_address() {
        let old = "https://dl.example.com/old/pack.zip?sig=expired";
        assert!(check_pasted("  ", old).unwrap_err().contains("no text"));
        assert!(check_pasted("not a link", old).is_err());
        assert!(check_pasted(old, old).is_err());
        let fresh = "https://cdn.example.com/new/pack.zip?sig=fresh";
        assert_eq!(check_pasted(fresh, old).unwrap().as_str(), fresh);
    }

    #[test]
    fn resume_state_is_pointed_at_the_new_address() {
        let dir = std::env::temp_dir().join(format!(
            "mdm-refresh-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("pack.zip");
        let state = mdm_engine::state::state_path(&dest);
        let old = Url::parse("https://dl.example.com/old/pack.zip?sig=expired").unwrap();
        let saved = mdm_engine::state::ResumeState::new(
            old.clone(),
            old.clone(),
            dest.clone(),
            100,
            Default::default(),
        );
        saved.write(&state).unwrap();
        let new = Url::parse("https://cdn.example.com/new/pack.zip?sig=fresh").unwrap();
        assert!(rewrite_state(&dest, &new));
        let back = mdm_engine::state::ResumeState::load(&state).unwrap();
        assert_eq!(back.url, new);
        assert_eq!(back.final_url, new);
        assert_eq!(back.size, 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mismatch_uses_the_windows_words() {
        let web = describe_mismatch(&mdm_engine::FreshMismatch::WebPage);
        assert!(web.contains("web page"));
        let size = describe_mismatch(&mdm_engine::FreshMismatch::Size {
            expected: 1000,
            got: 2000,
        });
        assert!(size.contains("2.0 KB") && size.contains("1.0 KB"), "{size}");
        let changed = describe_mismatch(&mdm_engine::FreshMismatch::Validators);
        assert!(changed.contains("changed"));
    }
}
