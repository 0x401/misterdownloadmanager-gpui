//! The same file handed over again by the browser under a new signed address
//! (#3107): a file host that signs each click's address anew (OneDrive, Google
//! Drive) gives every click on the same file another one, so a second click
//! while its Download File Info sheet is still open isn't a second download.

use url::{Host, Url};

use crate::task::{Status, Task};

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

/// The sites whose addresses expire and whose failures wait for a fresh one
/// on their own (Rapidgator: `rapidgator.net`, `rg.to`; as the engine's
/// `sites::expiring`). Another site's download waits only when the user chose
/// Refresh download address.
pub fn expiring_site(url: &Url) -> bool {
    matches!(site(url).as_deref(), Some("rapidgator.net" | "rg.to"))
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

/// Whether a Refresh download address window may check the download's own
/// unchanged address again (#4102): a plain HTTP(S) file download. A form
/// needs more than its address, and a video, gallery, torrent or aria2 job
/// has its own way of refreshing.
pub fn can_recheck(task: &Task) -> bool {
    let scheme = Url::parse(&task.source).ok().map(|u| u.scheme().to_owned());
    task.video_id.is_none()
        && !task.is_video_group()
        && task.gallery_id.is_none()
        && task.torrent_id.is_none()
        && task.torrent_hash.is_none()
        && task.aria2_gid.is_none()
        && task.post.is_none()
        && matches!(scheme.as_deref(), Some("http" | "https"))
}

/// How well `task` matches the offer as a download waiting for a new address:
/// None when it can't be the same file (another name, another size, a private
/// window's); else 2 for the same name and size, 1 for the same name with a
/// size not known on one side.
fn waiting_match(task: &Task, offer: &Offer, offer_url: &Url) -> Option<u8> {
    let old = Url::parse(&task.source).ok()?;
    let waiting = task.waits_for_address
        && !task.status.is_active()
        && task.status != Status::Done
        && task.video_id.is_none()
        && !task.is_video_group()
        && task.gallery_id.is_none()
        && task.torrent_id.is_none()
        && task.aria2_gid.is_none()
        && !task.private
        && !offer.private;
    if !waiting {
        return None;
    }
    let page_site = |p: Option<&str>| p.and_then(|p| Url::parse(p).ok()).and_then(|p| site(&p));
    let same_site = site(&old).is_some_and(|s| Some(s) == site(offer_url))
        || page_site(task.referer.as_deref()).is_some_and(|s| Some(s) == page_site(offer.page));
    if !same_site {
        return None;
    }
    let size = match (task.size, offer.size) {
        (Some(a), Some(b)) if a != b => return None,
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    let name = !offer.name.is_empty() && task.name.eq_ignore_ascii_case(offer.name);
    match (name, size) {
        (true, true) => Some(2),
        (true, false) => Some(1),
        (false, _) => None,
    }
}

/// The download waiting for a new address that `offer` is for: the best match
/// (same name and size before the name alone), the newest of equals. None:
/// the offer is a download of its own (#1744). The same address belongs to
/// the duplicate check unless a Refresh window is open for that row and its
/// address can be checked again (#4102); that exact row is preferred to
/// another waiting for a similar file.
pub fn waiting_for(
    tasks: &[Task],
    offer: &Offer,
    refreshing: impl Fn(u64) -> bool,
) -> Option<u64> {
    let url = Url::parse(offer.url).ok()?;
    tasks
        .iter()
        .filter_map(|task| {
            let confidence = waiting_match(task, offer, &url)?;
            let same = task.source == offer.url;
            if same && !(can_recheck(task) && refreshing(task.id)) {
                return None;
            }
            Some((same, confidence, task.id))
        })
        .max()
        .map(|(_, _, id)| id)
}

/// A copied `url` may well be waiting download `task`'s new link (#1744): from
/// the download's site or its page's, or under its file name.
pub fn maybe_same_file(task: &Task, url: &Url) -> bool {
    let Ok(old) = Url::parse(&task.source) else {
        return false;
    };
    let same = |a: &Url, b: &Url| site(a).is_some() && site(a) == site(b);
    let page = task.referer.as_deref().and_then(|p| Url::parse(p).ok());
    same(url, &old)
        || page.is_some_and(|p| same(url, &p))
        || mdm_engine::naming::file_name(None, url) == task.name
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

    /// #1744: the browser's next download of the same file is the waiting
    /// download's new address; another file or site is its own download.
    #[test]
    fn the_same_file_from_the_same_site_is_the_waiting_download() {
        let mut task = Task::new(1, "Lab.Archive.part1.rar", "/downloads");
        task.source = "https://s118.rapidgator.net/download/0f3c9a2e-6b1d-4c8e-9a7f-2d5b8e1c4a60".into();
        task.size = Some(3_270_000_000);
        task.status = Status::Failed;
        task.referer = Some("https://rapidgator.net/file/6e2d0c8a3a7b4f1e9d5c2b1a0f9e8d7c/a.rar.html".into());
        task.waits_for_address = true;
        let tasks = vec![task];
        let new = "https://s93.rapidgator.net/download/7a1e4b9c-2f3d-4e5a-8b6c-9d0e1f2a3b4c";
        for (name, size) in [
            ("Lab.Archive.part1.rar", Some(3_270_000_000)),
            ("lab.archive.PART1.rar", None),
        ] {
            let o = Offer {
                url: new,
                name,
                size,
                page: Some("https://rapidgator.net/file/6e2d0c8a3a7b4f1e9d5c2b1a0f9e8d7c/a.rar.html"),
                private: false,
            };
            assert_eq!(waiting_for(&tasks, &o, |_| false), Some(1), "{name} {size:?}");
        }
        // Another size or name is another file; another site too.
        for (name, size) in [
            ("Lab.Archive.part1.rar", Some(3_269_999_999)),
            ("Lab.Archive.part2.rar", None),
            ("", None),
        ] {
            let o = Offer {
                url: new,
                name,
                size,
                page: Some("https://rapidgator.net/file/6e2d0c8a3a7b4f1e9d5c2b1a0f9e8d7c/a.rar.html"),
                private: false,
            };
            assert_eq!(waiting_for(&tasks, &o, |_| false), None, "{name} {size:?}");
        }
        let other = Offer {
            url: "https://files.example.com/Lab.Archive.part1.rar",
            name: "Lab.Archive.part1.rar",
            size: Some(3_270_000_000),
            page: None,
            private: false,
        };
        assert_eq!(waiting_for(&tasks, &other, |_| false), None);
        // A private window's never takes the row's place.
        let mut private = tasks.clone();
        private[0].private = true;
        let o = Offer {
            url: new,
            name: "Lab.Archive.part1.rar",
            size: Some(3_270_000_000),
            page: None,
            private: false,
        };
        assert_eq!(waiting_for(&private, &o, |_| false), None);
    }

    #[test]
    fn only_expiring_sites_wait_on_their_own() {
        for u in [
            "https://s118.rapidgator.net/download/x",
            "https://rg.to/file/x",
        ] {
            assert!(expiring_site(&Url::parse(u).unwrap()), "{u}");
        }
        assert!(!expiring_site(&Url::parse("https://files.example/x").unwrap()));
        assert!(!expiring_site(&Url::parse("https://rapidgator.net.evil.test/x").unwrap()));
    }

    #[test]
    fn a_copied_link_may_be_the_same_file() {
        let mut task = Task::new(1, "pack.zip", "/downloads");
        task.source = "https://s1.files.example/dl/pack.zip?sig=old".into();
        task.referer = Some("https://www.example.org/get/pack".into());
        assert!(maybe_same_file(
            &task,
            &Url::parse("https://s2.files.example/dl/x?sig=new").unwrap()
        ));
        assert!(maybe_same_file(
            &task,
            &Url::parse("https://cdn.example.org/a/b?t=1").unwrap()
        ));
        assert!(maybe_same_file(
            &task,
            &Url::parse("https://cdn.other.test/pack.zip").unwrap()
        ));
        assert!(!maybe_same_file(
            &task,
            &Url::parse("https://news.other.test/story.html").unwrap()
        ));
    }

    /// #4102: a stable address may be checked again from an open Refresh
    /// window; only an HTTP(S) file download can, and the same row wins over
    /// another waiting for a similar file.
    #[test]
    fn an_open_refresh_window_rechecks_its_own_address() {
        let mut waiting_task = Task::new(1, "Lab.Archive.part1.rar", "/downloads");
        waiting_task.source = "https://files.example/dl/pack.rar?sig=old".into();
        waiting_task.size = Some(3_270_000_000);
        waiting_task.status = Status::Failed;
        waiting_task.waits_for_address = true;
        assert!(can_recheck(&waiting_task));

        let mut form = waiting_task.clone();
        form.id = 2;
        form.post = Some("file=7".into());
        assert!(!can_recheck(&form));
        let mut video = waiting_task.clone();
        video.id = 2;
        video.video_id = Some(7);
        assert!(!can_recheck(&video));

        let mut other = waiting_task.clone();
        other.id = 2;
        other.source = "https://files.example/dl/pack.rar?sig=other".into();
        let tasks = [waiting_task.clone(), other];
        let offer = Offer {
            url: &waiting_task.source,
            name: "Lab.Archive.part1.rar",
            size: Some(3_270_000_000),
            page: None,
            private: false,
        };
        // The same address matches only with a Refresh window open for that row.
        assert_eq!(waiting_for(&tasks, &offer, |_| false), Some(2));
        assert_eq!(waiting_for(&tasks, &offer, |id| id == 1), Some(1));
        // A form is still refused: checking its address with a GET means nothing.
        let forms = [form];
        assert_eq!(waiting_for(&forms, &offer, |_| true), None);
    }
}
