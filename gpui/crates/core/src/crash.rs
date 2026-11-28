//! A panic leaves a report beside the download list, so a problem can be
//! described without a console. The hook is installed once at startup.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::store::data_dir;

/// The folder crash reports live in.
pub fn dir() -> PathBuf {
    data_dir().join("crashes")
}

/// The newest report, if any.
pub fn latest() -> Option<PathBuf> {
    latest_in(&dir())
}

fn latest_in(folder: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext == "txt")
        })
        .collect();
    files.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    });
    files.pop()
}

/// Install the hook once. Every later panic is appended to a new report.
pub fn install() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    if INSTALLED.set(()).is_err() {
        return;
    }

    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("<unnamed>");
        let where_ = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".into());
        let payload = payload_of(info);
        let backtrace = std::backtrace::Backtrace::force_capture();

        let folder = dir();
        if let Err(why) = std::fs::create_dir_all(&folder) {
            eprintln!("could not make the crash folder: {why}");
            return;
        }
        let file = folder.join(format!(
            "crash-{}.txt",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        ));
        let mut text = String::new();
        text.push_str(crate::i18n::t("Mister Download Manager crash report"));
        text.push('\n');
        text.push_str(&crate::i18n::fmt(
            crate::i18n::t("Time: {time}"),
            &[(
                "time",
                &chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            )],
        ));
        text.push('\n');
        text.push_str(&crate::i18n::fmt(
            crate::i18n::t("Thread: {thread}\nWhere: {where}\n\n{payload}\n\n{backtrace}"),
            &[
                ("thread", &thread),
                ("where", &where_),
                ("payload", &payload),
                ("backtrace", &backtrace.to_string()),
            ],
        ));
        if let Err(why) = write_report(&file, &text) {
            eprintln!("could not write the crash report: {why}");
        }
        eprintln!("{text}");
    }));
}

fn payload_of(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn write_report(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_newest_report() {
        let dir = std::env::temp_dir().join(format!("mdm-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(latest_in(&dir).is_none());

        write_report(&dir.join("crash-old.txt"), "old").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_report(&dir.join("crash-new.txt"), "new").unwrap();
        std::fs::write(dir.join("notes.md"), "not a report").unwrap();

        let found = latest_in(&dir).expect("a report");
        assert_eq!(found.file_name().unwrap(), "crash-new.txt");
        assert_eq!(std::fs::read_to_string(found).unwrap(), "new");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
