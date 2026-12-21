//! The interface's language: the GPUI workspace's own catalogs (English and
//! Simplified Chinese only), embedded from `gpui/i18n/`.
//!
//! English is the source language: a text is written in English where it is
//! drawn and looked up in the Chinese catalog (`gpui/i18n/zh-hans.tsv`). A text
//! with no row is English itself, so a missing translation never turns into a
//! blank label. `gpui/i18n/en.tsv` lists every English source for reference and
//! is kept in step by the test at the bottom of this file.
//!
//! ```ignore
//! label(t("Open folder"))                 // a label
//! tc("menu", t("Remove"))                 // the same English, another meaning
//! tn(n, "{n} file", "{n} files")          // counts, with the language's plurals
//! fmt(t("Move “{name}” and its file to the Trash?"), &[("name", &isolate(&name))])
//! ```
//!
//! Both languages read left to right and write numbers the same way (Chinese
//! groups thousands with commas, English does not here), so the bidi isolates
//! are plain copies.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// The interface languages this workspace ships.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    ZhHans,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::ZhHans];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::ZhHans => "zh-hans",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::ZhHans => "简体中文",
        }
    }
}

/// The Chinese catalog, embedded at build time.
static ZH_HANS_TSV: &str = include_str!("../../../i18n/zh-hans.tsv");
/// Every English source text, for the test that keeps both catalogs in step.
#[cfg(test)]
static EN_TSV: &str = include_str!("../../../i18n/en.tsv");
/// Display names of languages (audio and subtitle tracks), copied from the
/// suite's table so this workspace reads nothing from the upstream `i18n/`.
static LANGUAGES_TSV: &str = include_str!("../../../i18n/languages.tsv");

/// Rows of one catalog: context → source → translation. All strings are slices
/// of the embedded catalog text (`Box::leak`ed only for rows with escapes), so
/// look-ups allocate nothing.
struct Catalog {
    rows: HashMap<&'static str, HashMap<&'static str, &'static str>>,
}

impl Catalog {
    fn get(&self, context: &str, source: &str) -> Option<&'static str> {
        self.rows.get(context)?.get(source).copied()
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn static_text(text: &'static str) -> &'static str {
    if text.contains('\\') {
        Box::leak(unescape(text).into_boxed_str())
    } else {
        text
    }
}

fn parse(text: &'static str) -> Catalog {
    let mut rows: HashMap<&'static str, HashMap<&'static str, &'static str>> = HashMap::new();
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&'static str> = line.split('\t').collect();
        let [context, source, translation] = cols.as_slice() else {
            continue;
        };
        let (context, source, translation) = (
            static_text(context),
            static_text(source),
            static_text(translation),
        );
        if source.is_empty() || translation.is_empty() {
            continue;
        }
        rows.entry(context)
            .or_default()
            .entry(source)
            .or_insert(translation);
    }
    Catalog { rows }
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| parse(ZH_HANS_TSV))
}

/// `source` in the Chinese catalog, trying `context` first and the plain row
/// after it.
fn zh(context: &str, source: &str) -> Option<&'static str> {
    let catalog = catalog();
    catalog
        .get(context, source)
        .or_else(|| (!context.is_empty()).then(|| catalog.get("", source)).flatten())
}

static CURRENT: RwLock<Option<Lang>> = RwLock::new(None);

/// The interface language: the one chosen, else the system's own (Chinese when
/// the system language is Chinese, English otherwise).
pub fn lang() -> Lang {
    if let Some(l) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return l;
    }
    // A test asserts the texts it reads: the interface language must not depend
    // on the machine the tests run on. Tests that want another language set one.
    #[cfg(test)]
    let l = Lang::En;
    #[cfg(not(test))]
    let l = system_lang();
    use_lang(l);
    l
}

/// The system's language, mapped to one this interface ships: Chinese when the
/// locale is Chinese, English for everything else.
pub fn system_lang() -> Lang {
    sys_locale::get_locale()
        .as_deref()
        .and_then(from_code)
        .unwrap_or(Lang::En)
}

/// The language a locale tag names (`en`, `en-US`, `zh-hans`, `zh-CN`), or
/// `None` when it is neither English nor Chinese.
pub fn from_code(code: &str) -> Option<Lang> {
    let code = code.trim().to_ascii_lowercase().replace('_', "-");
    if code == "en" || code.starts_with("en-") {
        Some(Lang::En)
    } else if code == "zh" || code.starts_with("zh-") {
        Some(Lang::ZhHans)
    } else {
        None
    }
}

/// The language a `lang` tag (`zh-CN`, `en-US`) asks for, or `None`.
pub fn lang_from_tag(tag: &str) -> Option<Lang> {
    from_code(tag)
}

/// Use `code` (`en`, `zh-hans`, or a tag such as `zh-CN`), or follow the
/// system again with `None`.
pub fn set_lang(code: Option<&str>) {
    let l = code.and_then(from_code).unwrap_or_else(system_lang);
    use_lang(l);
}

fn use_lang(l: Lang) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(l);
}

/// The interface language's code (`en` or `zh-hans`).
pub fn code() -> &'static str {
    lang().code()
}

/// The interface language's name in itself, for the picker (`简体中文`).
pub fn name() -> &'static str {
    lang().name()
}

/// Is the interface written right to left? Neither shipped language is.
pub fn rtl() -> bool {
    false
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
    t_in(lang(), source)
}

/// [`t`] in an explicit language.
pub fn t_in(lang: Lang, source: &str) -> &str {
    match lang {
        Lang::En => source,
        Lang::ZhHans => catalog().get("", source).unwrap_or(source),
    }
}

/// The translation of `source` in `context` (the same English, another
/// meaning).
pub fn tc<'a>(context: &str, source: &'a str) -> &'a str {
    tc_in(lang(), context, source)
}

/// [`tc`] in an explicit language.
pub fn tc_in<'a>(lang: Lang, context: &str, source: &'a str) -> &'a str {
    match lang {
        Lang::En => source,
        Lang::ZhHans => zh(context, source).unwrap_or(source),
    }
}

/// A count: `one` / `other` templates with `{n}` (English picks by the count;
/// Chinese has one form, from its `@plural` row).
pub fn tn(n: u64, one: &str, other: &str) -> String {
    tn_in(lang(), n, one, other)
}

fn tn_in(lang: Lang, n: u64, one: &str, other: &str) -> String {
    let number = match lang {
        Lang::En => n.to_string(),
        Lang::ZhHans => integer_in(lang, n),
    };
    let template = match lang {
        Lang::En => {
            if n == 1 {
                one
            } else {
                other
            }
        }
        Lang::ZhHans => {
            let key = format!("{one}|{other}");
            catalog()
                .get("@plural", &key)
                .unwrap_or(if n == 1 { one } else { other })
        }
    };
    fmt(template, &[("n", &number)])
}

/// Fill a translated template's `{name}` slots.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let (before, tail) = rest.split_at(open);
        out.push_str(before);
        let after_open = &tail[1..];
        let Some((name, after_close)) = after_open.split_once('}') else {
            out.push('{');
            out.push_str(after_open);
            return out;
        };
        match args.iter().find(|(k, _)| *k == name) {
            Some((_, value)) => out.push_str(value),
            None => {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
        rest = after_close;
    }
    out.push_str(rest);
    out
}

/// The language table's rows (code, English name, own name) from this
/// workspace's own `gpui/i18n/languages.tsv`.
fn language_rows() -> &'static [(&'static str, &'static str, &'static str)] {
    static TABLE: OnceLock<Vec<(&'static str, &'static str, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        LANGUAGES_TSV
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
/// size, a date, a speed). Both shipped languages read left to right, so it is
/// the value itself.
pub fn ltr(value: &str) -> String {
    value.to_owned()
}

/// Data with a direction of its own (a file name, a description) shown alone
/// where interface text goes; both shipped languages read left to right.
pub fn isolate(value: &str) -> String {
    value.to_owned()
}

/// A file name shown where interface text goes, alone or in a sentence
/// (#2685); both shipped languages read left to right.
pub fn file_name(name: &str) -> String {
    file_name_in(name, rtl())
}

/// [`file_name`] in a layout whose direction is given.
pub fn file_name_in(name: &str, _rtl: bool) -> String {
    name.to_owned()
}

/// Whether text `s` is laid out right to left where interface text goes:
/// never, for the two languages this interface ships.
pub fn reads_rtl(_s: &str) -> bool {
    false
}

fn integer_in(lang: Lang, n: u64) -> String {
    match lang {
        Lang::En => n.to_string(),
        Lang::ZhHans => grouped(n),
    }
}

/// `1234567` as Chinese writes it: `1,234,567`.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn non_finite(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_owned()
    } else if v.is_sign_negative() {
        "-∞".to_owned()
    } else {
        "∞".to_owned()
    }
}

/// A whole number as the interface language writes it here: English plain
/// digits (`10200`), Chinese with thousands separators (`10,200`).
pub fn integer(n: u64) -> String {
    integer_in(lang(), n)
}

/// `v` with `decimals` digits after the decimal mark (`1234.50`).
pub fn decimal(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return non_finite(v);
    }
    format!("{v:.decimals$}")
}

/// `ratio` as a percentage with `decimals` digits (`13.38%`).
pub fn percent(ratio: f64, decimals: usize) -> String {
    if !ratio.is_finite() {
        return format!("{}%", non_finite(ratio));
    }
    format!("{:.decimals$}%", 100.0 * ratio)
}

/// Every language offered, English first, each as `(lang, code, its own name)`
/// for the settings' language picker.
pub fn languages() -> Vec<(Lang, &'static str, &'static str)> {
    Lang::ALL
        .into_iter()
        .map(|l| (l, l.code(), l.name()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut names = Vec::new();
        let mut rest = text;
        while let Some((_, after)) = rest.split_once('{') {
            let Some((name, after)) = after.split_once('}') else {
                break;
            };
            names.push(name);
            rest = after;
        }
        names.sort_unstable();
        names
    }

    fn keys(text: &'static str) -> Vec<(String, String)> {
        text.lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let cols: Vec<&str> = l.split('\t').collect();
                let [ctx, src, _] = cols.as_slice() else {
                    return None;
                };
                Some((unescape(ctx), unescape(src)))
            })
            .collect()
    }

    /// Every embedded catalog parses with no problem: placeholders match and
    /// plural rows have their two English forms and one Chinese form.
    #[test]
    fn every_catalog_row_is_clean() {
        let mut rows = 0;
        for line in ZH_HANS_TSV.lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            let [ctx, src, tr] = cols.as_slice() else {
                panic!("not three columns: {line:?}");
            };
            let (ctx, src, tr) = (unescape(ctx), unescape(src), unescape(tr));
            if ctx == "@plural" {
                let forms: Vec<&str> = src.split('|').collect();
                let [one, other] = forms.as_slice() else {
                    panic!("plural source is not one|other: {src:?}");
                };
                assert_eq!(placeholders(one), placeholders(other), "{src:?}");
                assert!(!tr.contains('|'), "one Chinese plural form: {tr:?}");
                assert_eq!(placeholders(other), placeholders(&tr), "{src:?} -> {tr:?}");
            } else {
                assert_eq!(placeholders(&src), placeholders(&tr), "{src:?} -> {tr:?}");
            }
            rows += 1;
        }
        assert!(rows > 500, "only {rows} rows");
    }

    /// `en.tsv` lists exactly the rows `zh-hans.tsv` translates.
    #[test]
    fn both_catalogs_have_the_same_rows() {
        let mut en_keys = keys(EN_TSV);
        let mut zh_keys = keys(ZH_HANS_TSV);
        en_keys.sort();
        zh_keys.sort();
        assert_eq!(en_keys, zh_keys);
        assert!(en_keys.contains(&("".to_owned(), "Recycle bin".to_owned())));
    }

    /// Chinese has its own row; English is the source itself.
    #[test]
    fn a_chinese_row_is_found() {
        assert_eq!(t_in(Lang::En, "Recycle bin"), "Recycle bin");
        assert_eq!(t_in(Lang::ZhHans, "Recycle bin"), "回收站");
        assert_eq!(t_in(Lang::ZhHans, "Nonsense text no catalog has"), "Nonsense text no catalog has");
    }

    /// A context row is used first, then the plain row.
    #[test]
    fn context_rows_fall_back_to_the_plain_one() {
        assert_eq!(tc_in(Lang::ZhHans, "menu", "Recycle bin"), "回收站");
        assert_eq!(tc_in(Lang::En, "menu", "Recycle bin"), "Recycle bin");
    }

    #[test]
    fn english_and_chinese_are_offered() {
        let langs = languages();
        assert_eq!(langs.iter().map(|(_, code, _)| *code).collect::<Vec<_>>(), vec!["en", "zh-hans"]);
        assert_eq!(langs[1].2, "简体中文");
        assert_eq!(from_code("zh-CN"), Some(Lang::ZhHans));
        assert_eq!(from_code("zh_hans"), Some(Lang::ZhHans));
        assert_eq!(from_code("en-US"), Some(Lang::En));
        assert_eq!(from_code("de-DE"), None);
        assert!(!rtl());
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
        assert_eq!(integer_in(Lang::En, 10_200), "10200");
        assert_eq!(integer_in(Lang::ZhHans, 10_200), "10,200");
        assert_eq!(integer_in(Lang::ZhHans, 1_234_567), "1,234,567");
        assert_eq!(decimal(1234.5, 2), "1234.50");
        assert_eq!(percent(0.1338, 2), "13.38%");
    }

    #[test]
    fn plurals_use_the_languages_rules() {
        assert_eq!(tn_in(Lang::En, 1, "{n} file", "{n} files"), "1 file");
        assert_eq!(tn_in(Lang::En, 2, "{n} file", "{n} files"), "2 files");
        assert_eq!(tn_in(Lang::ZhHans, 1, "{n} day", "{n} days"), "1 天");
        assert_eq!(tn_in(Lang::ZhHans, 3, "{n} day", "{n} days"), "3 天");
    }

    /// A template is filled once; unknown placeholders stay as written and a
    /// value is never read as a template.
    #[test]
    fn fmt_fills_placeholders_in_one_pass() {
        assert_eq!(fmt("{a} and {b}, {a}", &[("a", "{b}"), ("b", "x")]), "{b} and x, {b}");
        assert_eq!(fmt("keep {unknown}", &[]), "keep {unknown}");
        assert_eq!(fmt("no slots", &[("a", "1")]), "no slots");
    }

    #[test]
    fn language_names_come_from_the_table() {
        assert_eq!(language_name("en"), "English");
        assert_eq!(language_name("zz"), "zz");
        let german = language_name("de");
        assert!(german.starts_with("Deutsch"), "{german}");
        assert!(language_name("en-desc").starts_with("English"), "{}", language_name("en-desc"));
        assert!(language_name("en-desc").contains("audio description"));
    }
}