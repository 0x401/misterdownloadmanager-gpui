//! Torrent settings → a watched folder for .torrent files (#2738): every few
//! seconds MDM looks in it, and each .torrent new there (or changed since) is
//! added, with Add torrent or straight away as chosen. The files are never
//! moved, renamed or deleted: which ones were handled is kept in MDM's own
//! torrent data (`watched.json`), so a file is offered once, and again only
//! when it changes or comes back after it was gone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the folder is looked at.
pub const EVERY: Duration = Duration::from_secs(5);

/// The file in MDM's torrent data where the files handled are kept.
const FILE: &str = "watched.json";

/// A file as it was when it was handled: its size and when it last changed (seconds).
type Seen = (u64, i64);

/// The watched folder's state: which files were handled.
#[derive(Default)]
pub struct Watch {
    /// The folder they are in (another folder starts afresh).
    dir: PathBuf,
    seen: HashMap<String, Seen>,
    /// When the folder was last looked at.
    last: Option<Instant>,
    /// Read from `watched.json` once.
    loaded: bool,
}

impl Watch {
    /// The .torrent files new in `dir` (or changed since they were handled),
    /// when it is time to look (every [`EVERY`]): they count as handled from
    /// now on, kept in `state` (MDM's torrent data) when given.
    pub fn due(&mut self, dir: &Path, state: Option<&Path>, now: Instant) -> Vec<PathBuf> {
        if self.last.is_some_and(|l| now.duration_since(l) < EVERY) {
            return Vec::new();
        }
        self.last = Some(now);
        if !self.loaded {
            self.loaded = true;
            if let Some(saved) = state.and_then(|s| load(&s.join(FILE))) {
                (self.dir, self.seen) = saved;
            }
        }
        if self.dir != dir {
            self.dir = dir.to_owned();
            self.seen.clear();
        }
        let Ok(list) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let listing: Vec<(String, Seen)> = list
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let meta = e.metadata().ok()?;
                let changed = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64);
                (meta.is_file() && is_torrent(&name)).then_some((name, (meta.len(), changed)))
            })
            .collect();
        let new = self.take_new(listing);
        if !new.is_empty()
            && let Some(s) = state
        {
            save(&s.join(FILE), &self.dir, &self.seen);
        }
        new.into_iter().map(|n| dir.join(n)).collect()
    }

    /// Of a folder's .torrent files (name, size and change), those not
    /// handled as they are now; files no longer there are forgotten (back
    /// later, they are new again).
    fn take_new(&mut self, listing: Vec<(String, Seen)>) -> Vec<String> {
        self.seen
            .retain(|name, _| listing.iter().any(|(n, _)| n == name));
        let mut new = Vec::new();
        for (name, seen) in listing {
            // An empty file is one being written: looked at again next time.
            if seen.0 == 0 || seen.0 > mdm_torrent::MAX_TORRENT_FILE {
                continue;
            }
            if self.seen.get(&name) != Some(&seen) {
                self.seen.insert(name.clone(), seen);
                new.push(name);
            }
        }
        new.sort();
        new
    }
}

/// A `.torrent` file's name (any letter case).
pub fn is_torrent(name: &str) -> bool {
    name.len() > ".torrent".len() && name.to_ascii_lowercase().ends_with(".torrent")
}

fn load(file: &Path) -> Option<(PathBuf, HashMap<String, Seen>)> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let dir = PathBuf::from(v.get("dir")?.as_str()?);
    let seen = serde_json::from_value(v.get("seen")?.clone()).ok()?;
    Some((dir, seen))
}

fn save(file: &Path, dir: &Path, seen: &HashMap<String, Seen>) {
    let v = serde_json::json!({ "dir": dir.to_string_lossy(), "seen": seen });
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = std::fs::write(file, v.to_string()) {
        eprintln!("watched folder: its record could not be saved: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A .torrent saved in the folder is offered once; again when it changes,
    /// or when it comes back after it was gone; an empty one (being written)
    /// waits; other files never; the record lasts through a restart, and
    /// another folder starts afresh.
    #[test]
    fn each_torrent_saved_in_the_folder_is_offered_once() {
        let root = std::env::temp_dir().join(format!(
            "mdm-watch-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let (dir, state) = (root.join("watch"), root.join("state"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.torrent"), b"d4:infod...ee").unwrap();
        std::fs::write(dir.join("B.TORRENT"), b"d4:infod...ee").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.join("half.torrent"), b"").unwrap();
        std::fs::create_dir_all(dir.join("folder.torrent")).unwrap();
        let t0 = Instant::now();
        let mut w = Watch::default();
        let names = |v: Vec<PathBuf>| -> Vec<String> {
            v.iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            names(w.due(&dir, Some(&state), t0)),
            ["B.TORRENT", "a.torrent"]
        );
        // Too soon: not looked at.
        assert!(w.due(&dir, Some(&state), t0 + Duration::from_secs(1)).is_empty());
        // Nothing new.
        let t1 = t0 + Duration::from_secs(6);
        assert!(w.due(&dir, Some(&state), t1).is_empty());
        // The empty file has content now: offered.
        std::fs::write(dir.join("half.torrent"), b"d4:infod...ee").unwrap();
        let t2 = t1 + Duration::from_secs(6);
        assert_eq!(names(w.due(&dir, Some(&state), t2)), ["half.torrent"]);
        // Changed: offered again.
        std::fs::write(dir.join("a.torrent"), b"d4:infod...ee changed").unwrap();
        let t3 = t2 + Duration::from_secs(6);
        assert_eq!(names(w.due(&dir, Some(&state), t3)), ["a.torrent"]);
        // Gone, then back: new again.
        std::fs::remove_file(dir.join("B.TORRENT")).unwrap();
        let t4 = t3 + Duration::from_secs(6);
        assert!(w.due(&dir, Some(&state), t4).is_empty());
        std::fs::write(dir.join("B.TORRENT"), b"d4:infod...ee").unwrap();
        let t5 = t4 + Duration::from_secs(6);
        assert_eq!(names(w.due(&dir, Some(&state), t5)), ["B.TORRENT"]);
        // After a restart the same folder's files are known...
        let mut again = Watch::default();
        let t6 = t5 + Duration::from_secs(6);
        assert!(again.due(&dir, Some(&state), t6).is_empty());
        // ...and another folder starts afresh.
        let other = root.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("c.torrent"), b"d4:infod...ee").unwrap();
        let t7 = t6 + Duration::from_secs(6);
        assert_eq!(
            names(again.due(&other, Some(&state), t7)),
            ["c.torrent"]
        );
    }
}
