//! The same file handed over again by the browser under a new signed address
//! (#3107): a file host that signs each click's address anew (OneDrive, Google
//! Drive) gives every click on the same file another one, so a second click
//! while its Download File Info sheet is still open isn't a second download.

use url::{Host, Url};

/// Second-level labels under which a country's registry hands out names
/// (`example.co.uk`, `example.com.au`, `example.ne.jp`): such a name's site is
/// three labels long.
const COUNTRY_SECOND_LEVEL: [&str; 13] = [
    "co", "com", "net", "org", "gov", "edu", "ac", "or", "ne", "go", "gob", "nic", "mil",
];

/// The site `url` is of, as near as MDM tells without the public suffix list:
/// its host's registrable domain (`s118.rapidgator.net` and `rapidgator.net`
/// are `rapidgator.net`'s, `dl.example.co.uk` is `example.co.uk`'s); an
/// address by number as it is.
pub fn site(url: &Url) -> Option<String> {
    match url.host()? {
        Host::Domain(d) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            let labels: Vec<&str> = d.split('.').collect();
            let n = labels.len();
            let country =
                n >= 3 && labels[n - 1].len() == 2 && COUNTRY_SECOND_LEVEL.contains(&labels[n - 2]);
            let keep = if country { 3 } else { 2 };
            Some(labels[n.saturating_sub(keep)..].join("."))
        }
        ip => Some(ip.to_string()),
    }
}

/// What the browser hands over: its address, the name it gives the file, the
/// size its own download announced, the page it was started from.
pub struct Offer<'a> {
    pub url: &'a str,
    pub name: &'a str,
    pub size: Option<u64>,
    pub page: Option<&'a str>,
    /// From a private window: never takes another's place.
    pub private: bool,
}

/// The browser's hand-over of `url` as [`same_file`] compares downloads: None
/// for one the browser didn't hand over with a file name (Add URL, the command
/// line, a script).
pub fn offer<'a>(url: &'a str, cmd: Option<&'a mdm_ipc::Command>) -> Option<Offer<'a>> {
    let cmd = cmd?;
    let name = cmd
        .name
        .as_deref()
        .filter(|name| cmd.browser_handoff && !name.is_empty())?;
    Some(Offer {
        url,
        name,
        size: cmd.size,
        page: cmd.page_url.as_deref().filter(|page| !page.is_empty()),
        private: cmd.private,
    })
}

/// Whether two downloads the browser handed over are one file under two
/// addresses (#3107): the same site, the same name, no two different sizes,
/// both from a private window or neither. Nothing checks the bytes here, so
/// one more sign is needed: the same size known on both sides, or the same
/// host and path (only the query differs). Two files of one name from one site
/// that neither tells apart stay two downloads.
pub fn same_file(a: &Offer, b: &Offer) -> bool {
    if a.name.is_empty() || !a.name.eq_ignore_ascii_case(b.name) || a.private != b.private {
        return false;
    }
    let (Ok(a_url), Ok(b_url)) = (Url::parse(a.url), Url::parse(b.url)) else {
        return false;
    };
    let page_site = |p: Option<&str>| {
        p.and_then(|p| Url::parse(p).ok())
            .and_then(|p| site(&p))
    };
    let same_site = site(&a_url).is_some_and(|s| Some(s) == site(&b_url))
        || page_site(a.page).is_some_and(|s| Some(s) == page_site(b.page));
    if !same_site {
        return false;
    }
    match (a.size, b.size) {
        (Some(x), Some(y)) => x == y,
        _ => a_url.host() == b_url.host() && a_url.path() == b_url.path(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(name: &str, size: Option<u64>) -> mdm_ipc::Command {
        mdm_ipc::Command {
            name: Some(name.to_owned()),
            size,
            browser_handoff: true,
            page_url: Some("http://127.0.0.1:9/files/".to_owned()),
            ..Default::default()
        }
    }

    /// #3107: the same file under a new signed address is one file; another
    /// size is another file; a private window's never matches.
    #[test]
    fn the_same_file_under_a_new_signed_address() {
        let c1 = cmd("Lab.zip", Some(5_000_000));
        let c2 = cmd("lab.zip", Some(5_000_000));
        let a = offer("http://127.0.0.1:9/dl.aspx?id=7&auth=one", Some(&c1)).unwrap();
        let b = offer("http://127.0.0.1:9/dl.aspx?id=7&auth=two", Some(&c2)).unwrap();
        assert!(same_file(&a, &b));
        let other_size = cmd("Lab.zip", Some(4_000_000));
        let c = offer("http://127.0.0.1:9/dl.aspx?id=7&auth=three", Some(&other_size)).unwrap();
        assert!(!same_file(&a, &c), "another size is another file");
        // Without a size, the same host and path tell it apart from another file.
        let c1 = cmd("Lab.zip", None);
        let c2 = cmd("Lab.zip", None);
        let a = offer("https://files.example/dl/7?auth=one", Some(&c1)).unwrap();
        let b = offer("https://files.example/dl/7?auth=two", Some(&c2)).unwrap();
        let c = offer("https://files.example/dl/8?auth=two", Some(&c2)).unwrap();
        assert!(same_file(&a, &b));
        assert!(!same_file(&a, &c));
        // No browser hand-over: nothing to compare.
        assert!(offer("https://files.example/dl/7", None).is_none());
        let plain = mdm_ipc::Command::default();
        assert!(offer("https://files.example/dl/7", Some(&plain)).is_none());
    }
}
