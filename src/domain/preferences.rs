//! User preferences: appearance theme and display language.
//!
//! This module models the choices and how they resolve against the
//! operating system defaults. Reading and writing them to disk is the job of
//! `infrastructure::preferences_store`; the serde derives only describe the
//! on-disk names of each option.

use serde::{Deserialize, Serialize};

/// A display language the app ships translations for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    Indonesian = 0,
    English = 1,
}

/// Which color theme to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// Follow the OS light/dark appearance, live.
    #[default]
    System,
    Light,
    Dark,
}

/// Which language to display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguagePreference {
    /// Follow the OS language.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "id")]
    Indonesian,
    #[serde(rename = "en")]
    English,
}

/// All user preferences.
///
/// Missing fields fall back to their defaults, so older config files keep
/// loading when new preferences are added.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: ThemePreference,
    pub language: LanguagePreference,
}

impl Preferences {
    /// The language to display. `system_language` is only consulted when
    /// the preference is [`LanguagePreference::System`].
    pub fn resolve_language(&self, system_language: impl FnOnce() -> Language) -> Language {
        match self.language {
            LanguagePreference::System => system_language(),
            LanguagePreference::Indonesian => Language::Indonesian,
            LanguagePreference::English => Language::English,
        }
    }

    /// Whether the dark palette should be used, given the OS appearance.
    pub fn resolve_dark_mode(&self, system_is_dark: bool) -> bool {
        match self.theme {
            ThemePreference::System => system_is_dark,
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_resolution() {
        let mut prefs = Preferences::default();
        assert!(prefs.resolve_dark_mode(true));
        assert!(!prefs.resolve_dark_mode(false));
        prefs.theme = ThemePreference::Light;
        assert!(!prefs.resolve_dark_mode(true));
        prefs.theme = ThemePreference::Dark;
        assert!(prefs.resolve_dark_mode(false));
    }

    #[test]
    fn language_resolution_only_asks_the_system_when_needed() {
        let mut prefs = Preferences::default();
        assert_eq!(
            prefs.resolve_language(|| Language::Indonesian),
            Language::Indonesian
        );
        prefs.language = LanguagePreference::English;
        let lang = prefs.resolve_language(|| panic!("system language must not be queried"));
        assert_eq!(lang, Language::English);
    }
}
