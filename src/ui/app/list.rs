//! The "List" tab: the open folder's children as rows, largest first.

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, div, prelude::*, px,
    relative, uniform_list,
};

use super::{LegaApp, Phase};
use crate::domain::file_tree::{FileNode, FileTree, NodeId, NodeKind};
use crate::ui::format::{files_text, format_size};
use crate::ui::theme::{self, category_color};

/// Height of one row, required by the virtualized list.
const ROW_HEIGHT: f32 = 36.;
/// Rows using more than this share of the folder get a red bar.
const DOMINANT_SHARE: f32 = 0.5;

impl LegaApp {
    /// Renders a virtualized list of `folder`'s children; only visible rows
    /// are built.
    pub(super) fn render_list(&self, folder: &FileNode, cx: &mut Context<Self>) -> AnyElement {
        let folder_size = folder.size.max(1);
        uniform_list(
            "entries",
            folder.children.len(),
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                let Phase::Exploring(workspace) = &this.phase else {
                    return Vec::new();
                };
                let tree = workspace.tree();
                let children = &tree.node(workspace.current()).children;
                range
                    .filter_map(|ix| children.get(ix).map(|&id| (ix, id)))
                    .map(|(ix, id)| {
                        let row = RowProps {
                            id,
                            ix,
                            folder_size,
                            selected: workspace.selected() == Some(id),
                        };
                        render_row(tree, row, cx)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.list_scroll)
        .size_full()
        .into_any_element()
    }
}

/// Inputs for rendering one list row.
struct RowProps {
    id: NodeId,
    /// Row index, used for stable element ids.
    ix: usize,
    /// Size of the open folder (never zero), for the share bar.
    folder_size: u64,
    selected: bool,
}

/// One row: category marker, name, share bar, percentage, size, and a
/// "Trash" button that appears on hover.
fn render_row(tree: &FileTree, row: RowProps, cx: &mut Context<LegaApp>) -> AnyElement {
    let RowProps {
        id,
        ix,
        folder_size,
        selected,
    } = row;
    let node = tree.node(id);
    let fraction = node.size as f32 / folder_size as f32;
    let is_dir = node.kind == NodeKind::Dir;
    let swatch = category_color(node.category, 0.5, false);
    let detail = match node.kind {
        NodeKind::Dir => files_text(node.file_count),
        NodeKind::Symlink => t!("list.alias").to_string(),
        NodeKind::File | NodeKind::Other => String::new(),
    };

    div()
        .id(("row", ix))
        .w_full()
        .h(px(ROW_HEIGHT))
        .px_4()
        .flex()
        .items_center()
        .gap_3()
        .border_b_1()
        .border_color(theme::surface())
        .group("row")
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface_hover()))
        .when(selected, |row| row.bg(theme::surface_hover()))
        // Folder: click to open. File: click to select.
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if is_dir {
                this.navigate(id, cx)
            } else {
                this.toggle_selection(id, cx)
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| this.toggle_selection(id, cx)),
        )
        // Folders get a square marker, files a round one, colored by category.
        .child(
            div()
                .size(px(10.))
                .when(is_dir, |d| d.rounded_sm())
                .when(!is_dir, |d| d.rounded_full())
                .bg(swatch),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .items_baseline()
                .gap_2()
                .overflow_hidden()
                .child(div().truncate().child(node.name.to_string()))
                .when(node.incomplete, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme::warn())
                            .child(t!("list.partial")),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted())
                        .whitespace_nowrap()
                        .child(detail),
                ),
        )
        .child(
            div()
                .w(px(140.))
                .h(px(6.))
                .rounded_full()
                .bg(theme::border())
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction.clamp(0., 1.)))
                        .rounded_full()
                        .bg(if fraction > DOMINANT_SHARE {
                            theme::danger()
                        } else {
                            theme::accent()
                        }),
                ),
        )
        .child(
            div()
                .w(px(44.))
                .text_xs()
                .text_right()
                .text_color(theme::muted())
                .child(format!("{:.0}%", fraction * 100.)),
        )
        .child(
            div()
                .w(px(76.))
                .text_right()
                .font_weight(FontWeight::MEDIUM)
                .child(format_size(node.size)),
        )
        .child(
            div()
                .id(("row-trash", ix))
                .flex_none()
                .px_2()
                .py_1()
                .rounded_md()
                .text_xs()
                .text_color(theme::danger())
                .opacity(0.)
                .group_hover("row", |s| s.opacity(1.))
                .hover(|s| s.bg(theme::border()))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.request_trash(id, window, cx);
                }))
                .child(t!("common.trash_short")),
        )
        .into_any_element()
}
