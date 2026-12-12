//! The start screen: pick a folder to scan.

use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*};

use super::LegaApp;
use crate::ui::components::button;
use crate::ui::theme;

impl LegaApp {
    /// Renders the welcome screen with the scan buttons, plus `notice`
    /// (e.g. why the previous scan stopped) when present.
    pub(super) fn render_idle(
        &self,
        notice: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(div().text_3xl().font_weight(FontWeight::BOLD).child("Lega"))
            .child(div().text_color(theme::muted()).child(t!("idle.tagline")))
            .child(
                div()
                    .mt_4()
                    .flex()
                    .gap_2()
                    .child(
                        button("scan-home", t!("idle.scan_home"), true)
                            .on_click(cx.listener(Self::scan_home)),
                    )
                    .child(
                        button("pick-folder", t!("idle.pick_folder"), false)
                            .on_click(cx.listener(Self::pick_folder)),
                    ),
            )
            .when_some(notice, |el, notice| {
                el.child(div().mt_2().text_color(theme::warn()).child(notice))
            })
            .into_any_element()
    }
}
