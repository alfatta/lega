//! Bahasa tampilan: Indonesia atau Inggris.
//!
//! Semua teks ada di satu file per bahasa: `locales/id.toml` dan
//! `locales/en.toml`. Keduanya ditanam ke dalam binary saat kompilasi.
//!
//! Di kode:
//! - `t!("review.keep")` -> `&'static str`
//! - `t!("trash.moved_toast", name, trash)` -> `String`; `{name}` dan `{trash}`
//!   di teks diganti nilai variabel dengan nama yang sama. Bisa juga
//!   `t!("footer.summary", secs = format!("{secs:.1}"))`.
//!
//! Tes di bawah memastikan kedua file punya key dan placeholder yang sama, dan
//! setiap `t!` di kode memakai key yang ada dengan argumen yang cocok.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    Id = 0,
    En = 1,
}

const SOURCES: [&str; 2] = [
    include_str!("../locales/id.toml"),
    include_str!("../locales/en.toml"),
];

type Table = HashMap<String, String>;

static TABLES: LazyLock<[Table; 2]> = LazyLock::new(|| SOURCES.map(parse));

/// Baca file bahasa dan ratakan bagiannya: `[review] keep = ".."` -> `review.keep`.
fn parse(source: &str) -> Table {
    let value: toml::Table = toml::from_str(source).expect("file bahasa tidak valid");
    let mut out = Table::new();
    flatten("", &value, &mut out);
    out
}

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
            other => panic!("{full}: harus teks, bukan {}", other.type_str()),
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::Id as u8);

pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some(lang) = TEST_LANG.get() {
        return lang;
    }
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        _ => Lang::Id,
    }
}

pub fn set_lang(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

/// Teks untuk `key` dalam bahasa aktif. Kalau tidak ada, pakai bahasa lain,
/// lalu key-nya sendiri (supaya kelihatan, bukan crash).
pub fn text(key: &'static str) -> &'static str {
    let tables = &*TABLES;
    let ix = lang() as usize;
    tables[ix]
        .get(key)
        .or_else(|| tables[1 - ix].get(key))
        .map(String::as_str)
        .unwrap_or(key)
}

/// Teks bahasa aktif. `t!("key")` -> `&'static str`;
/// `t!("key", a, b = expr)` -> `String` dengan `{a}` dan `{b}` diganti.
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
    static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

/// Jalankan `f` dengan bahasa tertentu, hanya di thread ini. Untuk tes, supaya
/// tes yang berjalan paralel tidak saling mengganti bahasa global.
#[cfg(test)]
pub fn with_lang<R>(lang: Lang, f: impl FnOnce() -> R) -> R {
    let prev = TEST_LANG.replace(Some(lang));
    let out = f();
    TEST_LANG.set(prev);
    out
}

/// Bahasa dari pengaturan sistem: Indonesia kalau bahasa utama sistem
/// bahasa Indonesia, selain itu Inggris.
pub fn system_lang() -> Lang {
    sys_locale::get_locale()
        .map(|tag| from_tag(&tag))
        .unwrap_or(Lang::En)
}

/// "id-ID", "id", "in_ID" (kode lama) -> Indonesia; selain itu Inggris.
fn from_tag(tag: &str) -> Lang {
    let primary = tag
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if primary == "id" || primary == "in" {
        Lang::Id
    } else {
        Lang::En
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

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
        assert!(only_id.is_empty(), "belum ada di en.toml: {only_id:?}");
        assert!(only_en.is_empty(), "belum ada di id.toml: {only_en:?}");
        for (key, id_text) in id {
            assert_eq!(
                placeholders(id_text),
                placeholders(&en[key]),
                "placeholder {key} beda antara id.toml dan en.toml"
            );
        }
    }

    /// Setiap `t!("key", args)` di src/ harus memakai key yang ada, dengan
    /// argumen yang persis sama dengan placeholder-nya; dan tidak ada key
    /// yang tidak terpakai.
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
                    None => problems.push(format!("{name}: key {key} tidak ada")),
                    Some(text) => {
                        let expected = placeholders(text);
                        if args != expected {
                            problems.push(format!(
                                "{name}: {key} butuh {expected:?}, diberi {args:?}"
                            ));
                        }
                    }
                }
                used.insert(key);
            }
        }
        let unused: Vec<_> = id.keys().filter(|k| !used.contains(*k)).collect();
        assert!(problems.is_empty(), "{problems:#?}");
        assert!(unused.is_empty(), "key tidak terpakai: {unused:?}");
    }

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

    /// Cari `t!("key", a, b = ..)` dan kembalikan key serta nama argumennya.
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
            // Ambil isi sampai kurung tutup pasangannya, lalu pecah per koma di level teratas.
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
        with_lang(Lang::En, || {
            assert_eq!(t!("common.cancel"), "Cancel");
            assert_eq!(t!("common.files", count = files), "3 files");
        });
        with_lang(Lang::Id, || {
            assert_eq!(t!("common.cancel"), "Batal");
            assert_eq!(t!("common.files", count = 3), "3 file");
        });
        assert_eq!(text("tidak.ada"), "tidak.ada");
    }

    #[test]
    fn locale_tags() {
        assert_eq!(from_tag("id-ID"), Lang::Id);
        assert_eq!(from_tag("id"), Lang::Id);
        assert_eq!(from_tag("in_ID"), Lang::Id);
        assert_eq!(from_tag("en-US"), Lang::En);
        assert_eq!(from_tag("en-ID"), Lang::En);
        assert_eq!(from_tag("ja-JP"), Lang::En);
        assert_eq!(from_tag(""), Lang::En);
    }
}
