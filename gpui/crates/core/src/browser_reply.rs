//! Answers to the browser helper's questions: the popup's download list and
//! the quality menu's look-ups.
//!
//! The wire shapes are the shared `mdm_ipc::api` types (the original program
//! and the stock native host parse the same ones); this module only maps this
//! program's [`Task`] rows into them and adds the interface's wording where
//! the protocol asks for it.

pub use mdm_ipc::RECENT_MAX;
pub use mdm_ipc::api::{
    DownloadInfo, RecentActAnswer, RecentAnswer, RecentCounts, VideoChoice, VideoLookupAnswer,
    VideoNotice, VideoSubtitle, lookup, recent_filter, recent_why,
};

use crate::task::{Category, Status, Task};

/// One download in the browser popup's list, in the protocol's own shape.
pub fn download_info(task: &Task) -> DownloadInfo {
    let status = match task.status {
        Status::Queued | Status::Connecting => "Queued",
        Status::Running => "Downloading",
        Status::Paused => "Stopped",
        Status::Done => "Complete",
        Status::Failed => "Error",
    };
    let path = task.dir.join(&task.name);
    DownloadInfo {
        id: task.id,
        file: task.name.clone(),
        url: task.source.clone(),
        path: path.to_string_lossy().into_owned(),
        status: status.to_owned(),
        size: task.size,
        downloaded: task.done,
        speed: task.rate,
        added: (task.added > 0).then(|| crate::store::stamp(task.added)),
        category: category_key(task.category).to_owned(),
        error: task.error.clone(),
        left: task.size.and_then(|size| {
            (task.rate > 0 && task.done < size).then(|| (size - task.done) / task.rate)
        }),
        exists: (task.status == Status::Done).then(|| path.exists()),
        finished: None,
        kind: if task.video_id.is_some() || task.is_video_group() {
            Some("video".into())
        } else if task.gallery_id.is_some() {
            Some("gallery".into())
        } else if task.torrent_id.is_some() {
            Some("torrent".into())
        } else {
            None
        },
        redownload: task.status == Status::Done || task.status == Status::Failed,
        icon: None,
    }
}

/// The original's name for a category (`Category::key`), which the popup uses.
fn category_key(category: Category) -> &'static str {
    match category {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Programs => "Programs",
        Category::Compressed => "Compressed",
        Category::Other => "General",
    }
}

/// The popup's answer for `ask`: the shared `RecentAnswer::of` (search,
/// filter, counts, newest first, limit), with the protocol's size budget.
pub fn recent_answer(tasks: &[Task], ask: &mdm_ipc::RecentAsk, speed: u64) -> RecentAnswer {
    let rows: Vec<DownloadInfo> = tasks.iter().map(download_info).collect();
    let mut answer = RecentAnswer::of(rows, ask, speed);
    answer.fit(mdm_ipc::api::RECENT_BUDGET);
    answer
}

/// The note a look-up without a JavaScript runtime needs, in the interface's
/// language. The extension only opens links on our own site, so the help page
/// is built here the way the original program builds it.
pub fn js_runtime_notice() -> VideoNotice {
    VideoNotice {
        text: crate::i18n::t(
            "YouTube needs a JavaScript runtime to list its video qualities: install Node.js or Deno, then look it up again",
        )
        .to_owned(),
        link: crate::i18n::t("How to install one").to_owned(),
        url: js_runtime_help(crate::i18n::code()),
    }
}

/// Our help page's address for a section of the video help page, in `lang`.
/// English lives at the root, the other catalogs under their folder, as on
/// the website.
pub fn video_help(lang: &str, section: &str) -> String {
    let folder = match lang.to_ascii_lowercase().as_str() {
        "zh-hans" | "de" | "fr" | "es" | "pt-br" | "ru" | "ar" | "ja" | "ko" | "tr" | "it"
        | "id" | "vi" | "hi" | "fa" | "pl" | "uk" | "nl" | "th" | "bn" => {
            format!("/{}", lang.to_ascii_lowercase())
        }
        "pt" => "/pt-br".to_owned(),
        _ => String::new(),
    };
    format!("https://misterdownloadmanager.com{folder}/help/video.html#{section}")
}

/// Our help page's address for a JavaScript runtime, in `lang`.
pub fn js_runtime_help(lang: &str) -> String {
    video_help(lang, "javascript-runtime")
}

/// Our help page's address for how MDM updates its own helpers (#2973).
pub fn helper_updates_help(lang: &str) -> String {
    video_help(lang, "helper-updates")
}

/// The note the browser's quality menu shows when a failed look-up ran the
/// system's yt-dlp and the error looks like an outdated yt-dlp (#2973), with
/// its help page.
pub fn outdated_system_ytdlp_notice() -> VideoNotice {
    VideoNotice {
        text: crate::i18n::t(
            "Your system's yt-dlp may be out of date; MDM updates its own copy.",
        )
        .to_owned(),
        link: crate::i18n::t("How to fix it").to_owned(),
        url: helper_updates_help(crate::i18n::code()),
    }
}

/// What the browser's quality menu asks yt-dlp to look up: the stream its
/// player plays when the browser handed one over, else the page, else the
/// address itself (the original's `src`, `page`, `address` order).
pub fn lookup_target(lookup: &mdm_ipc::VideoLookup, context: &mdm_ipc::Command) -> String {
    for candidate in [
        context.final_url.as_deref(),
        context.page_url.as_deref(),
        Some(lookup.address.as_str()),
    ] {
        if let Some(value) = candidate
            && !value.is_empty()
        {
            return value.to_owned();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u64, name: &str, status: Status, error: Option<&str>) -> Task {
        let mut t = Task::new(id, name, "/tmp");
        t.status = status;
        t.error = error.map(str::to_owned);
        t.source = "https://x.test/f".into();
        t
    }

    fn ask(filter: &str, search: &str, limit: usize) -> mdm_ipc::RecentAsk {
        mdm_ipc::RecentAsk {
            filter: filter.into(),
            search: search.into(),
            limit,
            ..Default::default()
        }
    }

    #[test]
    fn recent_filters_counts_and_newest_first() {
        let tasks = vec![
            task(1, "a.zip", Status::Done, None),
            task(2, "b.mp4", Status::Running, None),
            task(3, "c.zip", Status::Failed, Some("boom".into())),
            task(4, "d.txt", Status::Queued, None),
        ];
        let all = recent_answer(&tasks, &ask("all", "", 10), 42);
        // The shared filter counts only rows actually downloading as running
        // (a queued row is not started yet).
        assert_eq!(all.counts, RecentCounts { all: 4, running: 1, done: 1, failed: 1 });
        assert_eq!(all.running, 1);
        assert_eq!(all.speed, 42);
        assert_eq!(
            all.downloads.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec![4, 3, 2, 1]
        );

        let running = recent_answer(&tasks, &ask("running", "", 10), 0);
        assert_eq!(running.downloads.len(), 1);
        assert!(running.downloads.iter().all(|d| d.status == "Downloading"));
        // Counts are for the search, before the filter is applied.
        assert_eq!(running.counts.all, 4);
    }

    #[test]
    fn answer_json_uses_the_protocols_field_names() {
        let t = Task::new(7, "clip.mp4", "/tmp");
        let info = download_info(&t);
        let json = serde_json::to_value(&info).unwrap();
        for key in ["id", "file", "url", "path", "status", "size", "downloaded", "speed",
                    "added", "category"] {
            assert!(json.get(key).is_some(), "missing field {key}");
        }
        assert!(json["added"].is_string(), "the stock host reads the stamp");

        // A row with no known time still emits the key: the stock host's
        // DownloadInfo requires it (null is fine).
        let mut unknown = Task::new(8, "no-time.bin", "/tmp");
        unknown.added = 0;
        let json = serde_json::to_value(download_info(&unknown)).unwrap();
        assert!(json["added"].is_null(), "the key is never skipped");

        let answer = recent_answer(std::slice::from_ref(&t), &ask("all", "", 10), 0);
        let json = serde_json::to_value(&answer).unwrap();
        for key in ["downloads", "counts", "running", "speed"] {
            assert!(json.get(key).is_some(), "missing field {key}");
        }
        let counts = &json["counts"];
        for key in ["all", "running", "done", "failed"] {
            assert!(counts.get(key).is_some(), "missing count {key}");
        }
    }

    #[test]
    fn lookup_answer_omits_absent_optional_fields() {
        let answer = VideoLookupAnswer {
            state: lookup::READY.into(),
            token: Some("abc".into()),
            ..Default::default()
        };
        let json = serde_json::to_value(&answer).unwrap();
        assert_eq!(json["state"], "ready");
        assert_eq!(json["token"], "abc");
        assert!(json.get("reason").is_none());
        assert!(json.get("choices").is_none());
    }

    #[test]
    fn recent_search_matches_name_or_url_and_respects_limit() {
        let tasks = vec![
            task(1, "alpha.zip", Status::Done, None),
            task(2, "beta.txt", Status::Done, None),
        ];
        let got = recent_answer(&tasks, &ask("all", "ALPHA", 10), 0);
        assert_eq!(got.downloads.len(), 1);
        assert_eq!(got.downloads[0].id, 1);
        let limited = recent_answer(&tasks, &ask("all", "", 1), 0);
        assert_eq!(limited.downloads.len(), 1);
    }

    #[test]
    fn a_lookup_prefers_the_stream_then_the_page_then_the_address() {
        let lookup = mdm_ipc::VideoLookup {
            address: "https://site.test/watch".into(),
            ..Default::default()
        };
        let mut context = mdm_ipc::Command {
            page_url: Some("https://site.test/page".into()),
            final_url: Some("https://cdn.test/v.mp4".into()),
            ..Default::default()
        };
        assert_eq!(lookup_target(&lookup, &context), "https://cdn.test/v.mp4");
        context.final_url = None;
        assert_eq!(lookup_target(&lookup, &context), "https://site.test/page");
        context.page_url = None;
        assert_eq!(lookup_target(&lookup, &context), "https://site.test/watch");
    }

    #[test]
    fn outdated_system_ytdlp_notice_links_to_the_helper_updates_section() {
        let notice = outdated_system_ytdlp_notice();
        assert_eq!(
            notice.text,
            "Your system's yt-dlp may be out of date; MDM updates its own copy."
        );
        assert!(!notice.link.is_empty());
        assert!(
            notice.url.starts_with("https://misterdownloadmanager.com/")
                && notice.url.ends_with("/help/video.html#helper-updates"),
            "{}",
            notice.url
        );
        assert_eq!(
            helper_updates_help("zh-hans"),
            "https://misterdownloadmanager.com/zh-hans/help/video.html#helper-updates"
        );
    }

    #[test]
    fn js_runtime_help_is_on_our_site_in_the_language() {
        assert_eq!(
            js_runtime_help(""),
            "https://misterdownloadmanager.com/help/video.html#javascript-runtime"
        );
        assert_eq!(
            js_runtime_help("zh-hans"),
            "https://misterdownloadmanager.com/zh-hans/help/video.html#javascript-runtime"
        );
        assert_eq!(
            js_runtime_help("pt"),
            "https://misterdownloadmanager.com/pt-br/help/video.html#javascript-runtime"
        );
    }
}