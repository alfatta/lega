//! Tab "Duplikat": cari file yang isinya sama persis.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, ClickEvent, Context, FontWeight, Task, div, prelude::*, px, relative};

use super::cleanup_ui::trash_name;
use super::{LegaApp, Phase, button, root_label};
use crate::duplicates::{self, Candidate, Group};
use crate::scan::{Tree, format_count, format_size};
use crate::theme;
use crate::treemap_view::category_color;

const MAX_GROUPS_SHOWN: usize = 200;

pub(crate) enum DupState {
    NotStarted,
    Running {
        progress: Arc<duplicates::Progress>,
        _task: Task<()>,
    },
    Done {
        groups: Vec<Group>,
    },
}

impl LegaApp {
    fn start_duplicates(&mut self, _: &ClickEvent, _: &mut gpui::Window, cx: &mut Context<Self>) {
        let Phase::Done { result, .. } = &self.phase else {
            return;
        };
        let tree = &result.tree;
        let candidates: Vec<Candidate> = tree
            .files()
            .filter(|&id| tree.node(id).size >= duplicates::MIN_SIZE)
            .map(|id| Candidate {
                id,
                path: tree.path_of(id),
                size: tree.node(id).size,
            })
            .collect();

        let progress = Arc::new(duplicates::Progress::default());
        let worker = cx.background_executor().spawn({
            let progress = progress.clone();
            async move { duplicates::find(candidates, &progress) }
        });
        let task = cx.spawn({
            let progress = progress.clone();
            async move |this, cx| {
                while !progress.is_finished() {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        progress.cancel();
                        return;
                    }
                }
                let groups = worker.await;
                this.update(cx, |this, cx| {
                    this.dup = match groups {
                        Some(groups) => DupState::Done { groups },
                        None => DupState::NotStarted,
                    };
                    cx.notify();
                })
                .ok();
            }
        });
        self.dup = DupState::Running {
            progress,
            _task: task,
        };
        cx.notify();
    }

    fn cancel_duplicates(&mut self, _: &ClickEvent, _: &mut gpui::Window, cx: &mut Context<Self>) {
        if let DupState::Running { progress, .. } = &self.dup {
            progress.cancel();
            cx.notify();
        }
    }

    pub(crate) fn render_duplicates(&self, tree: &Tree, cx: &mut Context<Self>) -> AnyElement {
        match &self.dup {
            DupState::NotStarted => centered_card(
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
                                .on_click(cx.listener(Self::start_duplicates)),
                        ),
                    ),
            ),
            DupState::Running { progress, .. } => {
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
                                    if progress.is_cancelled() {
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
                                    .on_click(cx.listener(Self::cancel_duplicates)),
                            ),
                        ),
                )
            }
            DupState::Done { groups } => self.render_groups(tree, groups, cx),
        }
    }

    fn render_groups(&self, tree: &Tree, groups: &[Group], cx: &mut Context<Self>) -> AnyElement {
        // Buang item yang sudah dipindah ke Trash; grup dengan < 2 file bukan duplikat lagi.
        let live: Vec<Group> = groups
            .iter()
            .filter_map(|g| {
                let ids: Vec<_> = g
                    .ids
                    .iter()
                    .copied()
                    .filter(|&id| !tree.is_removed(id))
                    .collect();
                (ids.len() > 1).then_some(Group { size: g.size, ids })
            })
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

        let wasted: u64 = live.iter().map(Group::wasted).sum();
        let root = tree.root_path().to_path_buf();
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
                let groups = format_count(live.len() as u64);
                let trash = trash_name();
                t!("duplicates.summary", groups, trash)
            }));

        let list =
            div()
                .id("dup-list")
                .flex_1()
                .overflow_y_scroll()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .children(live.into_iter().take(MAX_GROUPS_SHOWN).enumerate().map(
                    |(gi, group)| {
                        let first = tree.node(group.ids[0]);
                        let header = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(theme::border())
                            .child(div().size(px(10.)).rounded_full().bg(category_color(
                                first.category,
                                0.5,
                                false,
                            )))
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

                        let rows = group.ids.iter().enumerate().map(|(ri, &id)| {
                            let path = tree.path_of(id);
                            let shown = path
                                .strip_prefix(&root)
                                .unwrap_or(&path)
                                .display()
                                .to_string();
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
                                        .child(shown),
                                )
                                .child(
                                    small_button(
                                        ("dup-reveal", gi * 1000 + ri),
                                        t!("common.show"),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _, cx| this.reveal(id, cx),
                                    )),
                                )
                                .child(
                                    small_button(
                                        ("dup-trash", gi * 1000 + ri),
                                        t!("common.trash_short"),
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.request_trash(id, window, cx)
                                        },
                                    )),
                                )
                        });

                        div()
                            .flex()
                            .flex_col()
                            .rounded_lg()
                            .bg(theme::surface())
                            .border_1()
                            .border_color(theme::border())
                            .child(header)
                            .children(rows)
                    },
                ));

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(summary)
            .child(list)
            .into_any_element()
    }
}

pub(crate) fn centered_card(content: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(500.))
                .p_6()
                .rounded_lg()
                .bg(theme::surface())
                .border_1()
                .border_color(theme::border())
                .child(content),
        )
        .into_any_element()
}

pub(crate) fn small_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .px_2()
        .py_0p5()
        .rounded_md()
        .text_xs()
        .cursor_pointer()
        .border_1()
        .border_color(theme::border())
        .when(danger, |b| b.text_color(theme::danger()))
        .hover(|s| s.bg(theme::surface_hover()))
        .child(label)
}
