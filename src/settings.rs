//! Pengaturan pengguna yang disimpan di disk.
//!
//! Lokasi file:
//! - macOS:   ~/Library/Application Support/lega/config.toml
//! - Linux:   ~/.config/lega/config.toml
//! - Windows: %APPDATA%\lega\config.toml
//!
//! Contoh isi:
//! ```toml
//! theme = "system"     # system | light | dark
//! language = "system"  # system | id | en
//! ```
//! Kunci yang tidak dikenal diabaikan dan yang tidak ada memakai nilai bawaan,
//! jadi file lama tetap terbaca kalau nanti ada pengaturan baru.

use std::io;
use std::path::{Path, PathBuf};

use gpui::{App, Global, WindowAppearance};
use serde::{Deserialize, Serialize};

use crate::i18n::{self, Lang};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LangPref {
    #[default]
    System,
    Id,
    En,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePref,
    pub language: LangPref,
}

impl Global for Settings {}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("lega").join("config.toml"))
    }

    /// Baca dari disk. File yang belum ada atau rusak dianggap pengaturan bawaan.
    pub fn load() -> Self {
        Self::path()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
                eprintln!(
                    "lega: {} tidak terbaca, pakai bawaan: {err}",
                    path.display()
                );
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let path =
            Self::path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "config dir"))?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(self).map_err(io::Error::other)?;
        // Tulis ke file sementara lalu ganti nama, supaya file tidak pernah setengah jadi.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    pub fn resolved_lang(&self) -> Lang {
        match self.language {
            LangPref::System => i18n::system_lang(),
            LangPref::Id => Lang::Id,
            LangPref::En => Lang::En,
        }
    }

    pub fn is_dark(&self, appearance: WindowAppearance) -> bool {
        match self.theme {
            ThemePref::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            ThemePref::Light => false,
            ThemePref::Dark => true,
        }
    }
}

/// Muat pengaturan saat aplikasi mulai dan terapkan bahasanya.
pub fn init(cx: &mut App) {
    let settings = Settings::load();
    i18n::set_lang(settings.resolved_lang());
    cx.set_global(settings);
}

/// Ubah pengaturan, simpan ke disk, lalu gambar ulang semua jendela.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = cx.global::<Settings>().clone();
    change(&mut settings);
    if &settings == cx.global::<Settings>() {
        return;
    }
    i18n::set_lang(settings.resolved_lang());
    if let Err(err) = settings.save() {
        eprintln!("lega: gagal menyimpan pengaturan: {err}");
    }
    cx.set_global(settings);
    crate::set_menus(cx);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("config.toml");

        // Belum ada file: bawaan.
        assert_eq!(Settings::load_from(&path), Settings::default());

        let s = Settings {
            theme: ThemePref::Dark,
            language: LangPref::En,
        };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("theme = \"dark\""), "{text}");
        assert!(text.contains("language = \"en\""), "{text}");
    }

    #[test]
    fn partial_unknown_and_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        std::fs::write(&path, "theme = \"light\"\nfuture_option = 3\n").unwrap();
        assert_eq!(
            Settings::load_from(&path),
            Settings {
                theme: ThemePref::Light,
                language: LangPref::System,
            }
        );

        std::fs::write(&path, "theme = \"ungu\"").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
    }

    #[test]
    fn theme_resolution() {
        let mut s = Settings::default();
        assert!(s.is_dark(WindowAppearance::Dark));
        assert!(!s.is_dark(WindowAppearance::Light));
        s.theme = ThemePref::Light;
        assert!(!s.is_dark(WindowAppearance::Dark));
        s.theme = ThemePref::Dark;
        assert!(s.is_dark(WindowAppearance::Light));
    }
}
