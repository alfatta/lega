//! Tab "Review": tinjau file terbesar satu per satu, simpan atau buang.

use std::time::SystemTime;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, Window, div, prelude::*, px,
    relative, rgb,
};

use super::cleanup_ui::{TRASH, danger_button};
use super::duplicates_ui::centered_card;
use super::{LegaApp, Phase, ViewMode, button, root_label, theme};
use crate::scan::{NodeId, Tree, format_count, format_size};
use crate::treemap_view::category_color;

const QUEUE_LEN: usize = 30;
const MIN_SIZE: u64 = 1024 * 1024;

pub(crate) struct Review {
    queue: Vec<NodeId>,
    index: usize,
    kept: u64,
    trashed: u64,
    trashed_bytes: u64,
}

impl Review {
    fn new(tree: &Tree) -> Self {
        let mut files: Vec<NodeId> = tree
            .files()
            .filter(|&id| tree.node(id).size >= MIN_SIZE)
            .collect();
        files.sort_by_key(|&id| std::cmp::Reverse(tree.node(id).size));
        files.truncate(QUEUE_LEN);
        Self {
            queue: files,
            index: 0,
            kept: 0,
            trashed: 0,
            trashed_bytes: 0,
        }
    }

    /// Posisi dan item yang sedang ditinjau, melewati item yang sudah dibuang dari tempat lain.
    fn current(&self, tree: &Tree) -> Option<(usize, NodeId)> {
        self.queue
            .iter()
            .enumerate()
            .skip(self.index)
            .find(|&(_, &id)| !tree.is_removed(id))
            .map(|(pos, &id)| (pos, id))
    }
}

impl LegaApp {
    /// Masuk ke tab review; antrean dibuat saat pertama kali dibuka.
    pub(crate) fn enter_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.review.is_none()
            && let Phase::Done { result, .. } = &self.phase
        {
            self.review = Some(Review::new(&result.tree));
        }
        self.view = ViewMode::Review;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn review_keep(&mut self, cx: &mut Context<Self>) {
        if self.trashing {
            return;
        }
        let Phase::Done { result, .. } = &self.phase else {
            return;
        };
        if let Some(review) = &mut self.review
            && let Some((pos, _)) = review.current(&result.tree)
        {
            review.kept += 1;
            review.index = pos + 1;
            cx.notify();
        }
    }

    fn review_trash(&mut self, cx: &mut Context<Self>) {
        let Phase::Done { result, .. } = &self.phase else {
            return;
        };
        let tree = &result.tree;
        let Some((_, id)) = self.review.as_ref().and_then(|r| r.current(tree)) else {
            return;
        };
        self.start_trash(id, cx);
    }

    /// Dipanggil setelah item berhasil dipindah ke Trash.
    pub(crate) fn review_on_trashed(&mut self, id: NodeId, freed: u64) {
        if let Some(review) = &mut self.review
            && let Some(pos) = review.queue.iter().position(|&q| q == id)
            && pos >= review.index
            && self.view == ViewMode::Review
        {
            review.trashed += 1;
            review.trashed_bytes += freed;
            review.index = pos + 1;
        }
    }

    fn restart_review(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.review = None;
        self.enter_review(window, cx);
    }

    pub(crate) fn render_review(&self, tree: &Tree, cx: &mut Context<Self>) -> AnyElement {
        let Some(review) = self.review.as_ref() else {
            return div().into_any_element();
        };
        let total = review.queue.len();

        if total == 0 {
            return centered_card(
                div()
                    .text_color(rgb(theme::MUTED))
                    .child("Tidak ada file 1 MB ke atas untuk ditinjau."),
            );
        }

        let Some((pos, id)) = review.current(tree) else {
            let (kept, trashed, bytes) = (review.kept, review.trashed, review.trashed_bytes);
            return centered_card(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_xl().font_weight(FontWeight::BOLD).child("Selesai!"))
                    .child(div().text_color(rgb(theme::MUTED)).child(format!(
                        "Kamu sudah meninjau {total} file terbesar: {} dibuang ({}) dan {} disimpan.",
                        format_count(trashed),
                        format_size(bytes),
                        format_count(kept)
                    )))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                button("review-restart", "Tinjau lagi", false)
                                    .on_click(cx.listener(Self::restart_review)),
                            )
                            .child(button("review-done", "Kembali ke Treemap", true).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.view = ViewMode::Treemap;
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        };

        let position = pos + 1;
        let (kept, trashed) = (review.kept, review.trashed);
        let node = tree.node(id);
        let path = tree.path_of(id);
        let shown_path = path
            .strip_prefix(tree.root_path())
            .map(|p| format!("{}/{}", root_label(tree), p.display()))
            .unwrap_or_else(|_| path.display().to_string());
        let modified = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .map(age_text);
        let share = node.size as f64 * 100. / tree.node(Tree::ROOT).size.max(1) as f64;
        let trashing = self.trashing;

        let card =
            div()
                .w(px(560.))
                .flex()
                .flex_col()
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(theme::SURFACE))
                .border_1()
                .border_color(rgb(theme::BORDER))
                .shadow_lg()
                // Pita warna jenis file.
                .child(
                    div()
                        .h(px(84.))
                        .px_6()
                        .flex()
                        .items_end()
                        .pb_3()
                        .bg(category_color(node.category, 0.36, false))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(gpui::hsla(0., 0., 1., 0.85))
                                .child(node.category.label().to_uppercase()),
                        ),
                )
                .child(
                    div()
                        .p_6()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(node.name.to_string()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_3()
                                .child(
                                    div()
                                        .text_3xl()
                                        .font_weight(FontWeight::BOLD)
                                        .child(format_size(node.size)),
                                )
                                .child(div().text_color(rgb(theme::MUTED)).child(format!(
                                    "{share:.1}% dari seluruh {}",
                                    root_label(tree)
                                ))),
                        )
                        .when_some(modified, |el, m| {
                            el.child(
                                div()
                                    .text_color(rgb(theme::MUTED))
                                    .child(format!("Terakhir diubah {m}")),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::MUTED))
                                .text_ellipsis_start()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(shown_path),
                        ),
                )
                .child(
                    div()
                        .px_6()
                        .pb_6()
                        .flex()
                        .gap_2()
                        .child(button("review-reveal", "Tampilkan", false).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(id, cx)),
                        ))
                        .child(div().flex_1())
                        .child(
                            danger_button(
                                "review-trash",
                                if trashing {
                                    "Memindahkan…".to_string()
                                } else {
                                    format!("Buang ke {TRASH}")
                                },
                            )
                            .when(trashing, |b| b.opacity(0.6))
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.review_trash(cx)),
                            ),
                        )
                        .child(button("review-keep", "Simpan", true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.review_keep(cx)),
                        )),
                );

        let progress = div()
            .w(px(560.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(theme::MUTED))
                    .child(format!("File terbesar {position} dari {total}"))
                    .child(format!(
                        "{} disimpan · {} dibuang",
                        format_count(kept),
                        format_count(trashed)
                    )),
            )
            .child(
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded_full()
                    .bg(rgb(theme::BORDER))
                    .child(
                        div()
                            .h_full()
                            .w(relative((position - 1) as f32 / total as f32))
                            .rounded_full()
                            .bg(rgb(theme::ACCENT)),
                    ),
            );

        div()
            .id("review")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if this.confirm.is_some() {
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "right" | "s" | "space" => this.review_keep(cx),
                    "backspace" | "delete" | "b" => this.review_trash(cx),
                    _ => {}
                }
            }))
            .child(progress)
            .child(card)
            .child(div().text_xs().text_color(rgb(theme::MUTED)).child(format!(
                "Pintasan: → atau S untuk simpan, ⌫ atau B untuk buang ke {TRASH}"
            )))
            .into_any_element()
    }
}

fn age_text(time: SystemTime) -> String {
    let Ok(age) = SystemTime::now().duration_since(time) else {
        return "baru saja".into();
    };
    let days = age.as_secs() / 86_400;
    match days {
        0 => "hari ini".into(),
        1 => "kemarin".into(),
        2..=30 => format!("{days} hari lalu"),
        31..=364 => format!("{} bulan lalu", days / 30),
        _ => format!("{} tahun lalu", days / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn ages() {
        let now = SystemTime::now();
        assert_eq!(age_text(now), "hari ini");
        assert_eq!(age_text(now - Duration::from_secs(86_400 + 60)), "kemarin");
        assert_eq!(
            age_text(now - Duration::from_secs(86_400 * 10)),
            "10 hari lalu"
        );
        assert_eq!(
            age_text(now - Duration::from_secs(86_400 * 95)),
            "3 bulan lalu"
        );
        assert_eq!(
            age_text(now - Duration::from_secs(86_400 * 800)),
            "2 tahun lalu"
        );
    }
}
