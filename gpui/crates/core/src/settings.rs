//! What the program remembers about how to download.
//!
//! Small on purpose: only the settings that change what a download does are
//! here so far — where it saves, and how many connections it may open. The
//! other pages of the settings window keep their own values as they are built.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The settings' file, beside the download list.
const FILE: &str = "settings.json";

/// Connections a download may open, and what the two ends of the range mean.
pub const MIN_CONNECTIONS: u32 = 1;
pub const MAX_CONNECTIONS: u32 = 32;
pub const DEFAULT_CONNECTIONS: u32 = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where a new download saves.
    pub save_to: PathBuf,
    /// How many connections one download may open.
    pub max_connections: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_to: downloads_dir(),
            max_connections: DEFAULT_CONNECTIONS,
        }
    }
}

impl Settings {
    /// `max_connections`, kept inside the range the engine accepts.
    pub fn connections(&self) -> u32 {
        self.max_connections.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS)
    }
}

/// `~/Downloads`, the folder a first run saves to.
pub fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Downloads")
}

/// The file the settings live in.
pub fn path() -> PathBuf {
    crate::store::data_dir().join(FILE)
}

/// Reads the settings; a missing file is the defaults, and a broken one is
/// reported to the caller, which then keeps the defaults.
pub fn load_from(file: &Path) -> io::Result<Settings> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e),
    };
    serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Writes the settings the same way the list is written: beside, then renamed.
pub fn save_to(file: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(settings)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)
}

/// The settings in the data folder.
pub fn load() -> io::Result<Settings> {
    load_from(&path())
}

/// Writes the settings to the data folder.
pub fn save(settings: &Settings) -> io::Result<()> {
    save_to(&path(), settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("mdm-settings-{}", std::process::id()));
        let file = dir.join("settings.json");
        let _ = std::fs::remove_dir_all(&dir);

        let settings = Settings {
            save_to: PathBuf::from("/tmp/somewhere"),
            max_connections: 12,
        };
        save_to(&file, &settings).expect("saved");
        assert_eq!(load_from(&file).expect("loaded"), settings);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let file = std::env::temp_dir().join("mdm-settings-none/settings.json");
        let settings = load_from(&file).expect("no error");
        assert_eq!(settings.max_connections, DEFAULT_CONNECTIONS);
        assert!(settings.save_to.ends_with("Downloads"));
    }

    #[test]
    fn connections_stay_inside_the_engines_range() {
        let mut settings = Settings::default();
        settings.max_connections = 0;
        assert_eq!(settings.connections(), MIN_CONNECTIONS);
        settings.max_connections = 999;
        assert_eq!(settings.connections(), MAX_CONNECTIONS);
    }
}
