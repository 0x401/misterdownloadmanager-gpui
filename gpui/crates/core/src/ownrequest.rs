//! A download's own request settings (#1778, #2429): a User-Agent, extra
//! request headers, a number of connections, a proxy and mirrors, typed in the
//! download's Connection settings window. They sit above the site rules and
//! Options, and the engine receives them when the download starts or resumes.
//!
//! The shapes and the messages are upstream's (`crates/app/src/requestedit.rs`):
//! the same JSON object in the download list (`own`), the same header lines,
//! proxy choices and mirror rules.

use serde::{Deserialize, Serialize};
use url::Url;

use mdm_ipc::siterules::{HeaderError, RESERVED_HEADERS, headers_text, parse_headers, proxy_url};

use crate::i18n::{fmt, ltr, t};
use crate::settings::{ProxyMode, ProxySettings};

/// One download's own request settings, saved as the item's `own` object.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnRequest {
    /// Sent in place of the site rule's, the browser's or Options' User-Agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Extra headers (name, value), replacing those of the same name from site
    /// rules or the browser.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    /// Its proxy: `""` none (direct), else an address; `None`: Options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// Its number of connections instead of the site's or Options' default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connections: Option<u32>,
    /// Other addresses of the same file, one per entry (#2429).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mirrors: Vec<String>,
}

impl OwnRequest {
    pub fn is_empty(&self) -> bool {
        *self == OwnRequest::default()
    }

    /// The User-Agent to send, if one is set: the box wins over a
    /// `User-Agent` header line, as upstream's `add_headers`.
    pub fn effective_agent(&self) -> Option<String> {
        self.user_agent
            .as_deref()
            .map(str::trim)
            .filter(|agent| !agent.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                self.headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
                    .map(|(_, value)| value.clone())
            })
    }

    /// Headers to add on top of the site rules': the User-Agent line (it goes
    /// to the engine's agent) and headers MDM sets itself are left out.
    pub fn extra_headers(&self) -> Vec<(String, String)> {
        self.headers
            .iter()
            .filter(|(name, _)| {
                !name.eq_ignore_ascii_case("user-agent")
                    && !RESERVED_HEADERS
                        .iter()
                        .any(|reserved| reserved.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect()
    }

    /// The proxy to use instead of the browser's or Options', if one was
    /// chosen: `Some("")` is a direct connection.
    pub fn proxy_settings(&self) -> Option<ProxySettings> {
        match self.proxy.as_deref() {
            None => None,
            Some("") => Some(ProxySettings {
                mode: ProxyMode::None,
                ..ProxySettings::default()
            }),
            Some(addr) => Some(ProxySettings {
                mode: ProxyMode::Manual,
                url: addr.trim().to_owned(),
                http: true,
                https: true,
                ..ProxySettings::default()
            }),
        }
    }

    /// Its mirrors as the engine takes them: whole http/https addresses, each
    /// once.
    pub fn mirror_urls(&self) -> Vec<Url> {
        mirror_urls(&self.mirrors)
    }
}

/// The web addresses in a mirror list, each once; anything else is left out.
pub fn mirror_urls(mirrors: &[String]) -> Vec<Url> {
    let mut out: Vec<Url> = Vec::new();
    for word in mirrors {
        let Some(url) = parse_mirror(word) else {
            continue;
        };
        if !out.contains(&url) {
            out.push(url);
        }
    }
    out
}

fn parse_mirror(word: &str) -> Option<Url> {
    Url::parse(word.trim())
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

/// The three proxy choices, in the list's order.
pub const PROXY_CHOICES: [&str; 3] = ["As in Options", "No proxy", "This proxy:"];

/// The Connection settings window's fields as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestEdit {
    pub user_agent: String,
    pub headers: String,
    pub own_conns: bool,
    pub conns: String,
    /// [`PROXY_CHOICES`]'s index.
    pub proxy: usize,
    pub proxy_addr: String,
    /// The Mirrors box, one address a line.
    pub mirrors: String,
}

impl RequestEdit {
    /// The fields from a download's own settings; its connections box starts
    /// at what it gets now (`current`).
    pub fn download(own: &OwnRequest, current: u32) -> Self {
        let (proxy, proxy_addr) = match own.proxy.as_deref() {
            None => (0, String::new()),
            Some("") => (1, String::new()),
            Some(addr) => (2, addr.to_owned()),
        };
        RequestEdit {
            user_agent: own.user_agent.clone().unwrap_or_default(),
            headers: headers_text(&own.headers),
            own_conns: own.connections.is_some(),
            conns: own.connections.unwrap_or(current).to_string(),
            proxy,
            proxy_addr,
            mirrors: own.mirrors.join("\n"),
        }
    }

    /// The fields read, or why not (translated), as upstream's `read`.
    pub fn read(&self, limit: u32) -> Result<OwnRequest, String> {
        let headers = parse_headers(&self.headers).map_err(|e| header_error(&e))?;
        let agent = self.user_agent.trim();
        if agent.chars().any(char::is_control) {
            return Err(header_error(&HeaderError::BadValue(0)));
        }
        let connections = if self.own_conns {
            match self.conns.trim().parse::<u32>() {
                Ok(n) if (1..=limit).contains(&n) => Some(n),
                _ => {
                    return Err(fmt(
                        t("The number of connections must be from 1 to {max}"),
                        &[("max", &limit.to_string())],
                    ));
                }
            }
        } else {
            None
        };
        let proxy = match self.proxy {
            1 => Some(String::new()),
            2 => match proxy_url(&self.proxy_addr) {
                Some(_) => Some(self.proxy_addr.trim().to_owned()),
                None => {
                    return Err(t(
                        "Type the proxy as host:port, http://host:port or socks5://host:port",
                    )
                    .to_owned());
                }
            },
            _ => None,
        };
        let mirrors = parse_mirrors(&self.mirrors)?;
        Ok(OwnRequest {
            user_agent: (!agent.is_empty()).then(|| agent.to_owned()),
            headers,
            proxy,
            connections,
            mirrors,
        })
    }
}

/// The Mirrors box read: one whole http/https address a word (lines or spaces
/// apart them), each once; or why not (translated), as upstream's
/// `parse_mirrors`.
pub fn parse_mirrors(typed: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for word in typed.split_whitespace() {
        let Some(url) = parse_mirror(word) else {
            return Err(fmt(
                t("Not a web address: {address} (type each mirror whole, from https://)"),
                &[("address", &ltr(word))],
            ));
        };
        let text = url.to_string();
        if !out.contains(&text) {
            out.push(text);
        }
    }
    Ok(out)
}

/// A header line's problem, in upstream's words.
fn header_error(e: &HeaderError) -> String {
    let (line, text) = match e {
        HeaderError::NoColon(n) => (*n, t("Line {line}: write a header as Name: value")),
        HeaderError::BadName(n) => (
            *n,
            t("Line {line}: a header's name has letters, digits and dashes only"),
        ),
        HeaderError::BadValue(n) => (
            *n,
            t("Line {line}: the value has a character a header can't hold"),
        ),
        HeaderError::Reserved(n, name) => {
            return fmt(
                t("Line {line}: Mister Download Manager sets {name} itself"),
                &[("line", &n.to_string()), ("name", name)],
            );
        }
    };
    if line == 0 {
        return t("The User-Agent has a character a header can't hold").to_owned();
    }
    fmt(text, &[("line", &line.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_settings_come_above_rules_and_options() {
        let own = OwnRequest {
            user_agent: None,
            headers: vec![
                ("User-Agent".into(), "Own/2".into()),
                ("X-Own".into(), "1".into()),
                ("Range".into(), "bytes=0-".into()),
            ],
            proxy: Some("127.0.0.1:3128".into()),
            connections: Some(500),
            mirrors: vec!["https://mirror.example.test/f.bin".into()],
        };
        assert_eq!(own.effective_agent().as_deref(), Some("Own/2"));
        let extra = own.extra_headers();
        assert_eq!(extra, vec![("X-Own".into(), "1".into())]);
        assert_eq!(
            own.proxy_settings().unwrap().mode,
            ProxyMode::Manual
        );
        assert_eq!(
            own.proxy_settings().unwrap().url,
            "127.0.0.1:3128"
        );
        let direct = OwnRequest {
            proxy: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(direct.proxy_settings().unwrap().mode, ProxyMode::None);
        assert_eq!(OwnRequest::default().proxy_settings(), None);
        assert_eq!(own.mirror_urls().len(), 1);
    }

    #[test]
    fn the_fields_read_back_what_they_were_given() {
        let own = OwnRequest {
            user_agent: Some("Mine/1".into()),
            headers: vec![("X-A".into(), "1".into())],
            proxy: Some("socks5://127.0.0.1:1080".into()),
            connections: Some(4),
            mirrors: vec![
                "https://a.example.test/f.bin".into(),
                "http://b.example.test:8080/f.bin".into(),
            ],
        };
        let edit = RequestEdit::download(&own, 8);
        assert_eq!(edit.read(32).unwrap(), own);

        let mut typed = edit.clone();
        typed.mirrors =
            "  https://a.example.test/f.bin https://a.example.test/f.bin\n\n".into();
        assert_eq!(typed.read(32).unwrap().mirrors.len(), 1, "each once");
        for bad in [
            "a.example.test/f.bin",
            "ftp://a.example.test/f.bin",
            "magnet:?xt=1",
        ] {
            typed.mirrors = bad.into();
            assert!(typed.read(32).is_err(), "{bad}");
        }

        let mut bad = edit.clone();
        bad.headers = "X-A 1".into();
        assert!(bad.read(32).is_err());
        let mut bad = edit.clone();
        bad.headers = "Range: bytes=0-".into();
        assert!(bad.read(32).is_err());
        let mut bad = edit.clone();
        bad.conns = "33".into();
        assert!(bad.read(32).is_err());
        assert!(bad.read(128).is_ok());
        let mut bad = edit.clone();
        bad.proxy_addr = "nothing here".into();
        assert!(bad.read(32).is_err());
        let mut bad = edit.clone();
        bad.user_agent = "Agent\tTab".into();
        assert!(bad.read(32).is_err());
    }

    #[test]
    fn the_json_keeps_upstreams_shape() {
        let own = OwnRequest {
            user_agent: Some("UA".into()),
            headers: vec![("X-A".into(), "1".into())],
            proxy: Some(String::new()),
            connections: Some(3),
            mirrors: vec!["https://m.example/f".into()],
        };
        let value = serde_json::to_value(&own).unwrap();
        assert_eq!(value["user_agent"], "UA");
        assert_eq!(value["proxy"], "");
        assert_eq!(value["connections"], 3);
        assert_eq!(value["mirrors"][0], "https://m.example/f");
        let back: OwnRequest = serde_json::from_value(value).unwrap();
        assert_eq!(back, own);
        let empty = serde_json::to_value(OwnRequest::default()).unwrap();
        assert_eq!(empty, serde_json::json!({}));
    }
}
