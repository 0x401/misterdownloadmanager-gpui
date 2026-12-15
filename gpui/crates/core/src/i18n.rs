//! The interface's language: every English text of the UI, looked up in the
//! catalogs craft-i18n reads (M16, D-019).
//!
//! The catalogs are the suite's (`i18n/<locale>.tsv` at the repository root,
//! embedded by `build.rs`) plus this interface's own rows (`gpui/i18n/`). A
//! text is looked up by its English source; a row with no translation is the
//! English itself, so a half-translated catalog never turns into a blank label.
//!
//! ```ignore
//! label(t("Open folder"))                 // a label
//! tc("menu", t("Remove"))                 // the same English, another meaning
//! tn(n, "{n} file", "{n} files")          // counts, with the language's plurals
//! fmt(t("Move “{name}” and its file to the Trash?"), &[("name", &isolate(&name))])
//! ```
//!
//! Text that is data (file names, addresses, paths, sizes) is never looked up;
//! inside a translated sentence it is wrapped in `ltr()` so it keeps its own
//! direction in a right-to-left language.

use std::sync::{OnceLock, RwLock};

pub use craft_i18n::Lang;
use craft_i18n::{Digits, Embedded, Format, I18n, Region};

/// Every catalog in one brotli stream, and each locale's code and its ranges
/// in the unpacked text: the shared catalog's, then this interface's own
/// (build.rs).
static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/catalogs.br"));
static RANGES: &[(&str, usize, usize, usize, usize)] =
    include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

/// The catalogs as craft-i18n reads them: unpacked once (about 12 MB) and kept
/// for the program's life, as craft-i18n wants them all from the start.
fn catalogs() -> &'static Embedded {
    static C: OnceLock<&'static Embedded> = OnceLock::new();
    C.get_or_init(|| {
        let mut text = String::new();
        let unpacked = std::io::Read::read_to_string(
            &mut brotli_decompressor::Decompressor::new(PACKED, 64 * 1024),
            &mut text,
        );
        if let Err(e) = unpacked {
            // Built in at compile time, so this can't happen; English then,
            // rather than a crash.
            eprintln!("translations: unpacking failed ({e})");
            return &[];
        }
        let text: &'static str = Box::leak(text.into_boxed_str());
        let embedded: Vec<(&'static str, &'static str, &'static str)> = RANGES
            .iter()
            .map(|&(code, shared_start, shared_end, own_start, own_end)| {
                (
                    code,
                    text.get(shared_start..shared_end).unwrap_or(""),
                    text.get(own_start..own_end).unwrap_or(""),
                )
            })
            .collect();
        Box::leak(embedded.into_boxed_slice())
    })
}

/// The catalogs, indexed once.
pub fn i18n() -> &'static I18n {
    static I: OnceLock<I18n> = OnceLock::new();
    I.get_or_init(|| {
        let catalogs = catalogs();
        let offered: Vec<&str> = catalogs.iter().map(|(code, _, _)| *code).collect();
        let (i, problems) = I18n::new(catalogs, &offered);
        for p in problems {
            eprintln!("translations: {p}");
        }
        i
    })
}

static CURRENT: RwLock<Option<Lang>> = RwLock::new(None);

/// The interface language: the one chosen, else the system's own (English when
/// no catalog matches it).
pub fn lang() -> Lang {
    if let Some(l) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return l;
    }
    // A test asserts the texts it reads: the interface language must not depend
    // on the machine the tests run on. Tests that want another language set one.
    #[cfg(test)]
    let l = i18n()
        .from_code("en")
        .unwrap_or_else(|| i18n().system_lang());
    #[cfg(not(test))]
    let l = i18n().system_lang();
    use_lang(l);
    l
}

/// Use `code` (a catalog's locale, e.g. `ar`, `pt-br`), or follow the system
/// again with `None`.
pub fn set_lang(code: Option<&str>) {
    let l = code
        .and_then(|c| i18n().from_code(c))
        .unwrap_or_else(|| i18n().system_lang());
    use_lang(l);
}

/// The interface language becomes `l`, and numbers (counts, sizes, speeds,
/// percentages) are written its way from now on.
fn use_lang(l: Lang) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(l);
    i18n().set_format(number_format(i18n().code(l), &Region::system()));
}

/// How numbers are written in the interface language `code`: as the system
/// region writes them when it is in that language (a separator the user set in
/// the OS), else as CLDR writes the language: German `1.234,5`, French
/// `1 234,5`, Hindi `12,34,567`.
pub fn number_format(code: &str, system: &Region) -> Format {
    let language = |tag: &str| {
        tag.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    if language(&system.numbers) == language(code) {
        Format::new(system, Digits::Locale)
    } else {
        Format::from_tag(code)
    }
}

/// The interface language's code (`en`, `ar`…).
pub fn code() -> &'static str {
    i18n().code(lang())
}

/// The interface language's name in itself, for the picker (`简体中文`).
pub fn name() -> &'static str {
    i18n().name(lang())
}

/// Is the interface written right to left (Arabic, Persian, Hebrew, Urdu,
/// Uyghur)?
pub fn rtl() -> bool {
    i18n().rtl(lang())
}

/// Is `code` a Chinese, Japanese or Korean language? Its glyphs are denser than
/// Latin at the same size, so the smallest text is drawn a size larger.
pub fn cjk_code(code: &str) -> bool {
    matches!(code, "zh-hans" | "zh-hant" | "ja" | "ko")
}

/// Is the interface written with Chinese, Japanese or Korean characters?
pub fn cjk() -> bool {
    cjk_code(code())
}

/// Marks `source` for the catalog where the look-up happens later, e.g. a
/// label chosen here and translated where it is drawn. Returns it unchanged.
pub const fn mark(source: &'static str) -> &'static str {
    source
}

/// The translation of `source` (English); `source` itself when there is none.
pub fn t(source: &str) -> &str {
    i18n().t(lang(), source)
}

/// The translation of `source` in `context` (the same English, another
/// meaning).
pub fn tc<'a>(context: &str, source: &'a str) -> &'a str {
    i18n().tc(lang(), context, source)
}

/// A count: `one` / `other` templates with `{n}` (the language's plural rules).
pub fn tn(n: u64, one: &str, other: &str) -> String {
    i18n().trn(lang(), n, one, other)
}

/// Fill a translated template's `{name}` slots.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    craft_i18n::fmt(template, args)
}

/// The language table's rows (code, English name, own name) from the
/// repository's `i18n/languages.tsv`.
fn language_rows() -> &'static [(&'static str, &'static str, &'static str)] {
    static TABLE: std::sync::OnceLock<
        Vec<(&'static str, &'static str, &'static str)>,
    > = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../../../i18n/languages.tsv")
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .filter_map(|line| {
                let mut cols = line.split('\t');
                Some((cols.next()?, cols.next()?, cols.next()?))
            })
            .collect()
    })
}

/// The name a subtitle or sound language is shown by (#2670): its name in
/// itself (`Deutsch`), with the English name after it when that differs and
/// the interface is in another language; the code as given when the table
/// doesn't know it. An audio-description track says so.
pub fn language_name(code: &str) -> String {
    let raw = code.trim();
    let lower = raw.to_ascii_lowercase();
    // YouTube's audio description is its language's code with `-desc`.
    let (lang, described) = match lower.strip_suffix("-desc") {
        Some(l) => (l.to_owned(), true),
        None => (lower.clone(), false),
    };
    // The old codes some sites still send.
    let lang = match lang.as_str() {
        "iw" => "he".to_owned(),
        "in" => "id".to_owned(),
        "jw" => "jv".to_owned(),
        _ => lang,
    };
    let base = mdm_tools::resolve::base_language(&lang);
    let alone = |s: &str| s.split(" (").next().unwrap_or(s).trim().to_owned();
    let rows = language_rows();
    let row = rows
        .iter()
        .find(|r| r.0.eq_ignore_ascii_case(&lang))
        .or_else(|| {
            rows.iter()
                .find(|r| mdm_tools::resolve::base_language(r.0) == base)
        });
    let name = match row {
        Some((_, english, native)) => {
            let (native, english) = (alone(native), alone(english));
            if english != native && mdm_tools::resolve::base_language(crate::i18n::code()) != base {
                format!("{native} · {english}")
            } else {
                native
            }
        }
        None => raw.to_owned(),
    };
    if described {
        fmt(t("{language}, audio description"), &[("language", &name)])
    } else {
        name
    }
}

/// Data that reads left to right in every language (a path, an address, a
/// size, a date, a speed): a left-to-right isolate, inside a translated
/// sentence or alone.
pub fn ltr(value: &str) -> String {
    craft_i18n::ltr(value)
}

/// Data with a direction of its own (a file name, a description) shown alone
/// where interface text goes: a first-strong isolate, so an Arabic name reads
/// right to left in an English window and a Latin one left to right in an
/// Arabic window.
pub fn isolate(value: &str) -> String {
    craft_i18n::isolate(value)
}

/// A file name shown where interface text goes, alone or in a sentence
/// (#2685), so that its extension follows it as the window reads. In a
/// left-to-right interface, a left-to-right isolate: an Arabic name reads
/// right to left inside it and `.mp4` comes after it, on the right (as a
/// first-strong isolate, [`isolate`], it was laid out right to left and `mp4.`
/// stood ahead of the name). In a right-to-left interface, craft-i18n's file
/// name: a first-strong isolate with a left-to-right mark before a short
/// extension, so an Arabic name's extension comes after it, on its left, and
/// reads `.mp4` (not `mp4.`), and a Latin name reads left to right.
pub fn file_name(name: &str) -> String {
    file_name_in(name, rtl())
}

/// [`file_name`] in a layout whose direction is given (`rtl`: the interface is
/// right-to-left).
pub fn file_name_in(name: &str, rtl: bool) -> String {
    if rtl {
        craft_i18n::file_name(name, craft_i18n::Direction::Rtl)
    } else {
        craft_i18n::ltr(name)
    }
}

/// Whether text `s` is laid out right to left where interface text goes: in a
/// right-to-left interface, unless every letter it has outside its isolates is
/// one that reads left to right (#2731). That is text MDM does not translate,
/// shown alone (an untranslated brand name, a path, an address): it keeps its
/// own direction instead of the window's.
pub fn reads_rtl(s: &str) -> bool {
    reads_rtl_in(s, rtl())
}

fn reads_rtl_in(s: &str, rtl: bool) -> bool {
    if !rtl {
        return false;
    }
    const LTR_RANGES: &[(char, char)] = &[
        ('A', 'Z'),
        ('a', 'z'),
        ('\u{00C0}', '\u{024F}'),
        ('\u{0400}', '\u{04FF}'),
        ('\u{0E00}', '\u{0E7F}'),
        ('0', '9'),
    ];
    let mut strong_rtl = false;
    let mut strong_ltr = false;
    let mut isolate_depth = 0usize;
    for c in s.chars() {
        match c {
            '\u{2066}' | '\u{2067}' | '\u{2068}' => isolate_depth += 1,
            '\u{2069}' => isolate_depth = isolate_depth.saturating_sub(1),
            '\u{206A}'..='\u{206C}' | '\u{200E}' | '\u{200F}' | '\u{061C}' => {}
            _ if isolate_depth > 0 => {}
            _ if matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}') => {
                strong_rtl = true;
            }
            _ if LTR_RANGES.iter().any(|(a, b)| (*a..=*b).contains(&c)) => strong_ltr = true,
            _ => {}
        }
    }
    strong_rtl && !strong_ltr
}

/// A whole number as the interface language writes it (English: plain digits):
/// `10200`, `10.200`, `10 200`.
pub fn integer(n: u64) -> String {
    if code() == "en" {
        n.to_string()
    } else {
        i18n().format().integer(n)
    }
}

/// `v` with `decimals` digits after the decimal mark, as the interface language
/// writes it (English: `1234.50`; German `1.234,50`).
pub fn decimal(v: f64, decimals: usize) -> String {
    if code() == "en" {
        format!("{v:.decimals$}")
    } else {
        i18n().format().number(v, decimals)
    }
}

/// `ratio` as a percentage with `decimals` digits, as the interface language
/// writes it (English: `13.38%`; German `13,38 %`; Turkish `%13,38`).
pub fn percent(ratio: f64, decimals: usize) -> String {
    if code() == "en" {
        format!("{:.decimals$}%", 100.0 * ratio)
    } else {
        i18n().format().percent(ratio, decimals)
    }
}

/// Every language offered, English first, each as `(lang, code, its own name)`
/// for the settings' language picker.
pub fn languages() -> Vec<(Lang, &'static str, &'static str)> {
    let i = i18n();
    i.languages()
        .into_iter()
        .map(|l| (l, i.code(l), i.name(l)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every embedded catalog parses with no problem (craft-i18n's own checks:
    /// placeholders, plural forms, the trailing ellipsis…), and English is
    /// always offered.
    #[test]
    fn every_catalog_is_clean() {
        let problems = i18n().check_all();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        assert!(i18n().from_code("en").is_some());
    }

    /// The shared catalogs are there: a text the egui interface has said for a
    /// long time is translated in a language whose catalog is complete.
    #[test]
    fn a_shared_row_is_found() {
        let i = i18n();
        let de = i.from_code("de").expect("a German catalog");
        assert_eq!(i.t(de, "Cancel"), "Abbrechen");
        assert_eq!(i.t(de, "All Downloads"), "Alle Downloads");
    }

    #[test]
    fn right_to_left_languages() {
        let i = i18n();
        for code in ["ar", "fa", "he", "ur", "ug"] {
            if let Some(l) = i.from_code(code) {
                assert!(i.rtl(l), "{code}");
            }
        }
        assert!(!i.rtl(Lang::EN));
    }

    #[test]
    fn cjk_languages() {
        for code in ["zh-hans", "zh-hant", "ja", "ko"] {
            assert!(cjk_code(code), "{code}");
        }
        for code in ["en", "de", "fr", "ru", "ar", "th", "hi", "vi"] {
            assert!(!cjk_code(code), "{code}");
        }
    }

    #[test]
    fn numbers_follow_the_interface_language() {
        let us = Region::from_tag("en-US");
        assert_eq!(number_format("de", &us).integer(10_200), "10.200");
        assert_eq!(number_format("hi", &us).integer(10_010_200), "1,00,10,200");
    }

    /// #2685: a file name in a sentence keeps its extension after it as the
    /// window reads: right of the name in English, left of it in Arabic and
    /// still read `.mp4`; a Latin name reads left to right in both.
    #[test]
    fn a_file_name_keeps_its_extension_after_it() {
        let arabic = "\u{633}\u{648}\u{631}\u{629} (1).mp4";
        // In a left-to-right window it is a left-to-right isolate (not the
        // first-strong isolate that put `mp4.` ahead of the name).
        let ltr_shown = file_name_in(arabic, false);
        assert_eq!(ltr_shown, ltr(arabic));
        assert!(ltr_shown.ends_with(".mp4\u{2069}"), "{ltr_shown:?}");
        assert_ne!(ltr_shown, isolate(arabic));
        // In a right-to-left window the extension still follows the name.
        let rtl_shown = file_name_in(arabic, true);
        assert!(rtl_shown.contains(".mp4"), "{rtl_shown:?}");
        assert_ne!(rtl_shown, isolate(arabic));
        for rtl in [false, true] {
            let latin: String = file_name_in("video (1).mp4", rtl)
                .chars()
                .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'))
                .collect();
            assert_eq!(latin, "video (1).mp4", "rtl {rtl}");
        }
    }

    /// #2731, #2937: untranslated text shown alone in a right-to-left window
    /// keeps its own direction: a Latin name or a path reads left to right,
    /// Arabic reads right to left, and an isolate hides what is inside it.
    #[test]
    fn untranslated_text_keeps_its_own_direction() {
        use super::reads_rtl_in;
        assert!(reads_rtl_in("\u{645}\u{644}\u{641}", true));
        assert!(!reads_rtl_in("Mister Download Manager", true));
        assert!(!reads_rtl_in("/Users/me/Downloads", true));
        assert!(!reads_rtl_in("\u{645}\u{644}\u{641} v2", true));
        assert!(!reads_rtl_in("\u{645}\u{644}\u{641}", false));
        let isolated = format!("{}{}", ltr("\u{645}\u{644}\u{641}"), "abc");
        assert!(!reads_rtl_in(&isolated, true));
    }

    /// #2670: a language's name: its own name, the English after it when the
    /// interface is another language and they differ; the code when unknown;
    /// an audio-description track says so.
    #[test]
    fn language_names_come_from_the_table() {
        assert_eq!(language_name("en"), "English");
        assert_eq!(language_name("zz"), "zz");
        let german = language_name("de");
        assert!(german.starts_with("Deutsch"), "{german}");
        assert!(language_name("en-desc").starts_with("English"), "{}", language_name("en-desc"));
        assert!(language_name("en-desc").contains("audio description"));
    }

    /// A text with no row is the English itself, in every language.
    #[test]
    fn a_missing_row_is_the_source() {
        let i = i18n();
        for code in ["de", "zh-hans", "ar"] {
            if let Some(l) = i.from_code(code) {
                assert_eq!(i.t(l, "Nonsense text no catalog has"), "Nonsense text no catalog has");
            }
        }
    }
}
