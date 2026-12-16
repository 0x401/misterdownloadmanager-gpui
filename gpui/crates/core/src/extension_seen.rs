//! Which browsers have actually contacted us through the extension.
//!
//! The store extension sends `hello` when a browser starts it. The original's
//! native host notes that in the shared data folder, so the settings page can
//! tell "installed" apart from "not installed" without poking the browser's
//! own extension store. The file and its format belong to `mdm_ipc::extension`;
//! this module only adds the GPUI helper's diagnostic notes beside it.

use crate::store::data_dir;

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

/// Called by the native helper when the extension says hello: the shared
/// `extension-seen` record (`mdm_ipc::extension::mark_seen`).
pub fn mark(browser: Option<&str>, version: Option<&str>) {
    let browser = browser.unwrap_or("").trim();
    if browser.is_empty() {
        return;
    }
    mdm_ipc::extension::mark_seen(browser, version.unwrap_or("").trim());
}

/// Every browser whose extension has reached the helper, as `(name, version)`:
/// the shared record the original program and its host write too.
pub fn browsers() -> Vec<(String, String)> {
    mdm_ipc::extension::seen_browsers()
}
