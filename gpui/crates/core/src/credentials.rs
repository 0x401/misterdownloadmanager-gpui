//! Sign-in credentials the app keeps and hands to the engine: Sites Logins
//! (site/path → user/password) and Debrid accounts (a service and its token).
//!
//! The matching and header rules are ported from upstream's `settings::site_login`
//! and `app::auth_headers`/`token_headers`. Secrets are kept as plain text in
//! the settings file, like the proxy password: no platform keychain is added.
//! Nothing here prints a secret in `Debug`.

use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// One Sites Logins row: `site` is a host (optionally `*.` for subdomains) with
/// an optional path prefix; `password` may be a token (Hugging Face, #1772).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteLogin {
    pub site: String,
    pub user: String,
    pub password: String,
}

/// Never print the password, even in a settings dump.
impl std::fmt::Debug for SiteLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SiteLogin")
            .field("site", &self.site)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// Host matching for a Sites Logins entry: exact host, `*.` subdomains, and a
/// trailing dot are the same as upstream's `settings::host_matches` (the rule
/// `settings::site_login` uses). `mdm_ipc::capture::host_matches` is a
/// different rule (File Types/panel site patterns), so it is not used here.
fn host_matches(host: &str, pattern: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let pattern = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    let pattern = pattern.strip_prefix("www.").unwrap_or(&pattern);
    if let Some(base) = pattern.strip_prefix("*.") {
        !base.is_empty() && host.ends_with(&format!(".{base}"))
    } else {
        !pattern.is_empty() && (host == pattern || host.ends_with(&format!(".{pattern}")))
    }
}

/// What an address's path never has as typed, besides letters beyond ASCII (the URL Standard's
/// path percent-encode set). Not `%`: a path may be typed encoded already.
const ENCODED_IN_PATH: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// The Sites Logins entry for `url`: its site/path is a prefix of the address
/// (without the scheme), on whole path segments; `*.` matches subdomains; without
/// a port it is for every port (#3977). Of several entries that match, one with
/// the port, then the longest (the most specific), gives the login; the first
/// of equals in the list order. Upstream's exact rule, so saved logins keep
/// working.
pub fn site_login<'a>(logins: &'a [SiteLogin], url: &url::Url) -> Option<&'a SiteLogin> {
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path().trim_start_matches('/');
    logins
        .iter()
        .filter_map(|entry| {
            let site = entry.site.trim();
            let site = site.split_once("://").map_or(site, |(_, rest)| rest);
            let (site_host, site_path) = site.split_once('/').unwrap_or((site, ""));
            let (site_host, port) = mdm_ipc::siterules::name_and_port(site_host)?;
            let site_host = mdm_ipc::siterules::name_in_address(site_host);
            let site_path = site_path.trim_matches('/');
            let site_path =
                percent_encoding::utf8_percent_encode(site_path, ENCODED_IN_PATH).to_string();
            let matched = host_matches(&host, &site_host)
                // A name missing after `*.` is no site, though `evil.example.` ends in it.
                && site_host.trim() != "*."
                && (port.is_none() || port == mdm_ipc::siterules::port_of(url))
                && (site_path.is_empty()
                    || path == site_path
                    || path
                        .strip_prefix(&site_path)
                        .is_some_and(|rest| rest.starts_with('/')));
            let rank = (port.is_some(), site_path.len());
            matched.then_some((rank, entry))
        })
        .min_by_key(|(rank, _)| std::cmp::Reverse(*rank))
        .map(|(_, entry)| entry)
}

/// `Authorization` header value for a login: Basic, or Bearer when the site
/// takes an access token as its password. Returns `None` for an empty login.
pub fn authorization(login: Option<&SiteLogin>, bearer: bool) -> Option<(String, String)> {
    let entry = login?;
    if bearer {
        let token = entry.password.trim();
        (!token.is_empty()).then(|| ("Authorization".into(), format!("Bearer {token}")))
    } else {
        let token = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", entry.user, entry.password));
        Some(("Authorization".into(), format!("Basic {token}")))
    }
}

/// A Debrid account as the settings keep it. `secret` is the JSON of
/// `mdm_debrid::Credential` (never shown in the interface). `Debug` hides it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DebridAccount {
    /// Stable id, for the order and for errors that name the account.
    pub id: u64,
    pub service: mdm_debrid::ServiceKind,
    pub enabled: bool,
    /// The account's name at the service, and its state as last read.
    pub user: String,
    pub state: String,
    pub secret: String,
}

impl Default for DebridAccount {
    fn default() -> Self {
        Self {
            id: 0,
            service: mdm_debrid::ServiceKind::default(),
            enabled: true,
            user: String::new(),
            state: String::new(),
            secret: String::new(),
        }
    }
}

impl std::fmt::Debug for DebridAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DebridAccount")
            .field("id", &self.id)
            .field("service", &self.service)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl DebridAccount {
    /// For `mdm_debrid`: `None` when the secret is missing or unreadable.
    pub fn account(&self) -> Option<mdm_debrid::Account> {
        let credential = serde_json::from_str(&self.secret).ok()?;
        Some(mdm_debrid::Account {
            id: self.id,
            service: self.service,
            credential,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    #[test]
    fn the_most_specific_site_login_wins() {
        let logins = vec![
            SiteLogin { site: "example.com".into(), user: "root".into(), password: "p1".into() },
            SiteLogin { site: "sub.example.com/api".into(), user: "sub".into(), password: "p2".into() },
            SiteLogin { site: "files.example.com/dir".into(), user: "dir".into(), password: "p3".into() },
        ];
        assert_eq!(site_login(&logins, &url("https://example.com/x")).unwrap().user, "root");
        // A bare host also covers its subdomains; of equally short matches the
        // first in the list wins.
        assert_eq!(site_login(&logins, &url("https://a.example.com/x")).unwrap().user, "root");
        assert_eq!(site_login(&logins, &url("https://sub.example.com/api/x")).unwrap().user, "sub");
        assert_eq!(site_login(&logins, &url("https://files.example.com/dir/f")).unwrap().user, "dir");
        // A path must match on a whole segment.
        assert_eq!(site_login(&logins, &url("https://files.example.com/directory")).unwrap().user, "root");
    }

    #[test]
    fn basic_and_bearer_headers() {
        let login = SiteLogin { site: "huggingface.co".into(), user: "user".into(), password: "hf_token".into() };
        let (name, value) = authorization(Some(&login), false).unwrap();
        assert_eq!(name, "Authorization");
        assert!(value.starts_with("Basic "));
        let (_, value) = authorization(Some(&login), true).unwrap();
        assert_eq!(value, "Bearer hf_token");
        assert!(authorization(None, false).is_none());
        let blank = SiteLogin { site: "x".into(), user: "u".into(), password: "  ".into() };
        assert!(authorization(Some(&blank), true).is_none());
    }

    #[test]
    fn a_debrid_secret_never_prints_in_debug() {
        let account = DebridAccount {
            id: 1,
            secret: r#"{"kind":"token","token":"SUPERSECRET"}"#.into(),
            ..Default::default()
        };
        let shown = format!("{account:?}");
        assert!(!shown.contains("SUPERSECRET"));
        assert!(account.account().is_some());
    }

    /// #3977: a login saved for an address with a port is used for that port
    /// only; a name typed in its own script and a path with a space work.
    #[test]
    fn site_logins_match_ports_and_typed_names() {
        let login = |site: &str, address: &str| {
            let logins = vec![SiteLogin { site: site.into(), user: "me".into(), password: "1".into() }];
            site_login(&logins, &url(address)).is_some()
        };
        for (site, address) in [
            ("192.168.1.20:5001", "https://192.168.1.20:5001/a.zip"),
            ("nas.local:8080", "http://nas.local:8080/a.zip"),
            ("NAS.local:8080", "http://nas.local:8080/a.zip"),
            ("http://nas.local:8080/files", "http://nas.local:8080/files/a.zip"),
            ("http://nas.local:8080", "https://nas.local:8080/a.zip"),
            ("nas.local", "http://nas.local:8080/a.zip"),
            ("nas.local:443", "https://nas.local/a.zip"),
            ("nas.local:80", "http://nas.local/a.zip"),
            ("nas.local:21", "ftp://nas.local/a.zip"),
            ("nas.local:990", "ftps://nas.local/a.zip"),
            ("nas.local:21", "ftpes://nas.local/a.zip"),
            ("[::1]:8080", "http://[::1]:8080/a.zip"),
            ("*.corp.net:8443", "https://dl.corp.net:8443/a.zip"),
            ("bücher.example", "https://bücher.example/a.zip"),
            ("BÜCHER.example:8443", "https://bücher.example:8443/a.zip"),
            ("xn--bcher-kva.example", "https://bücher.example/a.zip"),
            ("nas.local/My files", "http://nas.local/My files/a.zip"),
            ("nas.local/Bücher/", "http://nas.local/Bücher/a.zip"),
        ] {
            assert!(login(site, address), "missed {site} for {address}");
        }
        for (site, address) in [
            ("192.168.1.20:5001", "https://192.168.1.20:9000/a.zip"),
            ("nas.local:8080", "http://nas.local/a.zip"),
            ("nas.local:443", "http://nas.local/a.zip"),
            ("nas.local:21", "ftps://nas.local/a.zip"),
            ("nas.local:99999", "http://nas.local/a.zip"),
            ("nas.local:abc", "http://nas.local/a.zip"),
            ("*", "http://nas.local/a.zip"),
            ("*.", "http://evil.example./a.zip"),
            ("nas.local:8080", "http://evil-nas.local:8080/a.zip"),
            ("nas.local:8080", "http://nas.local@evil.example:8080/a.zip"),
            ("nas.local/My files", "http://nas.local/My/a.zip"),
            ("nas.local/100%", "http://nas.local/100/a.zip"),
        ] {
            assert!(!login(site, address), "sent to another server: {site} for {address}");
        }
        // A login with the port wins over a bare site with the same path.
        let logins = vec![
            SiteLogin { site: "nas.local".into(), user: "any".into(), password: "1".into() },
            SiteLogin { site: "nas.local:8080".into(), user: "port".into(), password: "2".into() },
        ];
        assert_eq!(site_login(&logins, &url("http://nas.local:8080/a")).unwrap().user, "port");
        assert_eq!(site_login(&logins, &url("http://nas.local:9000/a")).unwrap().user, "any");
    }
}
