//! The "Review" tab: go through the largest files one at a time and keep or
//! trash each of them.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, Window, div, prelude::*, px,
    relative,
};

use super::{LegaApp, Phase, ViewMode};
use crate::domain::file_tree::{FileTree, NodeId};
use crate::domain::review::ReviewSession;
use crate::ui::components::{button, centered_card, danger_button};
use crate::ui::format::{
    age_text, format_count, format_size, path_from_root_label, percent_of, root_label,
};
use crate::ui::labels::{category_label, trash_name};
use crate::ui::theme::{self, category_color};

/// Width of the review card and its progress bar.
const CARD_WIDTH: f32 = 560.;

impl LegaApp {
    /// Opens the Review tab, creating the session on first use for this scan.
    pub(super) fn enter_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.review.is_none()
            && let Some(workspace) = self.workspace()
        {
            self.review = Some(ReviewSession::new(workspace.tree()));
        }
        self.view = ViewMode::Review;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Keeps the file under review and moves on to the next one.
    fn review_keep(&mut self, cx: &mut Context<Self>) {
        if self.trashing {
            return;
        }
        // Borrow the fields directly: the session is mutated while the tree is read.
        let Phase::Exploring(workspace) = &self.phase else {
            return;
        };
        if let Some(review) = &mut self.review
            && review.keep_current(workspace.tree())
        {
            cx.notify();
        }
    }

    /// Moves the file under review to the Trash (no confirmation dialog:
    /// the review card itself is the confirmation).
    fn review_trash(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace() else {
            return;
        };
        let current = self
            .review
            .as_ref()
            .and_then(|review| review.current(workspace.tree()));
        if let Some((_, id)) = current {
            self.start_trash(id, cx);
        }
    }

    /// Lets the review session account for a file moved to the Trash while
    /// the Review tab is open.
    pub(super) fn record_review_trash(&mut self, id: NodeId, freed: u64) {
        if self.view == ViewMode::Review
            && let Some(review) = &mut self.review
        {
            review.record_trashed(id, freed);
        }
    }

    /// Starts a fresh session with the current largest files.
    fn restart_review(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.review = None;
        self.enter_review(window, cx);
    }

    /// Renders the tab: the current file card, a summary when done, or a
    /// note when there was nothing to review.
    pub(super) fn render_review(&self, tree: &FileTree, cx: &mut Context<Self>) -> AnyElement {
        let Some(review) = self.review.as_ref() else {
            return div().into_any_element();
        };
        if review.is_empty() {
            return centered_card(div().text_color(theme::muted()).child(t!("review.none")));
        }
        let Some((pos, id)) = review.current(tree) else {
            return render_review_summary(review, cx);
        };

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
                // Dialogs on top own the keyboard.
                if this.confirm.is_some() || this.show_settings {
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "right" | "s" | "space" => this.review_keep(cx),
                    "backspace" | "delete" | "b" => this.review_trash(cx),
                    _ => {}
                }
            }))
            .child(render_review_progress(review, pos))
            .child(self.render_review_card(tree, id, cx))
            .child(div().text_xs().text_color(theme::muted()).child({
                let trash = trash_name();
                t!("review.shortcuts", trash)
            }))
            .into_any_element()
    }

    /// The card describing file `id`, with Show, Trash and Keep buttons.
    fn render_review_card(
        &self,
        tree: &FileTree,
        id: NodeId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let node = tree.node(id);
        let path = tree.path_of(id);
        let modified = std::fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .map(age_text);
        let share = percent_of(node.size, tree.node(FileTree::ROOT).size);
        let trashing = self.trashing;

        div()
            .w(px(CARD_WIDTH))
            .flex()
            .flex_col()
            .rounded_xl()
            .overflow_hidden()
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            // Colored band naming the file category.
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
                            .child(category_label(node.category).to_uppercase()),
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
                            .child(div().text_color(theme::muted()).child({
                                let root = root_label(tree);
                                t!("review.share_of_root", share = format!("{share:.1}"), root)
                            })),
                    )
                    .when_some(modified, |el, m| {
                        el.child(
                            div()
                                .text_color(theme::muted())
                                .child(t!("review.last_modified", m)),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .text_ellipsis_start()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(path_from_root_label(tree, &path)),
                    ),
            )
            .child(
                div()
                    .px_6()
                    .pb_6()
                    .flex()
                    .gap_2()
                    .child(button("review-reveal", t!("common.show"), false).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(id, cx)),
                    ))
                    .child(div().flex_1())
                    .child(
                        danger_button(
                            "review-trash",
                            if trashing {
                                t!("common.moving").to_string()
                            } else {
                                let trash = trash_name();
                                t!("review.trash", trash)
                            },
                        )
                        .when(trashing, |b| b.opacity(0.6))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.review_trash(cx))),
                    )
                    .child(
                        button("review-keep", t!("review.keep"), true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.review_keep(cx)),
                        ),
                    ),
            )
            .into_any_element()
    }
}

/// "3 of 30" with kept/trashed tallies and a progress bar. `pos` is the
/// zero-based queue position of the file under review.
fn render_review_progress(review: &ReviewSession, pos: usize) -> impl IntoElement {
    let position = pos + 1;
    let total = review.len();
    div()
        .w(px(CARD_WIDTH))
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .justify_between()
                .text_xs()
                .text_color(theme::muted())
                .child(t!("review.position", position, total))
                .child({
                    let kept = format_count(review.kept());
                    let trashed = format_count(review.trashed());
                    t!("review.tally", kept, trashed)
                }),
        )
        .child(
            div()
                .h(px(4.))
                .w_full()
                .rounded_full()
                .bg(theme::border())
                .child(
                    div()
                        .h_full()
                        .w(relative(pos as f32 / total as f32))
                        .rounded_full()
                        .bg(theme::accent()),
                ),
        )
}

/// Closing card once every file was decided, with restart and back buttons.
fn render_review_summary(review: &ReviewSession, cx: &mut Context<LegaApp>) -> AnyElement {
    let total = review.len();
    centered_card(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(t!("review.done_title")),
            )
            .child(div().text_color(theme::muted()).child({
                let trashed = format_count(review.trashed());
                let bytes = format_size(review.trashed_bytes());
                let kept = format_count(review.kept());
                t!("review.done_body", total, trashed, bytes, kept)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("review-restart", t!("review.restart"), false)
                            .on_click(cx.listener(LegaApp::restart_review)),
                    )
                    .child(
                        button("review-done", t!("review.back_to_treemap"), true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.view = ViewMode::Treemap;
                                cx.notify();
                            }),
                        ),
                    ),
            ),
    )
}
