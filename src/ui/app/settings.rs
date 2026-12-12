//! The settings dialog: theme and language.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, Window, div, prelude::*, px,
};

use super::LegaApp;
use crate::domain::preferences::{LanguagePreference, Preferences, ThemePreference};
use crate::infrastructure::preferences_store;
use crate::ui::components::{button, simple_tooltip};
use crate::ui::{menu, preferences, theme};

impl LegaApp {
    /// Opens the settings dialog (also bound to ⌘, or Ctrl+,).
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Never stack it on top of the Trash confirmation dialog.
        if self.confirm.is_some() {
            return;
        }
        self.show_settings = true;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.show_settings = false;
        cx.notify();
    }

    /// The gear button that opens the settings, shown in the header.
    pub(super) fn settings_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("open-settings")
            .flex_none()
            .size(px(34.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .text_lg()
            .text_color(theme::muted())
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface_hover()).text_color(theme::text()))
            .tooltip(simple_tooltip(
                t!("settings.title").into(),
                vec![menu::settings_shortcut_label().into()],
            ))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.open_settings(window, cx)),
            )
            .child("⚙")
    }

    /// The modal settings dialog, when open. Changes apply and save
    /// immediately; Escape, Enter or a click outside closes it.
    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show_settings {
            return None;
        }
        let current = cx.global::<Preferences>().clone();

        let theme_options = segmented(
            "theme",
            [
                (t!("settings.system"), ThemePreference::System),
                (t!("settings.theme_light"), ThemePreference::Light),
                (t!("settings.theme_dark"), ThemePreference::Dark),
            ],
            current.theme,
            cx,
            |prefs, value| prefs.theme = value,
        );
        let language_options = segmented(
            "lang",
            [
                (t!("settings.system"), LanguagePreference::System),
                // Language names are always written in their own language.
                ("Indonesia", LanguagePreference::Indonesian),
                ("English", LanguagePreference::English),
            ],
            current.language,
            cx,
            |prefs, value| prefs.language = value,
        );

        let saved_at = preferences_store::config_path().map(|path| {
            // Abbreviate the home folder as "~".
            let shown = std::env::home_dir()
                .and_then(|home| {
                    path.strip_prefix(home)
                        .ok()
                        .map(|relative| format!("~/{}", relative.display()))
                })
                .unwrap_or_else(|| path.display().to_string());
            let shown = shown.as_str();
            t!("settings.file_location", shown)
        });

        let card = div()
            .id("settings-card")
            .occlude()
            .w(px(440.))
            .p_5()
            .flex()
            .flex_col()
            .gap_5()
            .rounded_lg()
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            // Clicks inside the card must not close the dialog.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(t!("settings.title")),
            )
            .child(setting_row(t!("settings.theme"), theme_options))
            .child(setting_row(t!("settings.language"), language_options))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme::muted())
                            .truncate()
                            .children(saved_at),
                    )
                    .child(
                        button("settings-close", t!("common.close"), false)
                            .flex_none()
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.close_settings(cx)),
                            ),
                    ),
            );

        Some(
            div()
                .id("settings-backdrop")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::backdrop())
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if matches!(ev.keystroke.key.as_str(), "escape" | "enter") {
                        this.close_settings(cx);
                    }
                }))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_settings(cx)))
                .child(card)
                .into_any_element(),
        )
    }
}

/// A labelled row of the settings dialog.
fn setting_row(label: &'static str, control: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(control)
}

/// A row of mutually exclusive options with the `active` one highlighted.
/// Picking an option applies it with `apply` and saves the preferences.
fn segmented<T: Copy + PartialEq + 'static, const N: usize>(
    id: &'static str,
    options: [(&'static str, T); N],
    active: T,
    cx: &mut Context<LegaApp>,
    apply: fn(&mut Preferences, T),
) -> AnyElement {
    div()
        .flex()
        .p(px(3.))
        .gap_1()
        .rounded_lg()
        .bg(theme::bg())
        .border_1()
        .border_color(theme::border())
        .children(options.into_iter().enumerate().map(|(ix, (label, value))| {
            let is_active = value == active;
            div()
                .id((id, ix))
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .when(is_active, |el| {
                    el.bg(theme::surface_hover())
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!is_active, |el| {
                    el.text_color(theme::muted())
                        .hover(|s| s.text_color(theme::text()))
                })
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    preferences::update(cx, |prefs| apply(prefs, value));
                }))
                .child(label)
        }))
        .into_any_element()
}
