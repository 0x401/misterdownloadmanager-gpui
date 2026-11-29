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
}
