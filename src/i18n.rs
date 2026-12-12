//! Localized UI text, shared by every layer that talks to the user.
//!
//! All strings live in one TOML file per language: `locales/id.toml` and
//! `locales/en.toml`. Both are embedded into the binary at compile time and
//! flattened into `section.key` lookup tables.
//!
//! Usage:
//! - `t!("review.keep")` returns a `&'static str`.
//! - `t!("trash.moved_toast", name, trash)` returns a `String` in which
//!   `{name}` and `{trash}` are replaced by the variables of the same name.
//!   Explicit values work too: `t!("footer.summary", secs = format!("{secs:.1}"))`.
//!
//! The tests below check that both files have the same keys and
//! placeholders, and that every `t!` call in `src/` uses an existing key
//! with exactly the arguments its text expects.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

pub use crate::domain::preferences::Language;

/// Locale sources, indexed by `Language as usize`.
const SOURCES: [&str; 2] = [
    include_str!("../locales/id.toml"),
    include_str!("../locales/en.toml"),
];

/// Flattened `section.key -> text` lookup table of one language.
type Table = HashMap<String, String>;

static TABLES: LazyLock<[Table; 2]> = LazyLock::new(|| SOURCES.map(parse));

/// Parses a locale file and flattens its sections:
/// `[review] keep = ".."` becomes the key `review.keep`.
///
/// # Panics
/// Panics on invalid TOML or non-string values; the locale files are part
/// of the binary, so this is a build mistake caught by the tests.
fn parse(source: &str) -> Table {
    let value: toml::Table = toml::from_str(source).expect("invalid locale file");
    let mut out = Table::new();
    flatten("", &value, &mut out);
    out
}

/// Recursively copies every string of `table` into `out` under its dotted key.
fn flatten(prefix: &str, table: &toml::Table, out: &mut Table) {
    for (key, value) in table {
        let full = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::String(s) => {
                out.insert(full, s.clone());
            }
            toml::Value::Table(t) => flatten(&full, t, out),
            other => panic!("{full}: must be a string, not {}", other.type_str()),
        }
    }
}

/// The active language, stored as `Language as u8`.
static CURRENT: AtomicU8 = AtomicU8::new(Language::Indonesian as u8);

/// The language currently used for UI text.
pub fn language() -> Language {
    #[cfg(test)]
    if let Some(language) = TEST_LANGUAGE.get() {
        return language;
    }
    match CURRENT.load(Ordering::Relaxed) {
        1 => Language::English,
        _ => Language::Indonesian,
    }
}

/// Switches the language used for UI text, for the whole app.
pub fn set_language(language: Language) {
    CURRENT.store(language as u8, Ordering::Relaxed);
}

/// The text for `key` in the active language. Falls back to the other
/// language, then to the key itself, so a missing entry shows up on screen
/// instead of crashing.
pub fn text(key: &'static str) -> &'static str {
    let tables = &*TABLES;
    let ix = language() as usize;
    tables[ix]
        .get(key)
        .or_else(|| tables[1 - ix].get(key))
        .map(String::as_str)
        .unwrap_or(key)
}

/// Looks up localized text. With only a key it returns `&'static str`;
/// with arguments (`name` or `name = expr`) it returns a `String` where each
/// `{name}` placeholder is replaced by the argument's `Display` output.
#[macro_export]
macro_rules! t {
    ($key:literal $(,)?) => {
        $crate::i18n::text($key)
    };
    ($key:literal $(, $name:ident $(= $value:expr)?)+ $(,)?) => {{
        let mut s = $crate::i18n::text($key).to_string();
        $(
            s = s.replace(
                concat!("{", stringify!($name), "}"),
                &$crate::t!(@value $name $(= $value)?).to_string(),
            );
        )+
        s
    }};
    (@value $name:ident) => { $name };
    (@value $name:ident = $value:expr) => { $value };
}

#[cfg(test)]
thread_local! {
    static TEST_LANGUAGE: std::cell::Cell<Option<Language>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with `language` active on this thread only. Meant for tests, so
/// tests running in parallel do not overwrite each other's global language.
#[cfg(test)]
pub fn with_language<R>(language: Language, f: impl FnOnce() -> R) -> R {
    let previous = TEST_LANGUAGE.replace(Some(language));
    let out = f();
    TEST_LANGUAGE.set(previous);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    /// The `{name}` placeholders used in `text`.
    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            rest = &rest[start + 1..];
            if let Some(end) = rest.find('}') {
                out.insert(rest[..end].to_string());
                rest = &rest[end + 1..];
            }
        }
        out
    }

    #[test]
    fn locale_files_match() {
        let [id, en] = &*TABLES;
        let id_keys: BTreeSet<_> = id.keys().collect();
        let en_keys: BTreeSet<_> = en.keys().collect();
        let only_id: Vec<_> = id_keys.difference(&en_keys).collect();
        let only_en: Vec<_> = en_keys.difference(&id_keys).collect();
        assert!(only_id.is_empty(), "missing from en.toml: {only_id:?}");
        assert!(only_en.is_empty(), "missing from id.toml: {only_en:?}");
        for (key, id_text) in id {
            assert_eq!(
                placeholders(id_text),
                placeholders(&en[key]),
                "placeholders of {key} differ between id.toml and en.toml"
            );
        }
    }

    /// Every `t!("key", args)` in src/ must use an existing key with exactly
    /// the arguments its placeholders expect, and no key may go unused.
    #[test]
    fn keys_used_in_code_exist() {
        let id = &TABLES[0];
        let mut used = BTreeSet::new();
        let mut problems = Vec::new();
        for file in rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src")) {
            if file.ends_with("i18n.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&file).unwrap();
            for (key, args) in t_calls(&src) {
                let name = file.file_name().unwrap().to_string_lossy();
                match id.get(&key) {
                    None => problems.push(format!("{name}: key {key} does not exist")),
                    Some(text) => {
                        let expected = placeholders(text);
                        if args != expected {
                            problems
                                .push(format!("{name}: {key} needs {expected:?}, got {args:?}"));
                        }
                    }
                }
                used.insert(key);
            }
        }
        let unused: Vec<_> = id.keys().filter(|k| !used.contains(*k)).collect();
        assert!(problems.is_empty(), "{problems:#?}");
        assert!(unused.is_empty(), "unused keys: {unused:?}");
    }

    /// Every `.rs` file under `dir`, recursively.
    fn rust_files(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(rust_files(&path));
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
        out
    }

    /// Finds every `t!("key", a, b = ..)` call and returns the key with its
    /// argument names.
    fn t_calls(src: &str) -> Vec<(String, BTreeSet<String>)> {
        let mut out = Vec::new();
        let mut rest = src;
        while let Some(pos) = rest.find("t!(") {
            let before = rest[..pos].chars().last();
            rest = &rest[pos + 3..];
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let body = rest.trim_start();
            let Some(body) = body.strip_prefix('"') else {
                continue;
            };
            let Some(end) = body.find('"') else { continue };
            let key = body[..end].to_string();
            // Take everything up to the matching closing parenthesis, then
            // split it on top-level commas.
            let mut depth = 1;
            let mut args = Vec::new();
            let mut current = String::new();
            let mut in_str = false;
            let mut prev = ' ';
            for c in body[end + 1..].chars() {
                if in_str {
                    if c == '"' && prev != '\\' {
                        in_str = false;
                    }
                } else {
                    match c {
                        '"' => in_str = true,
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        ',' if depth == 1 => {
                            args.push(std::mem::take(&mut current));
                            prev = c;
                            continue;
                        }
                        _ => {}
                    }
                }
                current.push(c);
                prev = c;
            }
            args.push(current);
            let names = args
                .iter()
                .map(|a| a.split('=').next().unwrap().trim().to_string())
                .filter(|a| !a.is_empty())
                .collect();
            out.push((key, names));
        }
        out
    }

    #[test]
    fn macro_fills_placeholders() {
        let files = "3";
        with_language(Language::English, || {
            assert_eq!(t!("common.cancel"), "Cancel");
            assert_eq!(t!("common.files", count = files), "3 files");
        });
        with_language(Language::Indonesian, || {
            assert_eq!(t!("common.cancel"), "Batal");
            assert_eq!(t!("common.files", count = 3), "3 file");
        });
        assert_eq!(text("missing.key"), "missing.key");
    }
}
