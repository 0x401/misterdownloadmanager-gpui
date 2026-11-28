//! Packs the interface's translation catalogs into the library.
//!
//! The texts are craft-i18n catalogs (`i18n/<locale>.tsv` in the repository
//! root), the same files the egui interface embeds (D-019): every English text
//! of the UI with its translation, one row per text. Two sets go in:
//!
//! - the shared catalogs, `i18n/` at the repository root: the suite's, synced
//!   from upstream and never edited here;
//! - this interface's own rows, `gpui/i18n/`: the texts the rewritten UI says
//!   that the egui one never did. craft-i18n looks a text up in the app's
//!   catalog first and in the shared one after, so an own row overrides a
//!   shared row for the same English and no upstream sync can lose it.
//!
//! All of it lands in `OUT_DIR/catalogs.br`, one brotli stream (quality 11:
//! 12 MB of text in about a megabyte, about 10 ms to unpack at start), and
//! `OUT_DIR/catalogs.rs`, each locale's code and its two ranges in the packed
//! text. translators' comments (`#`) are more than half of the text and
//! craft-i18n skips them unread, so they are blanked — each kept as an empty
//! line, so a problem's "line N" still points into the catalog file.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // The suite's catalogs: shared with the egui interface, synced from upstream.
    let shared_dir = manifest.join("../../../i18n");
    // This interface's own rows (`gpui/i18n/<locale>.tsv`).
    let own_dir = manifest.join("../../i18n");

    let mut text = String::new();
    let mut codes: Vec<String> = Vec::new();
    let mut spans: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    for path in tsv_files(&shared_dir) {
        let Some(code) = locale(&path) else {
            continue;
        };
        // `en.tsv` is the list of the source texts (for translators, and for
        // the checks that every row is used); English needs no catalog at run
        // time. `languages.tsv` is the list of languages, not a catalog.
        if code == "en" || code == "languages" {
            continue;
        }
        let start = text.len();
        text.push_str(&rows(&path));
        let end = text.len();
        codes.push(code);
        spans.push((start, end, 0, 0));
    }

    for path in tsv_files(&own_dir) {
        let Some(code) = locale(&path) else {
            continue;
        };
        let found = rows(&path);
        match codes.iter().position(|c| *c == code) {
            Some(at) => {
                let span = &mut spans[at];
                span.2 = text.len();
                text.push_str(&found);
                span.3 = text.len();
            }
            None => {
                // A language the suite has no catalog for: this interface's
                // rows alone, everything else English.
                let start = text.len();
                text.push_str(&found);
                codes.push(code);
                spans.push((start, start, start, text.len()));
            }
        }
    }

    if codes.is_empty() {
        warnings.push(format!("no catalogs found in {}", shared_dir.display()));
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let params = brotli::enc::BrotliEncoderParams {
        quality: 11,
        lgwin: 24,
        size_hint: text.len(),
        ..Default::default()
    };
    let mut packed = Vec::new();
    brotli::BrotliCompress(&mut text.as_bytes(), &mut packed, &params)
        .expect("packing the catalogs");
    std::fs::write(out_dir.join("catalogs.br"), packed).expect("writing catalogs.br");

    let table: Vec<String> = codes
        .iter()
        .zip(&spans)
        .map(|(code, (a, b, c, d))| format!("    ({code:?}, {a}, {b}, {c}, {d}),"))
        .collect();
    std::fs::write(
        out_dir.join("catalogs.rs"),
        format!("&[\n{}\n]\n", table.join("\n")),
    )
    .expect("writing catalogs.rs");

    for w in warnings {
        println!("cargo:warning={w}");
    }
}

/// Every `*.tsv` in `dir`, by name, so the packed order is the same each build.
fn tsv_files(dir: &Path) -> Vec<PathBuf> {
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("tsv"))
        .collect();
    files.sort();
    files
}

/// A catalog's locale, from its file name (`pt-br.tsv` → `pt-br`).
fn locale(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    (!stem.is_empty()).then(|| stem.to_owned())
}

/// A catalog's rows, its comment lines blanked (each kept as an empty line, so
/// every "line N" a problem names still points into the file).
fn rows(path: &Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
        println!("cargo:warning={}: {e}", path.display());
        String::new()
    });
    text.split('\n')
        .map(|line| if line.starts_with('#') { "" } else { line })
        .collect::<Vec<_>>()
        .join("\n")
}
