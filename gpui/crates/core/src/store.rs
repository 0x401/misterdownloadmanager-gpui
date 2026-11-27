//! The download list, kept between runs.
//!
//! One JSON file in the platform's application-support folder. Everything a
//! row needs to come back is written; what a run only knows while it runs (the
//! rate, the open connections) is not — a restarted program shows a download
//! that was moving as paused, which is what it is.

use std::io;
use std::path::{Path, PathBuf};

use crate::task::{Status, Task};

/// The file's name inside the data folder.
const FILE: &str = "downloads.json";

/// A `data` folder beside the executable turns this into a portable copy:
/// the list, the settings and the single-instance socket all live there, so
/// the whole program can be carried on a USB stick. Decided once at startup.
pub fn portable_dir() -> Option<PathBuf> {
    static PORTABLE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PORTABLE
        .get_or_init(|| {
            let dir = std::env::current_exe().ok()?.parent()?.join("data");
            if !dir.is_dir() {
                return None;
            }
            let probe = dir.join(".write-test");
            let writable = std::fs::write(&probe, b"").is_ok();
            let _ = std::fs::remove_file(&probe);
            writable.then_some(dir)
        })
        .clone()
}

/// Where the list lives: a portable copy's `data` folder when there is one,
/// else the platform's application-support folder under this program's name.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = portable_dir() {
        return dir;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = home {
            return home.join("Library/Application Support/misterdownloadmanager-gpui");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            return appdata.join("misterdownloadmanager-gpui");
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Some(data) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
            return data.join("misterdownloadmanager-gpui");
        }
        if let Some(home) = home {
            return home.join(".local/share/misterdownloadmanager-gpui");
        }
    }
    PathBuf::from(".")
}

/// The list's file.
pub fn path() -> PathBuf {
    data_dir().join(FILE)
}

/// Reads the list. A file that isn't there is an empty list; one that doesn't
/// parse is an error the caller reports and then ignores (the program starts
/// empty rather than not at all).
pub fn load_from(file: &Path) -> io::Result<Vec<Task>> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut rows: Vec<Task> = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    for row in &mut rows {
        // Nothing is running in a program that just started.
        if !row.status.is_settled() && row.status != Status::Queued {
            row.status = Status::Paused;
        }
        row.rate = 0;
        row.connections = 0;
    }
    Ok(rows)
}

/// Writes the list, creating its folder if it isn't there. Written to a
/// neighbouring file and renamed, so a crash mid-write never leaves half a list.
pub fn save_to(file: &Path, rows: &[Task]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(rows)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)
}

/// The list in the data folder.
pub fn load() -> io::Result<Vec<Task>> {
    load_from(&path())
}

/// Writes the list to the data folder.
pub fn save(rows: &[Task]) -> io::Result<()> {
    save_to(&path(), rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{Category, Task};

    #[test]
    fn a_list_survives_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("mdm-store-{}", std::process::id()));
        let file = dir.join("downloads.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut one = Task::new(7, "a.iso", "/tmp");
        one.size = Some(1_000);
        one.done = 400;
        one.status = Status::Done;
        one.host = "example.com".into();

        save_to(&file, &[one.clone()]).expect("saved");
        let back = load_from(&file).expect("loaded");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].id, 7);
        assert_eq!(back[0].name, "a.iso");
        assert_eq!(back[0].done, 400);
        assert_eq!(back[0].status, Status::Done);
        assert_eq!(back[0].category, Category::Compressed);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_was_running_comes_back_paused() {
        let dir = std::env::temp_dir().join(format!("mdm-store-run-{}", std::process::id()));
        let file = dir.join("downloads.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut running = Task::new(1, "b.mkv", "/tmp");
        running.status = Status::Running;
        running.rate = 1234;
        running.connections = 8;

        save_to(&file, &[running]).expect("saved");
        let back = load_from(&file).expect("loaded");
        assert_eq!(back[0].status, Status::Paused);
        assert_eq!(back[0].rate, 0);
        assert_eq!(back[0].connections, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_is_an_empty_list() {
        let file = std::env::temp_dir().join("mdm-store-none/nothing.json");
        assert!(load_from(&file).expect("no error").is_empty());
    }
}
