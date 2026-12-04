//! Which browsers have actually contacted us through the extension.
//!
//! The store extension sends `hello` when a browser starts it. The original's
//! native host notes that in the shared data folder, so the settings page can
//! tell "installed" apart from "not installed" without poking the browser's
//! own extension store.

use crate::store::data_dir;
use std::path::PathBuf;

const FILE: &str = "extension-seen";

fn path() -> PathBuf {
    data_dir().join(FILE)
}

/// A short note from the helper, for diagnosing a browser that says it cannot
/// connect. Written to our data folder, never to stdout (which belongs to the
/// Native Messaging protocol).
pub fn note(message: &str) {
    let path = data_dir().join("host-last.txt");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, message);
}

/// Append one line to the helper's trace, for working out which extension
/// message created a task. Capped so a busy browser can't fill the disk.
pub fn trace(line: &str) {
    let path = data_dir().join("host-trace.log");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    use std::io::Write as _;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{}", line.replace('\n', " "));
    }
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > 1024 * 1024
    {
        let _ = std::fs::remove_file(&path);
    }
}

/// Called by the native helper when the extension says hello.
pub fn mark(browser: Option<&str>, version: Option<&str>) {
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let browser = browser.unwrap_or("").trim();
    let version = version.unwrap_or("").trim();
    let entry = if version.is_empty() {
        browser.to_string()
    } else {
        format!("{browser}\t{version}")
    };
    let mut lines = read_lines();
    if !browser.is_empty() {
        lines.retain(|line| !line.starts_with(&format!("{browser}\t")) && line != browser);
        lines.push(entry);
    }
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

fn read_lines() -> Vec<String> {
    std::fs::read_to_string(path()).ok()
        .map(|text| {
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| line.to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Every browser whose extension has reached the helper, as `(name, version)`.
/// Both programs use the same data folder and the same native host, so there
/// is only one file of notes to read.
pub fn browsers() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for text in read_lines() {
        let (name, version) = match text.split_once('\t') {
            Some((name, version)) => (name.to_string(), version.to_string()),
            None => (text, String::new()),
        };
        if let Some(entry) = out.iter_mut().find(|(n, _)| n == &name) {
            if version > entry.1 {
                entry.1 = version;
            }
        } else {
            out.push((name, version));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_browser_and_version() {
        let entry = "Google Chrome\t1.2.3";
        match entry.split_once('\t') {
            Some((b, v)) => {
                assert_eq!(b, "Google Chrome");
                assert_eq!(v, "1.2.3");
            }
            None => panic!("no tab"),
        }
    }
}
