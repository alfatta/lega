//! Keeps the user's [`Preferences`] as a GPUI global and applies changes
//! across the app (language, menus, theme).

use gpui::{App, Global};

use crate::domain::preferences::Preferences;
use crate::i18n;
use crate::infrastructure::{preferences_store, system_locale};

use super::menu;

impl Global for Preferences {}

/// Loads the saved preferences at startup and applies their language.
pub fn init(cx: &mut App) {
    let preferences = preferences_store::load();
    i18n::set_language(preferences.resolve_language(system_locale::system_language));
    cx.set_global(preferences);
}

/// Applies `change` to the preferences, saves them to disk and redraws
/// every window. Does nothing when the change leaves them unchanged.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Preferences)) {
    let mut preferences = cx.global::<Preferences>().clone();
    change(&mut preferences);
    if &preferences == cx.global::<Preferences>() {
        return;
    }
    i18n::set_language(preferences.resolve_language(system_locale::system_language));
    if let Err(err) = preferences_store::save(&preferences) {
        eprintln!("lega: failed to save preferences: {err}");
    }
    cx.set_global(preferences);
    // Menu titles are localized, so rebuild them in the new language.
    menu::install_menus(cx);
    cx.refresh_windows();
}
