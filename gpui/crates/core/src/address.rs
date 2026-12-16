//! Addresses as they reach the download list: a link copied from a site or
//! handed over by the browser is not always absolute, but the engine only
//! downloads absolute URLs.
//!
//! The original program has the same fallback in `model::parse_address`; this
//! is the GPUI side of it, without a dependency on the windowing crate.

use url::{ParseError, Url};

/// An address as typed or captured, as an absolute URL. A bare host
/// (`www.example.com/a.zip`, the way browsers read a typed address) and a
/// protocol-relative link (`//cdn.example.com/a.zip`) are taken as https;
/// everything else is parsed as written.
pub fn parse_address(typed: &str) -> Result<Url, ParseError> {
    let typed = typed.trim();
    match Url::parse(typed) {
        Err(ParseError::RelativeUrlWithoutBase) if typed.starts_with("//") => {
            // A page writes `//host/path` to inherit its own scheme. The pages
            // MDM takes links from are https, so https is the right default.
            Url::parse(&format!("https:{typed}"))
        }
        Err(ParseError::RelativeUrlWithoutBase)
            if !typed.contains(char::is_whitespace)
                && typed
                    .split('/')
                    .next()
                    .is_some_and(|host| host.contains('.')) =>
        {
            Url::parse(&format!("https://{typed}"))
        }
        other => other,
    }
}

/// What makes two addresses one download (#2666): the same torrent for magnet
/// links (their `xt=urn:btih:` hash), else the same address but for its
/// `#fragment`, which no server ever sees. The query is part of it: `?v=2` is
/// another file.
pub fn download_key(address: &str) -> String {
    let address = address.trim();
    if let Some(hash) = magnet_hash(address) {
        return format!("magnet:{hash}");
    }
    match Url::parse(address) {
        Ok(mut url) => {
            url.set_fragment(None);
            url.into()
        }
        Err(_) => address.to_owned(),
    }
}

/// Whether `a` and `b` name the same download, the way the clipboard watch
/// tells a copied link from one the list already has (#2666).
pub fn same_download(a: &str, b: &str) -> bool {
    download_key(a) == download_key(b)
}

/// The info hash a magnet link names, in the form the torrent session keeps
/// it: the shared rule (`mdm_torrent::trackers::magnet_hash`) reads `btih`
/// hex or base32 as 40 lower-case hex digits; `btmh` (multihash) is kept as
/// written when there is no `btih`.
pub fn magnet_hash(link: &str) -> Option<String> {
    if let Some(hash) = mdm_torrent::trackers::magnet_hash(link) {
        return Some(hash);
    }
    if !link
        .get(..8)
        .is_some_and(|head| head.eq_ignore_ascii_case("magnet:?"))
    {
        return None;
    }
    link.split(['?', '&'])
        .find_map(|part| part.strip_prefix("xt=urn:btmh:"))
        .filter(|hash| !hash.is_empty())
        .map(str::to_lowercase)
}

/// The Referer a browser would send for `url` from page `referrer`: its default
/// strict-origin-when-cross-origin policy — the whole address on the same site,
/// only the origin across sites, nothing from https down to http.
pub fn sent_referrer(url: &Url, referrer: &str) -> Option<String> {
    let from = Url::parse(referrer).ok()?;
    if !matches!(from.scheme(), "http" | "https") {
        return None;
    }
    if from.scheme() == "https" && url.scheme() == "http" {
        return None;
    }
    if from.origin() == url.origin() {
        let mut full = from.clone();
        full.set_fragment(None);
        let _ = full.set_username("");
        let _ = full.set_password(None);
        return Some(full.to_string());
    }
    Some(format!("{}/", from.origin().ascii_serialization()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_its_scheme_is_https() {
        let u = parse_address(" www.example.com/a.zip ").unwrap();
        assert_eq!(u.as_str(), "https://www.example.com/a.zip");
        assert_eq!(parse_address("ftp://h/f").unwrap().scheme(), "ftp");
        assert!(parse_address("not an address").is_err());
    }

    #[test]
    fn a_protocol_relative_link_inherits_https() {
        let u = parse_address("//cdn.example.com/a.bin?x=1").unwrap();
        assert_eq!(u.as_str(), "https://cdn.example.com/a.bin?x=1");
    }

    #[test]
    fn a_path_without_a_host_stays_relative() {
        assert!(matches!(
            parse_address("/downloads/a.zip"),
            Err(ParseError::RelativeUrlWithoutBase)
        ));
        assert!(parse_address("").is_err());
    }

    #[test]
    fn one_download_is_one_key() {
        // Its fragment changes nothing: no server sees it.
        assert!(same_download(
            "https://files.example/dl/pack.zip#part2",
            "https://files.example/dl/pack.zip"
        ));
        // Its query does: another version is another file.
        assert!(!same_download(
            "https://files.example/dl/pack.zip?v=2",
            "https://files.example/dl/pack.zip?v=1"
        ));
        // Two magnet links of one torrent, written differently.
        assert!(same_download(
            "magnet:?xt=urn:btih:0123456789ABCDEF0123456789abcdef01234567&dn=a",
            "MAGNET:?dn=b&xt=urn:btih:0123456789abcdef0123456789abcdef01234567"
        ));
        assert!(!same_download(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "magnet:?xt=urn:btih:89abcdef0123456789abcdef0123456789abcdef"
        ));
        // A magnet link and a plain address are never the same download.
        assert!(!same_download(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "https://files.example/dl/pack.zip"
        ));
    }

    #[test]
    fn referer_follows_the_browsers_default_policy() {
        let target = parse_address("https://cdn.example.com/a.bin").unwrap();
        assert_eq!(
            sent_referrer(&target, "https://cdn.example.com/watch?x=1#top"),
            Some("https://cdn.example.com/watch?x=1".into())
        );
        assert_eq!(
            sent_referrer(&target, "https://site.test/watch"),
            Some("https://site.test/".into())
        );
        assert_eq!(sent_referrer(&target, "ftp://site.test/watch"), None);

        let downgrade = parse_address("http://cdn.example.com/a.bin").unwrap();
        assert_eq!(sent_referrer(&downgrade, "https://site.test/watch"), None);
    }
}
