//! Categories made from `--categories` / `MDM_CATEGORIES` (#2116's cousin in
//! headless runs): `Name`, `Name:EXT1 EXT2`, or `Name:EXT1 EXT2:/folder`.
//!
//! The GPUI list keeps its six built-in categories as a type, so a custom one
//! is kept beside the settings and used where it matters most: which folder a
//! download with one of its extensions goes to. The row's category is still
//! one of the built-ins.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCategory {
    pub name: String,
    /// Lower-case extensions, without the dot.
    #[serde(default)]
    pub types: Vec<String>,
    /// Its own folder, when the entry gave one.
    #[serde(default)]
    pub folder: Option<PathBuf>,
}

/// The built-in names cannot be redefined by an environment variable.
const BUILTIN: &[&str] = &[
    "general",
    "compressed",
    "documents",
    "music",
    "programs",
    "video",
    "torrents",
    "other",
];

fn normalize_types(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter_map(|ext| {
            let ext = ext
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            (!ext.is_empty()).then_some(ext)
        })
        .collect()
}

/// Parse the comma-separated list, keeping the first definition of a name and
/// ignoring the built-ins, as upstream's headless settings do.
pub fn parse(spec: &str) -> Vec<CustomCategory> {
    let mut out: Vec<CustomCategory> = Vec::new();
    for raw in spec.split(',') {
        let entry = raw.trim();
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.splitn(3, ':');
        let name = parts.next().unwrap_or("").trim();
        if name.is_empty() || BUILTIN.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            continue;
        }
        if out.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        let types = parts.next().map(normalize_types).unwrap_or_default();
        let folder = parts
            .next()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(PathBuf::from);
        out.push(CustomCategory {
            name: name.to_owned(),
            types,
            folder,
        });
    }
    out
}

/// The category whose `types` contains this file's extension, if any.
pub fn for_name<'a>(categories: &'a [CustomCategory], name: &str) -> Option<&'a CustomCategory> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    categories.iter().find(|c| c.types.iter().any(|t| t == &ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_extensions_and_folders() {
        let got = parse(
            "Models, AudioBook: M4B MP3 :/srv/audio, video:/tmp/ignored, ::, Archives:7z zip:/srv/zips",
        );
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].name, "Models");
        assert!(got[0].types.is_empty());
        assert_eq!(got[1].types, vec!["m4b", "mp3"]);
        assert_eq!(got[1].folder, Some(PathBuf::from("/srv/audio")));
        assert_eq!(got[2].name, "Archives");
        assert_eq!(got[2].types, vec!["7z", "zip"]);
    }

    #[test]
    fn a_custom_category_routes_its_extension() {
        let cats = parse("Books:pdf epub:/srv/books");
        let found = for_name(&cats, "HANDBOOK.PDF").unwrap();
        assert_eq!(found.name, "Books");
        assert_eq!(found.folder, Some(PathBuf::from("/srv/books")));
        assert!(for_name(&cats, "song.mp3").is_none());
    }
}
