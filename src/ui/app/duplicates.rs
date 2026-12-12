//! The "Duplicates" tab: find files whose content is identical and offer to
//! move the extra copies to the Trash.

use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Task, Window, div, prelude::*, px, relative,
};

use super::{LegaApp, PROGRESS_REFRESH};
use crate::application::progress::DuplicateProgress;
use crate::domain::duplicates::{DuplicateGroup, candidates_in};
use crate::domain::file_tree::FileTree;
use crate::infrastructure::duplicate_finder;
use crate::ui::components::{button, centered_card, small_button};
use crate::ui::format::{format_count, format_size, path_relative_to, root_label};
use crate::ui::labels::trash_name;
use crate::ui::theme::{self, category_color};

/// Groups beyond this many are not rendered, to keep the view responsive.
const MAX_GROUPS_SHOWN: usize = 200;

/// State of the duplicate search for the current scan.
pub(super) enum DuplicateSearch {
    NotStarted,
    Running {
        progress: Arc<DuplicateProgress>,
        /// Keeps the progress poller alive.
        _task: Task<()>,
    },
    Finished {
        groups: Vec<DuplicateGroup>,
    },
}

impl LegaApp {
    /// Starts hashing candidate files on a background thread.
    fn start_duplicate_search(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace() else {
            return;
        };
        let candidates = candidates_in(workspace.tree());

        let progress = Arc::new(DuplicateProgress::default());
        let worker = cx.background_executor().spawn({
            let progress = progress.clone();
            async move { duplicate_finder::find_duplicates(candidates, &progress) }
        });
        let task = cx.spawn({
            let progress = progress.clone();
            async move |this, cx| {
                // Redraw the progress while the worker runs; stop the worker
                // if the window went away.
                while !progress.job().is_finished() {
                    cx.background_executor().timer(PROGRESS_REFRESH).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        progress.job().cancel();
                        return;
                    }
                }
                let groups = worker.await;
                this.update(cx, |this, cx| {
                    this.duplicates = match groups {
                        Some(groups) => DuplicateSearch::Finished { groups },
                        // Cancelled: back to the start card.
                        None => DuplicateSearch::NotStarted,
                    };
                    cx.notify();
                })
                .ok();
            }
        });
        self.duplicates = DuplicateSearch::Running {
            progress,
            _task: task,
        };
        cx.notify();
    }

    /// Requests cancellation of the running search.
    fn cancel_duplicate_search(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let DuplicateSearch::Running { progress, .. } = &self.duplicates {
            progress.job().cancel();
            cx.notify();
        }
    }

    /// Renders the tab for the current search state.
    pub(super) fn render_duplicates(&self, tree: &FileTree, cx: &mut Context<Self>) -> AnyElement {
        match &self.duplicates {
            DuplicateSearch::NotStarted => render_start_card(tree, cx),
            DuplicateSearch::Running { progress, .. } => render_search_progress(progress, cx),
            DuplicateSearch::Finished { groups } => self.render_groups(tree, groups, cx),
        }
    }

    /// The search results: total savings, then one card per group listing
    /// every copy with "Show" and "Trash" buttons.
    fn render_groups(
        &self,
        tree: &FileTree,
        groups: &[DuplicateGroup],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Copies moved to the Trash since the search no longer count.
        let live: Vec<DuplicateGroup> = groups
            .iter()
            .filter_map(|group| group.without_removed(tree))
            .collect();

        if live.is_empty() {
            return centered_card(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child(t!("duplicates.none_title")),
                    )
                    .child(
                        div()
                            .text_color(theme::muted())
                            .child(t!("duplicates.none_body")),
                    ),
            );
        }

        let wasted: u64 = live.iter().map(DuplicateGroup::wasted).sum();
        let summary = div()
            .flex_none()
            .px_4()
            .py_3()
            .flex()
            .items_baseline()
            .gap_2()
            .border_b_1()
            .border_color(theme::border())
            .child(div().text_lg().font_weight(FontWeight::BOLD).child({
                let wasted = format_size(wasted);
                t!("duplicates.can_save", wasted)
            }))
            .child(div().text_color(theme::muted()).child({
                let trash = trash_name();
                if live.len() == 1 {
                    t!("duplicates.summary_one", trash)
                } else {
                    let groups = format_count(live.len() as u64);
                    t!("duplicates.summary", groups, trash)
                }
            }));

        let cards: Vec<AnyElement> = live
            .into_iter()
            .take(MAX_GROUPS_SHOWN)
            .enumerate()
            .map(|(group_ix, group)| render_group_card(tree, group_ix, &group, cx))
            .collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(summary)
            .child(
                div()
                    .id("dup-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(cards),
            )
            .into_any_element()
    }
}

/// Explains the search and offers to start it.
fn render_start_card(tree: &FileTree, cx: &mut Context<LegaApp>) -> AnyElement {
    centered_card(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(t!("duplicates.title")),
            )
            .child(div().text_color(theme::muted()).child({
                let root = root_label(tree);
                t!("duplicates.description", root)
            }))
            .child(
                div().flex().justify_end().child(
                    button("dup-start", t!("duplicates.start"), true)
                        .on_click(cx.listener(LegaApp::start_duplicate_search)),
                ),
            ),
    )
}

/// Progress bar and cancel button while files are being compared.
fn render_search_progress(progress: &DuplicateProgress, cx: &mut Context<LegaApp>) -> AnyElement {
    let fraction = progress.fraction();
    centered_card(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        if progress.job().is_cancelled() {
                            t!("common.cancelling")
                        } else {
                            t!("duplicates.comparing")
                        },
                    ))
                    .child(
                        div()
                            .text_color(theme::muted())
                            .child(format!("{:.0}%", fraction * 100.)),
                    ),
            )
            .child(
                div()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .bg(theme::border())
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(theme::accent()),
                    ),
            )
            .child(
                div().flex().justify_end().child(
                    button("dup-cancel", t!("common.cancel"), false)
                        .on_click(cx.listener(LegaApp::cancel_duplicate_search)),
                ),
            ),
    )
}

/// One card per duplicate group: a header with the file name, copy count
/// and savings, then a row per copy.
fn render_group_card(
    tree: &FileTree,
    group_ix: usize,
    group: &DuplicateGroup,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let root = tree.root_path();
    let first = tree.node(group.ids[0]);
    let header = div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme::border())
        .child(
            div()
                .size(px(10.))
                .rounded_full()
                .bg(category_color(first.category, 0.5, false)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(first.name.to_string()),
        )
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(theme::muted())
                .child({
                    let (n, size) = (group.ids.len(), format_size(group.size));
                    t!("duplicates.copies", n, size)
                }),
        )
        .child(
            div()
                .flex_none()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::warn())
                .child({
                    let saved = format_size(group.wasted());
                    t!("duplicates.group_saves", saved)
                }),
        );

    let rows: Vec<AnyElement> = group
        .ids
        .iter()
        .enumerate()
        .map(|(row_ix, &id)| {
            // Unique element ids per (group, row).
            let element_ix = group_ix * 1000 + row_ix;
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1p5()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_ellipsis_start()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(path_relative_to(&tree.path_of(id), root)),
                )
                .child(
                    small_button(("dup-reveal", element_ix), t!("common.show"), false).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(id, cx)),
                    ),
                )
                .child(
                    small_button(("dup-trash", element_ix), t!("common.trash_short"), true)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.request_trash(id, window, cx)
                        })),
                )
                .into_any_element()
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .rounded_lg()
        .bg(theme::surface())
        .border_1()
        .border_color(theme::border())
        .child(header)
        .children(rows)
        .into_any_element()
}
