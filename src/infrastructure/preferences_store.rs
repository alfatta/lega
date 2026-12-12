//! Persists [`Preferences`] as a TOML file in the user's config directory.
//!
//! File location:
//! - macOS:   ~/Library/Application Support/lega/config.toml
//! - Linux:   ~/.config/lega/config.toml
//! - Windows: %APPDATA%\lega\config.toml
//!
//! Example content:
//! ```toml
//! theme = "system"     # system | light | dark
//! language = "system"  # system | id | en
//! ```
//! Unknown keys are ignored and missing keys use their defaults, so older
//! files keep loading after new preferences are added.

use std::io;
use std::path::{Path, PathBuf};

use crate::domain::preferences::Preferences;

/// Where the preferences file lives, or `None` if the platform has no
/// config directory.
pub fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("lega").join("config.toml"))
}

/// Loads the saved preferences. A missing or broken file yields the defaults.
pub fn load() -> Preferences {
    config_path()
        .map(|path| load_from(&path))
        .unwrap_or_default()
}

/// Saves `preferences` to [`config_path`].
pub fn save(preferences: &Preferences) -> io::Result<()> {
    let path = config_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no config directory"))?;
    save_to(preferences, &path)
}

/// Loads preferences from `path`, falling back to defaults (and logging)
/// when the file cannot be parsed.
fn load_from(path: &Path) -> Preferences {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
            eprintln!(
                "lega: could not read {}, using defaults: {err}",
                path.display()
            );
            Preferences::default()
        }),
        Err(_) => Preferences::default(),
    }
}

/// Writes preferences to `path` atomically: the content goes to a temporary
/// file first and is then renamed, so the file is never left half-written.
fn save_to(preferences: &Preferences, path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string(preferences).map_err(io::Error::other)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::preferences::{LanguagePreference, ThemePreference};

    #[test]
    fn roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("config.toml");

        // No file yet: defaults.
        assert_eq!(load_from(&path), Preferences::default());

        let prefs = Preferences {
            theme: ThemePreference::Dark,
            language: LanguagePreference::English,
        };
        save_to(&prefs, &path).unwrap();
        assert_eq!(load_from(&path), prefs);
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
            load_from(&path),
            Preferences {
                theme: ThemePreference::Light,
                language: LanguagePreference::System,
            }
        );

        std::fs::write(&path, "language = \"id\"").unwrap();
        assert_eq!(load_from(&path).language, LanguagePreference::Indonesian);

        std::fs::write(&path, "theme = \"purple\"").unwrap();
        assert_eq!(load_from(&path), Preferences::default());
    }
}
