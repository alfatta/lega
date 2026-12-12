//! Panel Pengaturan: tema dan bahasa.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, Window, div, prelude::*, px,
};

use super::{LegaApp, button};
use crate::settings::{self, LangPref, Settings, ThemePref};
use crate::theme;

impl LegaApp {
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Jangan tumpuk di atas dialog konfirmasi buang.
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

    /// Tombol kecil pembuka pengaturan, untuk header.
    pub(crate) fn settings_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            .tooltip(crate::treemap_view::simple_tooltip(
                t!("settings.title").into(),
                vec!["⌘,".into()],
            ))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.open_settings(window, cx)),
            )
            .child("⚙")
    }

    pub(crate) fn render_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show_settings {
            return None;
        }
        let current = cx.global::<Settings>().clone();

        let theme_row = segmented(
            "theme",
            [
                (t!("settings.system"), ThemePref::System),
                (t!("settings.theme_light"), ThemePref::Light),
                (t!("settings.theme_dark"), ThemePref::Dark),
            ],
            current.theme,
            cx,
            |s, v| s.theme = v,
        );
        let lang_row = segmented(
            "lang",
            [
                (t!("settings.system"), LangPref::System),
                // Nama bahasa selalu ditulis dalam bahasanya sendiri.
                ("Indonesia", LangPref::Id),
                ("English", LangPref::En),
            ],
            current.language,
            cx,
            |s, v| s.language = v,
        );

        let saved_at = Settings::path().map(|p| {
            let shown = std::env::home_dir()
                .and_then(|home| {
                    p.strip_prefix(home)
                        .ok()
                        .map(|r| format!("~/{}", r.display()))
                })
                .unwrap_or_else(|| p.display().to_string());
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
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(t!("settings.title")),
            )
            .child(row(t!("settings.theme"), theme_row))
            .child(row(t!("settings.language"), lang_row))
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

fn row(label: &'static str, control: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(control)
}

/// Pilihan berderet; yang aktif disorot. Memilih langsung menyimpan pengaturan.
fn segmented<T: Copy + PartialEq + 'static, const N: usize>(
    id: &'static str,
    options: [(&'static str, T); N],
    active: T,
    cx: &mut Context<LegaApp>,
    apply: fn(&mut Settings, T),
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
                    settings::update(cx, |s| apply(s, value));
                }))
                .child(label)
        }))
        .into_any_element()
}
