//! Per-site rules: a pattern names a server and overrides how downloads from
//! it are made. Rules are tried in order; the first that sets a value wins.
//!
//! A pattern is `example.com`, `*.example.com`, `files*.example.net`, with an
//! optional scheme (`https://host`) and port (`host:8080`). `*` matches any
//! run of characters, dots included. Case never matters.

use serde::{Deserialize, Serialize};

/// One rule.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteRule {
    pub site: String,
    /// Connections for these sites; 0 keeps the global setting.
    pub connections: u32,
    /// User-Agent for these sites; empty keeps the engine's own.
    pub user_agent: String,
    /// Ask these sites the way a browser connects from the first request.
    pub browser_like: bool,
    /// Extra request headers (name, value), replacing ones the download has.
    pub headers: Vec<(String, String)>,
}

/// What applies to one address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub connections: Option<u32>,
    pub user_agent: Option<String>,
    pub browser_like: bool,
    pub headers: Vec<(String, String)>,
}

/// Whether `pattern` names the host of `url`.
pub fn matches(url: &str, pattern: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let pattern = pattern.trim().to_ascii_lowercase();
    let (scheme, rest) = match pattern.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, pattern.as_str()),
    };
    if scheme.is_some_and(|s| s != url.scheme()) {
        return false;
    }
    let server = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (name, port) = match server.rsplit_once(':') {
        Some((name, port))
            if !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && (!name.contains(':') || name.ends_with(']')) =>
        {
            (name, port.parse::<u16>().ok())
        }
        _ => (server, None),
    };
    let name = name.trim_end_matches('.');
    if name.is_empty() || name.len() > 1 && name.bytes().all(|b| b == b'*') {
        return false;
    }
    if port.is_some_and(|p| Some(p) != url.port_or_known_default()) {
        return false;
    }
    glob(name.as_bytes(), host.as_bytes())
}

/// `*` matches any run of bytes (none included), every other byte itself.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|b| *b == b'*')
}

/// The first matching rule sets each field; later ones fill what is unset.
pub fn for_url(rules: &[SiteRule], url: &str) -> Applied {
    let mut out = Applied::default();
    for rule in rules.iter().filter(|rule| matches(url, &rule.site)) {
        if out.connections.is_none() && rule.connections > 0 {
            out.connections = Some(rule.connections);
        }
        if out.user_agent.is_none() && !rule.user_agent.trim().is_empty() {
            out.user_agent = Some(rule.user_agent.trim().to_string());
        }
        out.browser_like |= rule.browser_like;
        for (name, value) in &rule.headers {
            if !out.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                out.headers.push((name.clone(), value.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_like_and_headers_come_from_the_first_matching_rule() {
        let rules = vec![
            SiteRule {
                site: "example.com".into(),
                browser_like: true,
                headers: vec![("X-Test".into(), "one".into())],
                ..Default::default()
            },
            SiteRule {
                site: "*.example.com".into(),
                headers: vec![("X-Test".into(), "two".into()), ("X-Other".into(), "yes".into())],
                ..Default::default()
            },
        ];
        let applied = for_url(&rules, "https://dl.example.com/a.zip");
        // The first rule doesn't match this host; only the wildcard does.
        assert!(!applied.browser_like);
        assert_eq!(applied.headers[0], ("X-Test".into(), "two".into()));
        assert_eq!(applied.headers[1], ("X-Other".into(), "yes".into()));
        let root = for_url(&rules, "https://example.com/a.zip");
        assert!(root.browser_like);
        assert_eq!(root.headers[0], ("X-Test".into(), "one".into()));
    }

    #[test]
    fn patterns_match_hosts_schemes_and_ports() {
        assert!(matches("https://example.com/a", "example.com"));
        assert!(matches("https://dl.example.com/a", "*.example.com"));
        assert!(!matches("https://example.com/a", "*.example.com"));
        assert!(matches("https://files7.example.net/a", "files*.example.net"));
        assert!(matches("http://example.com:8080/a", "example.com:8080"));
        assert!(!matches("http://example.com/a", "example.com:8080"));
        assert!(matches("http://example.com/a", "http://example.com"));
        assert!(!matches("https://example.com/a", "http://example.com"));
        assert!(!matches("https://example.com/a", "**"));
    }

    #[test]
    fn first_match_wins_per_field() {
        let rules = vec![
            SiteRule {
                site: "*.example.com".into(),
                connections: 4,
                user_agent: String::new(),
                ..Default::default()
            },
            SiteRule {
                site: "dl.example.com".into(),
                connections: 12,
                user_agent: "MyAgent".into(),
                ..Default::default()
            },
        ];
        let a = for_url(&rules, "https://dl.example.com/a");
        assert_eq!(a.connections, Some(4)); // the first rule set it
        assert_eq!(a.user_agent.as_deref(), Some("MyAgent")); // the second filled it

        let b = for_url(&rules, "https://other.example.com/a");
        assert_eq!(b.connections, Some(4));
        assert_eq!(b.user_agent, None);
    }
}
