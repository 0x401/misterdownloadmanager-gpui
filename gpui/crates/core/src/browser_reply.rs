//! Answers to the browser helper's questions: the popup's download list and
//! the quality menu's look-ups.
//!
//! The JSON field names match the original program's `mdm-ipc` protocol, so
//! an unmodified extension and native host accept them. The data stays ours:
//! a [`crate::Task`] becomes a [`DownloadInfo`] here, with no UI or windowing.

use serde::Serialize;

use crate::task::{Status, Task};

/// The most downloads the popup is answered with.
pub const RECENT_MAX: usize = 200;

/// One download in the browser popup's list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DownloadInfo {
    pub id: u64,
    pub file: String,
    pub url: String,
    pub path: String,
    pub status: &'static str,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub speed: u64,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl From<&Task> for DownloadInfo {
    fn from(task: &Task) -> Self {
        let status = match task.status {
            Status::Queued | Status::Connecting => "Queued",
            Status::Running => "Downloading",
            Status::Paused => "Stopped",
            Status::Done => "Complete",
            Status::Failed => "Error",
        };
        Self {
            id: task.id,
            file: task.name.clone(),
            url: task.source.clone(),
            path: task.dir.join(&task.name).to_string_lossy().into_owned(),
            status,
            size: task.size,
            downloaded: task.done,
            speed: task.rate,
            category: format!("{:?}", task.category).to_lowercase(),
            error: task.error.clone(),
        }
    }
}

/// Which filter a download with this status belongs to, besides `all`.
pub fn recent_filter(status: &str) -> Option<&'static str> {
    match status {
        "Downloading" | "Queued" => Some("running"),
        "Complete" => Some("done"),
        "Error" => Some("failed"),
        _ => None,
    }
}

/// Counts of the downloads matching the popup's search, per filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RecentCounts {
    pub all: usize,
    pub running: usize,
    pub done: usize,
    pub failed: usize,
}

/// The popup's answer: newest matching downloads, the filter counts, and the
/// current total speed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RecentAnswer {
    pub downloads: Vec<DownloadInfo>,
    pub counts: RecentCounts,
    pub running: usize,
    pub speed: u64,
}

impl RecentAnswer {
    /// Build the answer for `ask` from a list of tasks (any order) and the
    /// total speed in bytes per second.
    pub fn of(tasks: &[Task], filter: &str, search: &str, limit: usize, speed: u64) -> Self {
        let rows: Vec<DownloadInfo> = tasks.iter().map(DownloadInfo::from).collect();
        let words: Vec<String> = search
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let found = |d: &DownloadInfo| {
            let (file, url) = (d.file.to_lowercase(), d.url.to_lowercase());
            words.iter().all(|w| file.contains(w) || url.contains(w))
        };
        let running = rows
            .iter()
            .filter(|d| recent_filter(d.status) == Some("running"))
            .count();
        let mut matching: Vec<DownloadInfo> = rows.into_iter().filter(found).collect();
        let mut counts = RecentCounts {
            all: matching.len(),
            ..Default::default()
        };
        for d in &matching {
            match recent_filter(d.status) {
                Some("running") => counts.running += 1,
                Some("done") => counts.done += 1,
                Some("failed") => counts.failed += 1,
                _ => {}
            }
        }
        if matches!(filter, "running" | "done" | "failed") {
            matching.retain(|d| recent_filter(d.status) == Some(filter));
        }
        matching.sort_by_key(|d| std::cmp::Reverse(d.id));
        matching.truncate(limit.min(RECENT_MAX));
        Self {
            downloads: matching,
            counts,
            running,
            speed,
        }
    }
}

/// The answer to one of the popup's buttons.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecentActAnswer {
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
}

impl RecentActAnswer {
    pub fn done() -> Self {
        Self { done: true, why: None }
    }

    pub fn not(why: &'static str) -> Self {
        Self { done: false, why: Some(why) }
    }
}

/// Why a popup action could not be done.
pub mod recent_why {
    pub const GONE: &str = "gone";
    pub const MISSING: &str = "missing";
    pub const RUNNING: &str = "running";
    pub const CANT: &str = "cant";
    pub const UNSUPPORTED: &str = "unsupported";
    pub const FAILED: &str = "failed";
    pub const UNKNOWN: &str = "unknown";
}

/// The states a browser quality-menu look-up can be in.
pub mod lookup {
    pub const PENDING: &str = "pending";
    pub const READY: &str = "ready";
    pub const FAILED: &str = "failed";
    pub const LIST: &str = "list";
    pub const GONE: &str = "gone";
    pub const BUSY: &str = "busy";
    pub const STARTED: &str = "started";
    pub const USE_WINDOW: &str = "use-window";

    pub const NO_YTDLP: &str = "no-ytdlp";
    pub const NO_CHOICES: &str = "no-choices";
    pub const ERROR: &str = "error";
}

/// One quality offered in the browser menu.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VideoChoice {
    pub label: String,
    pub ext: String,
    pub size: Option<u64>,
    pub audio: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub approx: bool,
}

/// The answer to a quality-menu question.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VideoLookupAnswer {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<VideoChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The envelope our extension reads. It expects the answer nested under the
/// name of the question (`recent`, `act`, `lookup`) plus an `ok` flag, so wrap
/// each answer here rather than adding a translation layer in the helper.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecentReply {
    pub ok: bool,
    pub recent: RecentAnswer,
}

impl From<RecentAnswer> for RecentReply {
    fn from(answer: RecentAnswer) -> Self {
        Self { ok: true, recent: answer }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecentActReply {
    pub ok: bool,
    pub act: RecentActAnswer,
}

impl From<RecentActAnswer> for RecentActReply {
    fn from(answer: RecentActAnswer) -> Self {
        Self { ok: answer.done, act: answer }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VideoReply {
    pub ok: bool,
    pub lookup: VideoLookupAnswer,
}

impl From<VideoLookupAnswer> for VideoReply {
    fn from(answer: VideoLookupAnswer) -> Self {
        Self { ok: true, lookup: answer }
    }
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

    #[test]
    fn recent_filters_counts_and_newest_first() {
        let tasks = vec![
            task(1, "a.zip", Status::Done, None),
            task(2, "b.mp4", Status::Running, None),
            task(3, "c.zip", Status::Failed, Some("boom".into())),
            task(4, "d.txt", Status::Queued, None),
        ];
        let all = RecentAnswer::of(&tasks, "all", "", 10, 42);
        assert_eq!(all.counts, RecentCounts { all: 4, running: 2, done: 1, failed: 1 });
        assert_eq!(all.running, 2);
        assert_eq!(all.speed, 42);
        assert_eq!(
            all.downloads.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec![4, 3, 2, 1]
        );

        let running = RecentAnswer::of(&tasks, "running", "", 10, 0);
        assert_eq!(running.downloads.len(), 2);
        assert!(running.downloads.iter().all(|d| d.status == "Downloading" || d.status == "Queued"));
        // Counts are for the search, before the filter is applied.
        assert_eq!(running.counts.all, 4);
    }

    #[test]
    fn answer_json_uses_the_protocols_field_names() {
        let t = Task::new(7, "clip.mp4", "/tmp");
        let info = DownloadInfo::from(&t);
        let json = serde_json::to_value(&info).unwrap();
        for key in ["id", "file", "url", "path", "status", "size", "downloaded", "speed", "category"] {
            assert!(json.get(key).is_some(), "missing field {key}");
        }

        let answer = RecentAnswer::of(std::slice::from_ref(&t), "all", "", 10, 0);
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
    fn replies_nest_the_answer_under_the_questions_name() {
        let t = Task::new(1, "a.zip", "/tmp");
        let recent = RecentReply::from(RecentAnswer::of(std::slice::from_ref(&t), "all", "", 10, 0));
        let json = serde_json::to_value(&recent).unwrap();
        assert_eq!(json["ok"], true);
        assert!(json["recent"]["downloads"].is_array());
        assert!(json["recent"]["counts"]["all"].is_number());

        let act = RecentActReply::from(RecentActAnswer::done());
        let json = serde_json::to_value(&act).unwrap();
        assert_eq!(json["ok"], true);
        assert_eq!(json["act"]["done"], true);

        let lookup = VideoReply::from(VideoLookupAnswer {
            state: lookup::PENDING.into(),
            ..Default::default()
        });
        let json = serde_json::to_value(&lookup).unwrap();
        assert_eq!(json["ok"], true);
        assert_eq!(json["lookup"]["state"], "pending");
    }

    #[test]
    fn recent_search_matches_name_or_url_and_respects_limit() {
        let tasks = vec![
            task(1, "alpha.zip", Status::Done, None),
            task(2, "beta.txt", Status::Done, None),
        ];
        let got = RecentAnswer::of(&tasks, "all", "ALPHA", 10, 0);
        assert_eq!(got.downloads.len(), 1);
        assert_eq!(got.downloads[0].id, 1);
        let limited = RecentAnswer::of(&tasks, "all", "", 1, 0);
        assert_eq!(limited.downloads.len(), 1);
    }
}
