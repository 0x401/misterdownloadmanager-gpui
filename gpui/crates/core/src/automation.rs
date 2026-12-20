//! The automation API's view of the download list.
//!
//! The IPC crate owns the wire types and the filter; this module turns the
//! interface's own [`Task`] rows into them. It has no window and no engine, so
//! the mapping is testable on its own. Pairing devices get the same answer with
//! their computer's paths and URL credentials left out.

use mdm_ipc::api::{CategoryInfo, DownloadInfo, ListAnswer, QueueInfo};

use crate::{Category, Status, Task};

/// The API's five states, the list's six collapsed the way a program expects.
pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Queued => "Queued",
        Status::Connecting | Status::Running => "Downloading",
        Status::Paused => "Stopped",
        Status::Done => "Complete",
        Status::Failed => "Error",
    }
}

/// The main queue's name, as the command line and the remote page name it.
pub const MAIN_QUEUE: &str = "Main download queue";

/// The categories the automation API knows. GPUI's own keys are lower-case
/// element ids; programs expect the upstream, English names.
const API_CATEGORIES: [(&str, &str); 7] = [
    ("General", "General"),
    ("Compressed", "Compressed"),
    ("Documents", "Documents"),
    ("Music", "Music"),
    ("Programs", "Programs"),
    ("Video", "Video"),
    ("Torrents", "Torrents"),
];

/// The category key a program sees. A torrent stays in Torrents even when its
/// file name would put an ordinary download somewhere else.
fn category_key(task: &Task) -> &'static str {
    if task.torrent_id.is_some() {
        return "Torrents";
    }
    match task.category {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Programs => "Programs",
        Category::Compressed => "Compressed",
        Category::Other => "General",
    }
}

/// A row as the API shows it. `private_view` is the paired-device case: no
/// folder on the computer, no login written into the address.
pub fn info(task: &Task, private_view: bool) -> DownloadInfo {
    let full_path = task.path();
    let path = if private_view {
        String::new()
    } else {
        full_path.to_string_lossy().into_owned()
    };
    DownloadInfo {
        id: task.id,
        file: task.name.clone(),
        url: if private_view {
            without_credentials(&task.source)
        } else {
            task.source.clone()
        },
        path,
        status: status_name(task.status).to_owned(),
        size: task.size,
        downloaded: task.done,
        speed: task.rate,
        added: Some(crate::ago(task.added)),
        category: category_key(task).to_owned(),
        error: task.error.clone(),
        left: task.size.and_then(|size| {
            (task.rate > 0 && task.done < size).then(|| (size - task.done) / task.rate)
        }),
        exists: (!private_view && task.status == Status::Done).then(|| full_path.exists()),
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

/// Drop `user:password@` from an address a paired device sees.
fn without_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let Some((_, host)) = rest.split_once('@') else {
        return url.to_owned();
    };
    format!("{scheme}://{host}")
}

/// The list answer for every row, in the list's own order; programs sort and
/// filter it with [`mdm_ipc::api::ListAnswer::filtered`].
pub fn list_answer(tasks: &[Task], private_view: bool) -> ListAnswer {
    let mut downloads: Vec<DownloadInfo> = tasks
        .iter()
        .map(|task| info(task, private_view))
        .collect();
    downloads.sort_by_key(|d| std::cmp::Reverse(d.id));
    ListAnswer {
        downloads,
        speed: tasks.iter().filter(|t| t.status.is_active()).map(|t| t.rate).sum(),
        // The GPUI shell has one run queue. Named queues are a scheduler
        // feature; exposing one keeps programs that ask for the main queue
        // working without inventing names that control nothing.
        queues: vec![QueueInfo {
            name: MAIN_QUEUE.to_owned(),
            running: true,
            ids: tasks.iter().map(|t| t.id).collect(),
        }],
        categories: API_CATEGORIES
            .iter()
            .map(|(key, name)| CategoryInfo {
                key: (*key).to_owned(),
                name: crate::i18n::t(name).to_owned(),
            })
            .collect(),
        free: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_are_the_apis_five() {
        assert_eq!(status_name(Status::Queued), "Queued");
        assert_eq!(status_name(Status::Connecting), "Downloading");
        assert_eq!(status_name(Status::Running), "Downloading");
        assert_eq!(status_name(Status::Paused), "Stopped");
        assert_eq!(status_name(Status::Done), "Complete");
        assert_eq!(status_name(Status::Failed), "Error");
    }

    #[test]
    fn a_paired_device_gets_no_local_path_or_password() {
        let mut task = Task::new(3, "a.zip", "/home/me/Downloads");
        task.source = "https://user:secret@example.test/a.zip".into();
        task.status = Status::Running;
        task.rate = 100;
        task.size = Some(1000);
        task.done = 500;
        let open = info(&task, false);
        assert_eq!(open.path, "/home/me/Downloads/a.zip");
        assert!(open.url.contains("secret"));
        assert_eq!(open.left, Some(5));
        assert_eq!(open.category, "Compressed");
        let paired = info(&task, true);
        assert!(paired.path.is_empty());
        assert_eq!(paired.url, "https://example.test/a.zip");
    }

    #[test]
    fn api_categories_use_the_upstream_names() {
        let mut task = Task::new(4, "notes.pdf", "/tmp");
        assert_eq!(info(&task, true).category, "Documents");
        task.torrent_id = Some(1);
        assert_eq!(info(&task, true).category, "Torrents");

        let answer = list_answer(&[task], true);
        let keys: Vec<_> = answer.categories.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "General",
                "Compressed",
                "Documents",
                "Music",
                "Programs",
                "Video",
                "Torrents"
            ]
        );
    }

    #[test]
    fn the_list_is_newest_first_and_offers_the_main_queue() {
        let rows = vec![
            Task::new(1, "a.zip", "/tmp"),
            Task::new(9, "b.zip", "/tmp"),
        ];
        let answer = list_answer(&rows, true);
        assert_eq!(
            answer.downloads.iter().map(|d| d.id).collect::<Vec<_>>(),
            vec![9, 1]
        );
        assert_eq!(answer.queues.len(), 1);
        assert_eq!(answer.queues[0].name, MAIN_QUEUE);
        assert_eq!(answer.queues[0].ids, vec![1, 9]);
    }
}
