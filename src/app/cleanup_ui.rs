//! Bersih-bersih: memilih item, konfirmasi, memindahkan ke Trash, dan
//! menghitung ruang yang dibebaskan.

use std::time::Duration;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, SharedString, Window, div, hsla,
    prelude::*, px, rgb,
};

use super::{LegaApp, Phase, button, root_label, theme};
use crate::cleanup;
use crate::scan::{Kind, NodeId, ScanResult, Tree, format_count, format_size};
use crate::treemap_view::simple_tooltip;

#[cfg(target_os = "macos")]
pub(crate) const TRASH: &str = "Trash";
#[cfg(target_os = "windows")]
pub(crate) const TRASH: &str = "Recycle Bin";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) const TRASH: &str = "Tempat Sampah";

#[cfg(target_os = "macos")]
const REVEAL_LABEL: &str = "Tampilkan di Finder";
#[cfg(target_os = "windows")]
const REVEAL_LABEL: &str = "Tampilkan di Explorer";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const REVEAL_LABEL: &str = "Buka lokasinya";

pub(crate) const ACTION_BAR_HEIGHT: f32 = 60.;
const TOAST_DURATION: Duration = Duration::from_secs(5);

pub(crate) struct Toast {
    message: SharedString,
    error: bool,
}

impl LegaApp {
    /// Pilih item (klik lagi untuk batal memilih).
    pub(crate) fn select(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.selected = if self.selected == Some(id) {
            None
        } else {
            Some(id)
        };
        cx.notify();
    }

    fn clear_selection(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = None;
        cx.notify();
    }

    /// Buka dialog konfirmasi untuk membuang `id`.
    pub(crate) fn request_trash(
        &mut self,
        id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == Tree::ROOT {
            self.show_toast(
                "Folder yang sedang dipindai tidak bisa dibuang dari sini.".into(),
                true,
                cx,
            );
            return;
        }
        self.selected = Some(id);
        self.confirm = Some(id);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn cancel_trash(&mut self, cx: &mut Context<Self>) {
        if !self.trashing {
            self.confirm = None;
            cx.notify();
        }
    }

    fn confirm_trash(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.confirm {
            self.start_trash(id, cx);
        }
    }

    /// Mulai memindahkan `id` ke Trash di background (tanpa dialog).
    pub(crate) fn start_trash(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if self.trashing {
            return;
        }
        let Phase::Done { result, .. } = &self.phase else {
            return;
        };
        let path = result.tree.path_of(id);
        let name = result.tree.node(id).name.to_string();
        self.trashing = true;
        cx.notify();

        let job = cx
            .background_executor()
            .spawn(async move { cleanup::move_to_trash(&path) });
        self.trash_task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            this.update(cx, |this, cx| this.finish_trash(id, name, outcome, cx))
                .ok();
        }));
    }

    fn finish_trash(
        &mut self,
        id: NodeId,
        name: String,
        outcome: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        self.trashing = false;
        self.confirm = None;
        self.trash_task = None;
        let Phase::Done { result, current } = &mut self.phase else {
            return;
        };

        let gone = match &outcome {
            Ok(()) => true,
            // Item sudah tidak ada di disk: buang juga dari tampilan.
            Err(msg) => msg.contains("sudah tidak ada"),
        };
        if gone {
            let freed = result.tree.remove(id);
            if result.tree.is_removed(*current) {
                *current = Tree::ROOT;
            }
            self.selected = None;
            self.hovered = None;
            if outcome.is_ok() {
                self.freed += freed;
                self.trashed_items += 1;
                self.review_on_trashed(id, freed);
            }
        }
        match outcome {
            Ok(()) => self.show_toast(
                format!("“{name}” dipindahkan ke {TRASH}.").into(),
                false,
                cx,
            ),
            Err(msg) => self.show_toast(msg.into(), true, cx),
        }
        cx.notify();
    }

    fn show_toast(&mut self, message: SharedString, error: bool, cx: &mut Context<Self>) {
        self.toast = Some(Toast { message, error });
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_DURATION).await;
            this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(crate) fn reveal(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if let Phase::Done { result, .. } = &self.phase {
            cx.reveal_path(&result.tree.path_of(id));
        }
    }

    // ---------- Tampilan ----------

    /// Ringkasan ruang yang sudah dibuang, untuk header.
    pub(crate) fn render_freed_chip(&self) -> Option<AnyElement> {
        (self.trashed_items > 0).then(|| {
            div()
                .id("freed")
                .flex_none()
                .px_3()
                .py_1()
                .rounded_full()
                .bg(hsla(0.38, 0.45, 0.25, 1.))
                .text_xs()
                .flex()
                .flex_col()
                .items_center()
                .tooltip(simple_tooltip(
                    format!("{} dipindahkan ke {TRASH}", format_size(self.freed)),
                    vec![
                        format!("{} item", format_count(self.trashed_items)),
                        format!("Ruangnya benar-benar kosong setelah {TRASH} dikosongkan."),
                        format!(
                            "Selama belum dikosongkan, item masih bisa dikembalikan dari {TRASH}."
                        ),
                    ],
                ))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} dibebaskan", format_size(self.freed))),
                )
                .child(div().text_color(hsla(0., 0., 1., 0.7)).child(format!(
                    "{} item di {TRASH}",
                    format_count(self.trashed_items)
                )))
                .into_any_element()
        })
    }

    /// Bar di bawah treemap/daftar untuk item yang dipilih.
    pub(crate) fn render_action_bar(
        &self,
        result: &ScanResult,
        current: NodeId,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.selected?;
        let tree = &result.tree;
        if tree.is_removed(id) {
            return None;
        }
        let node = tree.node(id);
        let is_dir = node.kind == Kind::Dir;
        let pct = node.size as f64 * 100. / tree.node(current).size.max(1) as f64;
        let path = tree.path_of(id);
        let rel = path
            .strip_prefix(tree.root_path())
            .map(|p| format!("{}/{}", root_label(tree), p.display()))
            .unwrap_or_else(|_| path.display().to_string());
        let detail = if is_dir {
            format!(
                "{}  ·  {pct:.1}%  ·  folder, {} file",
                format_size(node.size),
                format_count(node.file_count)
            )
        } else {
            format!("{}  ·  {pct:.1}%", format_size(node.size))
        };

        Some(
            div()
                .h(px(ACTION_BAR_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .bg(rgb(theme::SURFACE))
                .border_t_1()
                .border_color(rgb(theme::BORDER))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .items_baseline()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(node.name.to_string()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(rgb(theme::MUTED))
                                        .child(detail),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::MUTED))
                                .text_ellipsis_start()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(rel),
                        ),
                )
                .when(is_dir, |el| {
                    el.child(button("sel-open", "Buka", false).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(id, cx)),
                    ))
                })
                .child(
                    button("sel-reveal", REVEAL_LABEL, false).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(id, cx)),
                    ),
                )
                .child(
                    danger_button("sel-trash", format!("Pindahkan ke {TRASH}")).on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.request_trash(id, window, cx)
                        }),
                    ),
                )
                .child(
                    div()
                        .id("sel-close")
                        .flex_none()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_color(rgb(theme::MUTED))
                        .hover(|s| s.bg(rgb(theme::SURFACE_HOVER)).text_color(rgb(theme::TEXT)))
                        .on_click(cx.listener(Self::clear_selection))
                        .child("✕"),
                )
                .into_any_element(),
        )
    }

    /// Dialog konfirmasi sebelum memindahkan ke Trash.
    pub(crate) fn render_confirm(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.confirm?;
        let Phase::Done { result, .. } = &self.phase else {
            return None;
        };
        let tree = &result.tree;
        let node = tree.node(id);
        let is_dir = node.kind == Kind::Dir;
        let trashing = self.trashing;

        let card = div()
            .id("confirm-card")
            .occlude()
            .w(px(460.))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .rounded_lg()
            .bg(rgb(theme::SURFACE))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .shadow_lg()
            // Klik di dalam kartu jangan sampai menutup dialog.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("Pindahkan ke {TRASH}?")),
            )
            .child(
                div()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(theme::BG))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(node.name.to_string()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format_size(node.size)),
                            ),
                    )
                    .when(is_dir, |el| {
                        el.child(div().text_xs().text_color(rgb(theme::WARN)).child(format!(
                            "Folder ini berisi {} file. Semuanya ikut dipindahkan.",
                            format_count(node.file_count)
                        )))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(theme::MUTED))
                            .text_ellipsis_start()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(tree.path_of(id).display().to_string()),
                    ),
            )
            .child(div().text_color(rgb(theme::MUTED)).child(format!(
                "Kamu masih bisa mengembalikannya dari {TRASH} kalau berubah pikiran. \
                         Ruangnya baru benar-benar kosong setelah {TRASH} dikosongkan."
            )))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("confirm-cancel", "Batal", false)
                            .when(trashing, |b| b.opacity(0.4))
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_trash(cx)),
                            ),
                    )
                    .child(
                        danger_button(
                            "confirm-ok",
                            if trashing {
                                "Memindahkan…".to_string()
                            } else {
                                format!("Pindahkan ke {TRASH}")
                            },
                        )
                        .when(trashing, |b| b.opacity(0.6))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_trash(cx)),
                        ),
                    ),
            );

        Some(
            div()
                .id("confirm-backdrop")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(0., 0., 0., 0.55))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    match ev.keystroke.key.as_str() {
                        "escape" => this.cancel_trash(cx),
                        "enter" => this.confirm_trash(cx),
                        _ => {}
                    }
                }))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_trash(cx)))
                .child(card)
                .into_any_element(),
        )
    }

    pub(crate) fn render_toast(&self) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(super::FOOTER_HEIGHT + 12.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(px(560.))
                        .px_4()
                        .py_2()
                        .rounded_lg()
                        .bg(rgb(theme::SURFACE))
                        .border_1()
                        .border_color(rgb(if toast.error {
                            theme::DANGER
                        } else {
                            theme::BORDER
                        }))
                        .shadow_lg()
                        .when(toast.error, |el| el.text_color(rgb(theme::DANGER)))
                        .child(toast.message.clone()),
                )
                .into_any_element(),
        )
    }
}

pub(crate) fn danger_button(id: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .px_4()
        .py_2()
        .rounded_md()
        .bg(rgb(0xb8423f))
        .text_color(rgb(0xffffff))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::DANGER)))
        .child(label)
}
