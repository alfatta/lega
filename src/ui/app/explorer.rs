//! The exploring screen frame: header with breadcrumb and tabs, category
//! legend, the active tab's content, footer and the skipped-locations panel.

use gpui::{AnyElement, ClickEvent, Context, FontWeight, Window, div, prelude::*, px};

use super::{ACTION_BAR_HEIGHT, FOOTER_HEIGHT, HEADER_HEIGHT, LEGEND_HEIGHT, LegaApp, ViewMode};
use crate::application::workspace::Workspace;
use crate::domain::category::ranked_categories;
use crate::domain::file_tree::{FileTree, NodeId};
use crate::domain::scan_report::ScanReport;
use crate::ui::components::{button, drag_area};
use crate::ui::format::{
    files_text, format_count, format_size, path_relative_to, percent_of, root_label,
};
use crate::ui::labels::{category_label, skip_reason_label};
use crate::ui::theme::{self, category_color};

/// Width reserved at the left of the header for the macOS window buttons.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHT_SPACE: f32 = 80.;
#[cfg(not(target_os = "macos"))]
const TRAFFIC_LIGHT_SPACE: f32 = 16.;

/// Breadcrumbs deeper than this collapse their middle into "…".
const MAX_BREADCRUMB_ITEMS: usize = 5;
/// Trailing levels kept visible when the breadcrumb collapses.
const BREADCRUMB_TAIL: usize = 3;

impl LegaApp {
    /// Renders the whole exploring screen for `workspace`.
    pub(super) fn render_explorer(
        &self,
        workspace: &Workspace,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tree = workspace.tree();
        let current = workspace.current();
        let action_bar = self.render_action_bar(workspace, cx);
        let folder_view = matches!(self.view, ViewMode::Treemap | ViewMode::List);

        let content = match self.view {
            ViewMode::Duplicates => self.render_duplicates(tree, cx),
            ViewMode::Review => self.render_review(tree, cx),
            ViewMode::Treemap | ViewMode::List if !has_visible_content(tree, current) => {
                render_empty_folder(tree, current)
            }
            ViewMode::Treemap => {
                let reserved = if action_bar.is_some() {
                    ACTION_BAR_HEIGHT
                } else {
                    0.
                };
                self.render_treemap(workspace, reserved, window, cx)
            }
            ViewMode::List => self.render_list(tree.node(current), cx),
        };

        let body = div()
            .flex_1()
            .relative()
            .overflow_hidden()
            .child(content)
            .when(self.show_skipped, |el| {
                el.child(self.render_skipped_panel(workspace.report(), cx))
            });

        div()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.render_header(tree, current, cx))
            .when(folder_view, |el| el.child(render_legend(tree, current)))
            .child(body)
            .children(action_bar)
            .child(self.render_footer(workspace, cx))
            .into_any_element()
    }

    /// The top bar: window controls space, "Up", breadcrumb, folder total,
    /// freed-space chip, tabs, "New scan" and settings.
    fn render_header(
        &self,
        tree: &FileTree,
        current: NodeId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let node = tree.node(current);
        let at_root = node.parent.is_none();

        div()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .pr_4()
            .border_b_1()
            .border_color(theme::border())
            // Room for the macOS window buttons, also usable to drag the window.
            .child(
                drag_area("drag-left")
                    .flex_none()
                    .w(px(TRAFFIC_LIGHT_SPACE))
                    .h_full(),
            )
            .child(
                button("up", t!("header.up"), false)
                    .flex_none()
                    .when(at_root, |b| b.opacity(0.4))
                    .on_click(cx.listener(Self::go_up)),
            )
            .child(
                // When space runs out, clip from the left so the open folder stays visible.
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .justify_end()
                    .child(render_breadcrumb(tree, current, cx)),
            )
            .child(drag_area("drag-mid").flex_1().h_full())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child(format_size(node.size)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(files_text(node.file_count)),
                    ),
            )
            .children(self.render_freed_chip())
            .child(self.render_view_toggle(cx))
            .child(
                button("new-scan", t!("header.new_scan"), false)
                    .flex_none()
                    .on_click(cx.listener(Self::new_scan)),
            )
            .child(self.settings_button(cx))
            .into_any_element()
    }

    /// The segmented control switching between the four tabs.
    fn render_view_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, mode: ViewMode| {
            let active = self.view == mode;
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .when(active, |el| {
                    el.bg(theme::surface_hover())
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!active, |el| {
                    el.text_color(theme::muted())
                        .hover(|s| s.text_color(theme::text()))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_view(mode, window, cx)
                }))
                .child(label)
        };
        div()
            .flex_none()
            .flex()
            .p(px(3.))
            .gap_1()
            .rounded_lg()
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .child(tab(
                "view-treemap",
                t!("header.view_treemap"),
                ViewMode::Treemap,
            ))
            .child(tab("view-list", t!("header.view_list"), ViewMode::List))
            .child(tab(
                "view-dup",
                t!("header.view_duplicates"),
                ViewMode::Duplicates,
            ))
            .child(tab(
                "view-review",
                t!("header.view_review"),
                ViewMode::Review,
            ))
    }

    /// The bottom bar: details of the hovered item, or a scan summary with a
    /// hint for the active tab; plus the "N skipped" toggle.
    fn render_footer(&self, workspace: &Workspace, cx: &mut Context<Self>) -> AnyElement {
        let tree = workspace.tree();
        let report = workspace.report();
        let left = match self.hovered {
            Some(id) => {
                let current = workspace.current();
                let node = tree.node(id);
                let share = percent_of(node.size, tree.node(current).size);
                let relative = path_relative_to(&tree.path_of(id), &tree.path_of(current));
                div()
                    .flex()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_color(theme::text())
                            .font_weight(FontWeight::MEDIUM)
                            .whitespace_nowrap()
                            .child(format_size(node.size)),
                    )
                    .child(div().whitespace_nowrap().child(format!("{share:.1}%")))
                    .child(div().text_color(theme::text()).truncate().child(relative))
                    .into_any_element()
            }
            None => div()
                .child({
                    let files = format_count(report.scanned_files);
                    let secs = report.elapsed.as_secs_f32();
                    let hint = match self.view {
                        ViewMode::Treemap => t!("footer.hint_treemap"),
                        ViewMode::List => t!("footer.hint_list"),
                        ViewMode::Duplicates => t!("footer.hint_duplicates"),
                        ViewMode::Review => t!("footer.hint_review"),
                    };
                    t!("footer.summary", files, secs = format!("{secs:.1}"), hint)
                })
                .truncate()
                .into_any_element(),
        };

        div()
            .h(px(FOOTER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_4()
            .border_t_1()
            .border_color(theme::border())
            .text_xs()
            .text_color(theme::muted())
            .child(div().flex_1().overflow_hidden().child(left))
            .when(report.skipped_count > 0, |el| {
                el.child(
                    div()
                        .id("skipped-toggle")
                        .flex_none()
                        .cursor_pointer()
                        .text_color(theme::warn())
                        .hover(|s| s.underline())
                        .on_click(cx.listener(Self::toggle_skipped))
                        .child(if report.skipped_count == 1 {
                            t!("footer.skipped_one").to_string()
                        } else {
                            let n = format_count(report.skipped_count);
                            t!("footer.skipped", n)
                        }),
                )
            })
            .into_any_element()
    }

    /// A side panel listing sample locations the scan had to skip, and why.
    fn render_skipped_panel(&self, report: &ScanReport, cx: &mut Context<Self>) -> AnyElement {
        let root = report.tree.root_path();
        let not_listed = report
            .skipped_count
            .saturating_sub(report.skipped.len() as u64);
        div()
            .id("skipped-panel")
            // Swallow clicks and hovers so they do not reach the treemap behind.
            .occlude()
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(460.))
            .flex()
            .flex_col()
            .bg(theme::surface())
            .border_l_1()
            .border_color(theme::border())
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme::border())
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t!("skipped.title")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(t!("skipped.description")),
                            ),
                    )
                    .child(
                        button("close-skipped", t!("common.close"), false)
                            .flex_none()
                            .on_click(cx.listener(Self::toggle_skipped)),
                    ),
            )
            .child(
                div()
                    .id("skipped-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_4()
                    .py_2()
                    .children(report.skipped.iter().map(|entry| {
                        div()
                            .py_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .child(path_relative_to(&entry.path, root)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(skip_reason_label(&entry.reason)),
                            )
                    }))
                    .when(not_listed > 0, |el| {
                        el.child(div().py_2().text_xs().text_color(theme::muted()).child({
                            let n = format_count(not_listed);
                            t!("skipped.more", n)
                        }))
                    }),
            )
            .into_any_element()
    }
}

/// Whether the folder has anything to draw in the treemap or list.
fn has_visible_content(tree: &FileTree, folder: NodeId) -> bool {
    let node = tree.node(folder);
    !node.children.is_empty() && node.size > 0
}

/// Placeholder for a folder with nothing to show, explaining why.
fn render_empty_folder(tree: &FileTree, folder: NodeId) -> AnyElement {
    let node = tree.node(folder);
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme::muted())
        .child(if node.incomplete {
            t!("folder.no_permission")
        } else if node.children.is_empty() {
            t!("folder.empty")
        } else {
            t!("folder.zero_size")
        })
        .into_any_element()
}

/// Clickable path from the root to the open folder. Deep paths show the
/// root, "…", then the last few levels.
fn render_breadcrumb(
    tree: &FileTree,
    current: NodeId,
    cx: &mut Context<LegaApp>,
) -> impl IntoElement {
    let chain = tree.ancestry(current);
    // `None` stands for the collapsed "…" item.
    let shown: Vec<Option<NodeId>> = if chain.len() > MAX_BREADCRUMB_ITEMS {
        let mut items = vec![Some(chain[0]), None];
        items.extend(
            chain[chain.len() - BREADCRUMB_TAIL..]
                .iter()
                .copied()
                .map(Some),
        );
        items
    } else {
        chain.iter().copied().map(Some).collect()
    };
    let last = shown.len() - 1;

    let mut row = div().flex_none().flex().items_center().gap_1();
    for (i, item) in shown.into_iter().enumerate() {
        if i > 0 {
            row = row.child(div().flex_none().text_color(theme::muted()).child("›"));
        }
        let Some(id) = item else {
            row = row.child(div().flex_none().text_color(theme::muted()).child("…"));
            continue;
        };
        let label = if id == FileTree::ROOT {
            root_label(tree)
        } else {
            tree.node(id).name.to_string()
        };
        let crumb = div()
            .id(("crumb", id as usize))
            .px_1()
            .rounded_sm()
            .whitespace_nowrap()
            .flex_none()
            .when(i == last, |el| el.font_weight(FontWeight::SEMIBOLD))
            .when(i != last, |el| {
                el.text_color(theme::muted())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::surface_hover()).text_color(theme::text()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(id, cx)))
            })
            .child(label);
        row = row.child(crumb);
    }
    row
}

/// Color legend: the file categories inside the open folder and their share.
fn render_legend(tree: &FileTree, current: NodeId) -> impl IntoElement {
    let breakdown = tree.breakdown(current);
    let total: u64 = breakdown.iter().sum();

    div()
        .h(px(LEGEND_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap_4()
        .px_4()
        .overflow_hidden()
        .border_b_1()
        .border_color(theme::border())
        .text_xs()
        .children(
            ranked_categories(&breakdown)
                .into_iter()
                .map(|(category, size)| {
                    let share = percent_of(size, total);
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .size(px(9.))
                                .rounded_sm()
                                .bg(category_color(category, 0.5, false)),
                        )
                        .child(div().child(category_label(category)))
                        .child(div().text_color(theme::muted()).child(if share >= 1. {
                            format!("{share:.0}%")
                        } else {
                            "<1%".into()
                        }))
                }),
        )
}
