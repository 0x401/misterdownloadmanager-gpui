//! Categories made from `--categories` / `MDM_CATEGORIES` (#2116's cousin in
//! headless runs): `Name`, `Name:EXT1 EXT2`, or `Name:EXT1 EXT2:/folder`.
//!
//! The GPUI list keeps its six built-in categories as a type, so a custom one
//! is kept beside the settings and used where it matters most: which folder a
//! download with one of its extensions goes to. The row's category is still
//! one of the built-ins.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCategory {
    pub name: String,
    /// Lower-case extensions, without the dot.
    #[serde(default)]
    pub types: Vec<String>,
    /// The sites the category is limited to (#385; space separated, `*.a.com`),
    /// empty for every site.
    #[serde(default)]
    pub sites: String,
    /// Its own folder, when the entry gave one.
    #[serde(default)]
    pub folder: Option<PathBuf>,
}

/// The host a download came from for per-site categories (#385): the page it
/// was captured on, else its Referer, else the file's own address. A video's
/// own address is a streaming host (CDN), so the page is what "from this site"
/// means when one is known.
pub fn site_host(page: Option<&str>, referer: Option<&str>, url: &str) -> Option<String> {
    fn host_of(text: &str) -> Option<String> {
        url::Url::parse(text.trim())
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .filter(|h| !h.is_empty())
    }
    [page, referer]
        .into_iter()
        .flatten()
        .find_map(host_of)
        .or_else(|| host_of(url))
}

/// Options' Sites box as matching reads it: one host per word, without the
/// scheme, port, path or a habitual `www.` (#385).
pub fn split_sites(typed: &str) -> Vec<String> {
    typed
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|s| {
            let s = s.trim().trim_end_matches('.');
            let s = s
                .strip_prefix("https://")
                .or_else(|| s.strip_prefix("http://"))
                .unwrap_or(s);
            let host = s.split(['/', ':']).next().unwrap_or("");
            host.strip_prefix("www.").unwrap_or(host).to_ascii_lowercase()
        })
        .filter(|h| !h.is_empty())
        .collect()
}

/// A site as typed (`*.bücher.de`) in the form an address's host has: lower
/// case and, for a domain in another script, as the address spells it.
fn site_pattern(site: &str) -> String {
    let (star, base) = match site.strip_prefix("*.") {
        Some(base) => ("*.", base),
        None => ("", site),
    };
    match url::Host::parse(base) {
        Ok(url::Host::Domain(d)) => format!("{star}{d}"),
        _ => site.to_lowercase(),
    }
}

/// Whether `host` is one of the sites a category names: an exact host (`a.com`)
/// or, with a leading `*`, that host and everything under it.
pub fn site_matches(pattern: &str, host: &str) -> bool {
    let p = site_pattern(pattern.trim().trim_end_matches('.'));
    let p = p.strip_prefix("www.").unwrap_or(&p);
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h);
    match p.strip_prefix("*.") {
        Some(base) => !base.is_empty() && (h == base || h.ends_with(&format!(".{base}"))),
        None => !p.is_empty() && h == p,
    }
}

/// The category whose `types` and `sites` admit a file with this name from
/// `host`, if any (`#385`): a category limited to sites takes nothing from
/// other hosts, nor when no host is known.
pub fn for_name_at<'a>(
    categories: &'a [CustomCategory],
    name: &str,
    host: Option<&str>,
) -> Option<&'a CustomCategory> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    categories.iter().find(|c| {
        c.types.iter().any(|t| t == &ext)
            && (c.sites.trim().is_empty()
                || host.is_some_and(|h| {
                    split_sites(&c.sites)
                        .iter()
                        .any(|pattern| site_matches(pattern, h))
                }))
    })
}

/// The built-in names cannot be redefined by an environment variable.
const BUILTIN: &[&str] = &[
    "general",
    "compressed",
    "documents",
    "music",
    "programs",
    "video",
    "torrents",
    "other",
];

fn normalize_types(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter_map(|ext| {
            let ext = ext
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            (!ext.is_empty()).then_some(ext)
        })
        .collect()
}

/// Parse the comma-separated list, keeping the first definition of a name and
/// ignoring the built-ins, as upstream's headless settings do.
pub fn parse(spec: &str) -> Vec<CustomCategory> {
    let mut out: Vec<CustomCategory> = Vec::new();
    for raw in spec.split(',') {
        let entry = raw.trim();
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.splitn(3, ':');
        let name = parts.next().unwrap_or("").trim();
        if name.is_empty() || BUILTIN.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            continue;
        }
        if out.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        let types = parts.next().map(normalize_types).unwrap_or_default();
        let folder = parts
            .next()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(PathBuf::from);
        out.push(CustomCategory {
            name: name.to_owned(),
            types,
            sites: String::new(),
            folder,
        });
    }
    out
}

/// The category whose `types` contains this file's extension, if any.
pub fn for_name<'a>(categories: &'a [CustomCategory], name: &str) -> Option<&'a CustomCategory> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    categories.iter().find(|c| c.types.iter().any(|t| t == &ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_extensions_and_folders() {
        let got = parse(
            "Models, AudioBook: M4B MP3 :/srv/audio, video:/tmp/ignored, ::, Archives:7z zip:/srv/zips",
        );
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].name, "Models");
        assert!(got[0].types.is_empty());
        assert_eq!(got[1].types, vec!["m4b", "mp3"]);
        assert_eq!(got[1].folder, Some(PathBuf::from("/srv/audio")));
        assert_eq!(got[2].name, "Archives");
        assert_eq!(got[2].types, vec!["7z", "zip"]);
    }

    #[test]
    fn a_custom_category_routes_its_extension() {
        let cats = parse("Books:pdf epub:/srv/books");
        let found = for_name(&cats, "HANDBOOK.PDF").unwrap();
        assert_eq!(found.name, "Books");
        assert_eq!(found.folder, Some(PathBuf::from("/srv/books")));
        assert!(for_name(&cats, "song.mp3").is_none());
    }

    /// #385: typed sites are read as hosts; a category limited to sites takes
    /// its file types from those hosts only, and nothing without a host.
    #[test]
    fn a_category_can_be_limited_to_sites() {
        assert_eq!(
            split_sites("https://www.a.com/x  b.com:8080  *.c.com"),
            ["a.com", "b.com", "*.c.com"]
        );
        assert!(site_matches("a.com", "a.com"));
        assert!(site_matches("a.com", "www.a.com"));
        assert!(!site_matches("a.com", "x.a.com"));
        assert!(site_matches("*.a.com", "x.a.com"));
        assert!(site_matches("*.a.com", "a.com"));
        assert!(!site_matches("*.a.com", "a.com.evil"));
        let cats = vec![CustomCategory {
            name: "Clips".into(),
            types: vec!["mp4".into()],
            sites: "*.video.test".into(),
            folder: None,
        }];
        assert_eq!(
            for_name_at(&cats, "x.mp4", Some("cdn.video.test")).unwrap().name,
            "Clips"
        );
        assert!(for_name_at(&cats, "x.mp4", Some("other.test")).is_none());
        assert!(for_name_at(&cats, "x.mp4", None).is_none());
        assert_eq!(
            site_host(Some("https://page.test/watch"), Some("https://ref.test/"), "https://cdn.test/f.mp4"),
            Some("page.test".into())
        );
        assert_eq!(
            site_host(None, None, "https://cdn.test/f.mp4"),
            Some("cdn.test".into())
        );
    }
}
