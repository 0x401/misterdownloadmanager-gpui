//! Which browsers have actually contacted us through the extension.
//!
//! The store extension sends `hello` when a browser starts it. Our native
//! helper notes that here, so the settings page can tell "installed" apart
//! from "not installed" without poking the browser's own extension store.

use crate::store::data_dir;
use std::path::PathBuf;

const FILE: &str = "extension-seen";

fn path() -> PathBuf {
    data_dir().join(FILE)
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

/// Every browser that has contacted us, as `(name, version)`.
pub fn browsers() -> Vec<(String, String)> {
    read_lines()
        .into_iter()
        .map(|line| match line.split_once('\t') {
            Some((name, version)) => (name.to_string(), version.to_string()),
            None => (line, String::new()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
