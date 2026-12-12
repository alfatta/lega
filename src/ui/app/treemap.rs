//! The "Treemap" tab: tiles sized by disk usage, two levels deep.
//!
//! The first level is the content of the open folder. Folder tiles that are
//! large enough also show their own content (the second level), so big files
//! tucked away in subfolders are visible at a glance.

use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, div, hsla, prelude::*, px,
};

use super::{FOOTER_HEIGHT, HEADER_HEIGHT, LEGEND_HEIGHT, LegaApp};
use crate::application::workspace::Workspace;
use crate::domain::file_tree::{FileTree, NodeId, NodeKind};
use crate::ui::components::simple_tooltip;
use crate::ui::format::{files_text, format_count, format_size, percent_of, root_label};
use crate::ui::theme::{self, category_color};
use crate::ui::treemap::layout::{TileEntry, layout_children};
use crate::ui::treemap::squarify::Rect;

/// Space around the whole treemap.
const PADDING: f32 = 8.;
/// Gap between top-level tiles.
const GAP: f32 = 2.;
/// Height of the name bar on folder tiles that show their content.
const LABEL_HEIGHT: f32 = 20.;
/// Maximum tiles drawn individually, per level.
const MAX_TOP_ITEMS: usize = 160;
const MAX_NESTED_ITEMS: usize = 48;
/// Items whose tile would be smaller than this (in square pixels) are merged
/// into a single "+N more" tile.
const MIN_TOP_AREA: f32 = 18. * 18.;
const MIN_NESTED_AREA: f32 = 10. * 10.;
/// Text colors drawn on top of the colored tiles.
const LABEL_TEXT: f32 = 0.92;
const LABEL_SUBTEXT: f32 = 0.7;

/// Values shared by every tile of one render pass.
struct TileContext {
    /// Size of the open folder (never zero), for percentages.
    folder_size: u64,
    /// Name of the open folder, used in tooltips.
    folder_name: SharedString,
    hovered: Option<NodeId>,
    selected: Option<NodeId>,
}

impl LegaApp {
    /// Renders the treemap of the open folder. `reserved` is extra vertical
    /// space taken by other elements (such as the action bar).
    pub(super) fn render_treemap(
        &self,
        workspace: &Workspace,
        reserved: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tree = workspace.tree();
        let current = workspace.current();
        let viewport = window.viewport_size();
        // Tiles are positioned absolutely, so their area is derived from the
        // window size minus the fixed-height bars around the treemap.
        let bounds = Rect::new(
            0.,
            0.,
            (f32::from(viewport.width) - 2. * PADDING).max(0.),
            (f32::from(viewport.height)
                - HEADER_HEIGHT
                - LEGEND_HEIGHT
                - FOOTER_HEIGHT
                - reserved
                - 2. * PADDING)
                .max(0.),
        );
        let ctx = TileContext {
            folder_size: tree.node(current).size.max(1),
            folder_name: if current == FileTree::ROOT {
                root_label(tree).into()
            } else {
                tree.node(current).name.to_string().into()
            },
            hovered: self.hovered,
            selected: workspace.selected(),
        };

        let tiles: Vec<AnyElement> =
            layout_children(tree, current, bounds, MAX_TOP_ITEMS, MIN_TOP_AREA)
                .into_iter()
                .enumerate()
                .map(|(ix, (entry, rect))| render_top_tile(tree, entry, rect, ix, &ctx, cx))
                .collect();

        div()
            .size_full()
            .p(px(PADDING))
            .child(div().relative().size_full().children(tiles))
            .into_any_element()
    }
}

/// A first-level tile. Large folder tiles get a name bar and nested tiles
/// for their own content; other tiles get a centered label when it fits.
fn render_top_tile(
    tree: &FileTree,
    entry: TileEntry,
    rect: Rect,
    ix: usize,
    ctx: &TileContext,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let inner = Rect::new(0., 0., (rect.w - GAP).max(0.), (rect.h - GAP).max(0.));
    let tile = div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(inner.w))
        .h(px(inner.h))
        .rounded(px(3.))
        .overflow_hidden();

    let id = match entry {
        TileEntry::Node(id) => id,
        TileEntry::Rest { count, size } => {
            return render_rest_tile(tile.id(("rest", ix)), inner, count, size, ctx, cx);
        }
    };

    let node = tree.node(id);
    let is_dir = node.kind == NodeKind::Dir;
    let is_hovered = ctx.hovered == Some(id);
    // Vary the lightness so neighbouring tiles of the same category stay distinguishable.
    let shade = (ix % 3) as f32 * 0.025;
    let base_lightness = if is_dir { 0.24 } else { 0.38 };
    let color = category_color(node.category, base_lightness + shade, is_hovered);
    let show_label = inner.w >= 44. && inner.h >= 18.;
    let nested_area = inner.inset(GAP + 1., LABEL_HEIGHT, GAP + 1., GAP + 1.);
    let show_nested = is_dir && nested_area.w >= 40. && nested_area.h >= 30.;

    let mut tile = tile
        .id(("tile", id as usize))
        .bg(color)
        .cursor_pointer()
        .when(ctx.selected == Some(id), |el| {
            el.border_2().border_color(gpui::white())
        })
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
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.set_hovered(Some(id), cx);
            } else if this.hovered == Some(id) {
                this.set_hovered(None, cx);
            }
        }))
        .tooltip(node_tooltip(tree, id, ctx));

    if show_nested {
        // Name bar on top, the folder's content below it.
        tile = tile.child(name_bar(
            node.name.to_string(),
            node.size,
            LABEL_HEIGHT,
            inner.w,
        ));
        let nested = layout_children(tree, id, nested_area, MAX_NESTED_ITEMS, MIN_NESTED_AREA);
        for (sub_ix, (sub_entry, sub_rect)) in nested.into_iter().enumerate() {
            tile = tile.child(render_nested_tile(
                tree, id, sub_entry, sub_rect, sub_ix, ctx, cx,
            ));
        }
    } else if show_label {
        tile = tile.child(centered_label(node.name.to_string(), node.size, inner));
    }
    tile.into_any_element()
}

/// A second-level tile inside the folder tile `parent`. Its handlers stop
/// propagation so clicks act on the inner item, not the folder.
fn render_nested_tile(
    tree: &FileTree,
    parent: NodeId,
    entry: TileEntry,
    rect: Rect,
    ix: usize,
    ctx: &TileContext,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let inner = Rect::new(rect.x, rect.y, (rect.w - 1.).max(0.), (rect.h - 1.).max(0.));
    let tile = div()
        .absolute()
        .left(px(inner.x))
        .top(px(inner.y))
        .w(px(inner.w))
        .h(px(inner.h))
        .rounded(px(2.))
        .overflow_hidden();

    let id = match entry {
        TileEntry::Node(id) => id,
        TileEntry::Rest { count, size } => {
            return tile
                .id(("nested-rest", parent as usize * 64 + ix))
                .bg(hsla(0., 0., 0.30, 0.5))
                .tooltip(simple_tooltip(
                    t!("treemap.more_small_items", count),
                    vec![format_size(size), t!("treemap.click_open_folder").into()],
                ))
                .when(inner.w >= 50. && inner.h >= 16., |el| {
                    el.child(faint_text(format!("+{count}"), inner))
                })
                .into_any_element();
        }
    };

    let node = tree.node(id);
    let is_dir = node.kind == NodeKind::Dir;
    let is_hovered = ctx.hovered == Some(id);
    let lightness = 0.40 + (ix % 3) as f32 * 0.03;
    tile.id(("nested", id as usize))
        .bg(category_color(node.category, lightness, is_hovered))
        .when(ctx.selected == Some(id), |el| {
            el.border_2().border_color(gpui::white())
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            if is_dir {
                this.navigate(id, cx)
            } else {
                this.toggle_selection(id, cx)
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_selection(id, cx)
            }),
        )
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.set_hovered(Some(id), cx);
            } else if this.hovered == Some(id) {
                // The cursor went back to the enclosing folder tile.
                this.set_hovered(Some(parent), cx);
            }
        }))
        .tooltip(node_tooltip(tree, id, ctx))
        .when(inner.w >= 56. && inner.h >= 28., |el| {
            el.child(centered_label(node.name.to_string(), node.size, inner))
        })
        .into_any_element()
}

/// The merged "+N more" tile; clicking it opens the List tab, where every
/// item is visible.
fn render_rest_tile(
    tile: Stateful<Div>,
    inner: Rect,
    count: usize,
    size: u64,
    ctx: &TileContext,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let share = percent_of(size, ctx.folder_size);
    let n = format_count(count as u64);
    tile.bg(theme::rest_tile(false))
        .cursor_pointer()
        .hover(|s| s.bg(theme::rest_tile(true)))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_list(cx)))
        .tooltip(simple_tooltip(
            t!("treemap.more_small_items", count = n),
            vec![
                format!("{}  ·  {share:.1}%", format_size(size)),
                t!("treemap.click_see_list").into(),
            ],
        ))
        .when(inner.w >= 44. && inner.h >= 18., |el| {
            el.child(centered_label(t!("treemap.more_label", n), size, inner))
        })
        .into_any_element()
}

/// The name bar of a folder tile that shows nested tiles. On narrow tiles
/// the size is hidden first, then the name, so it never degrades to "..".
fn name_bar(name: String, size: u64, height: f32, width: f32) -> impl IntoElement {
    let show_size = width >= 90.;
    let show_name = width >= 36.;
    div()
        .h(px(height))
        .px_1p5()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .text_xs()
        .text_color(hsla(0., 0., 1., LABEL_TEXT))
        .when(show_name, |el| {
            el.child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(name),
            )
        })
        .when(show_size, |el| {
            el.child(
                div()
                    .flex_none()
                    .text_color(hsla(0., 0., 1., LABEL_SUBTEXT))
                    .child(format_size(size)),
            )
        })
}

/// Name (and size, when there is room for two lines) centered in a tile.
fn centered_label(name: String, size: u64, rect: Rect) -> impl IntoElement {
    let two_lines = rect.h >= 34.;
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(px(rect.w))
        .h(px(rect.h))
        .px_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(hsla(0., 0., 1., LABEL_TEXT))
        .overflow_hidden()
        .child(div().max_w_full().truncate().child(name))
        .when(two_lines, |el| {
            el.child(
                div()
                    .text_color(hsla(0., 0., 1., LABEL_SUBTEXT))
                    .whitespace_nowrap()
                    .child(format_size(size)),
            )
        })
}

/// Dim centered text, used for "+N" on nested merged tiles.
fn faint_text(text: String, rect: Rect) -> impl IntoElement {
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(px(rect.w))
        .h(px(rect.h))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(hsla(0., 0., 1., 0.6))
        .child(text)
}

/// Tooltip describing a node: its share of the open folder, its content
/// for folders, and what clicking does.
fn node_tooltip(
    tree: &FileTree,
    id: NodeId,
    ctx: &TileContext,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let node = tree.node(id);
    let share = percent_of(node.size, ctx.folder_size);
    let (size, parent) = (format_size(node.size), &ctx.folder_name);
    let mut lines = vec![t!(
        "treemap.tooltip_share",
        size,
        pct = format!("{share:.1}"),
        parent
    )];
    match node.kind {
        NodeKind::Dir => {
            let files = files_text(node.file_count);
            lines.push(t!("treemap.folder_files", files));
            if node.incomplete {
                lines.push(t!("treemap.partial_read").into());
            }
            lines.push(t!("treemap.click_open_or_select").into());
        }
        NodeKind::Symlink => lines.push(t!("treemap.alias_click_select").into()),
        NodeKind::File | NodeKind::Other => lines.push(t!("treemap.click_select").into()),
    }
    simple_tooltip(node.name.to_string(), lines)
}
