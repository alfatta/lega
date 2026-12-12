//! Application menu, global actions and their keyboard shortcuts.

use gpui::{App, KeyBinding, Menu, MenuItem, actions};

use super::app::LegaApp;

actions!(lega, [Quit, OpenSettings]);

/// Registers the global actions and their shortcuts: ⌘ on macOS, Ctrl on
/// Windows and Linux.
pub fn register_actions(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &OpenSettings, cx| {
        // Deferred: the action may arrive while a window is being updated,
        // and a window that is mid-update cannot be updated again from here.
        cx.defer(|cx| {
            for handle in cx.windows() {
                if let Some(handle) = handle.downcast::<LegaApp>() {
                    handle
                        .update(cx, |app, window, cx| app.open_settings(window, cx))
                        .ok();
                }
            }
        });
    });
    cx.bind_keys([
        KeyBinding::new(shortcut("q"), Quit, None),
        KeyBinding::new(shortcut(","), OpenSettings, None),
    ]);
}

/// Installs the application menu in the active language. Called again
/// whenever the language changes.
pub fn install_menus(cx: &mut App) {
    cx.set_menus([Menu::new("Lega").items([
        MenuItem::action(t!("menu.settings"), OpenSettings),
        MenuItem::separator(),
        MenuItem::action(t!("menu.quit"), Quit),
    ])]);
}

/// The platform's main shortcut modifier plus `key`, as a GPUI keystroke.
/// (`KeyBinding::new` cannot resolve the "secondary" modifier by itself.)
fn shortcut(key: &'static str) -> &'static str {
    match (cfg!(target_os = "macos"), key) {
        (true, "q") => "cmd-q",
        (true, ",") => "cmd-,",
        (false, "q") => "ctrl-q",
        (false, ",") => "ctrl-,",
        _ => unreachable!("no shortcut defined for {key}"),
    }
}

/// How the settings shortcut is written on this platform.
pub fn settings_shortcut_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘,"
    } else {
        "Ctrl+,"
    }
}
