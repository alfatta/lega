//! Tampilan treemap: kotak sebanding ukuran, dua tingkat.
//!
//! Tingkat pertama adalah isi folder yang sedang dibuka. Kotak folder yang cukup
//! besar ikut menampilkan isinya (tingkat kedua), supaya file besar yang terselip
//! di dalam subfolder langsung kelihatan.

use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, Hsla, MouseButton, MouseDownEvent,
    SharedString, Window, div, hsla, prelude::*, px,
};

use crate::app::{FOOTER_HEIGHT, HEADER_HEIGHT, LEGEND_HEIGHT, LegaApp, files_text, root_label};
use crate::category::Category;
use crate::scan::{Kind, NodeId, Tree, format_count, format_size};
use crate::theme;
use crate::treemap::{Rect, squarify};

const PADDING: f32 = 8.;
/// Jarak antar kotak.
const GAP: f32 = 2.;
const LABEL_HEIGHT: f32 = 20.;
const MAX_TOP_ITEMS: usize = 160;
const MAX_NESTED_ITEMS: usize = 48;
/// Item yang kotaknya lebih kecil dari ini digabung jadi "lainnya".
const MIN_TOP_AREA: f32 = 18. * 18.;
const MIN_NESTED_AREA: f32 = 10. * 10.;

#[derive(Clone, Copy)]
enum Entry {
    Node(NodeId),
    /// Gabungan item kecil yang tidak muat digambar satu per satu.
    Rest {
        count: usize,
        size: u64,
    },
}

impl Entry {
    fn size(self, tree: &Tree) -> u64 {
        match self {
            Entry::Node(id) => tree.node(id).size,
            Entry::Rest { size, .. } => size,
        }
    }
}

/// Susun isi `parent` ke dalam `bounds`.
fn layout(
    tree: &Tree,
    parent: NodeId,
    bounds: Rect,
    max_items: usize,
    min_area: f32,
) -> Vec<(Entry, Rect)> {
    let node = tree.node(parent);
    let total = node.size.max(1) as f64;
    let area = (bounds.w * bounds.h) as f64;

    let children: Vec<NodeId> = node
        .children
        .iter()
        .copied()
        .filter(|&c| tree.node(c).size > 0)
        .collect();
    let keep = children
        .iter()
        .take(max_items)
        .take_while(|&&c| (tree.node(c).size as f64 / total * area) as f32 >= min_area)
        .count();

    let mut entries: Vec<Entry> = children[..keep].iter().map(|&c| Entry::Node(c)).collect();
    let rest = &children[keep..];
    if !rest.is_empty() {
        let size = rest.iter().map(|&c| tree.node(c).size).sum();
        entries.push(Entry::Rest {
            count: rest.len(),
            size,
        });
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.size(tree)));

    let sizes: Vec<u64> = entries.iter().map(|e| e.size(tree)).collect();
    entries.into_iter().zip(squarify(&sizes, bounds)).collect()
}

/// `reserved`: tinggi tambahan yang dipakai elemen lain (misalnya action bar).
pub fn render(
    tree: &Tree,
    current: NodeId,
    hovered: Option<NodeId>,
    selected: Option<NodeId>,
    reserved: f32,
    window: &Window,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let viewport = window.viewport_size();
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
    let parent_size = tree.node(current).size.max(1);
    let parent_name: SharedString = if current == Tree::ROOT {
        root_label(tree).into()
    } else {
        tree.node(current).name.to_string().into()
    };

    let tiles = layout(tree, current, bounds, MAX_TOP_ITEMS, MIN_TOP_AREA)
        .into_iter()
        .enumerate()
        .map(|(ix, (entry, rect))| {
            let ctx = TileCtx {
                parent_size,
                parent_name: parent_name.clone(),
                hovered,
                selected,
            };
            render_top_tile(tree, entry, rect, ix, &ctx, cx)
        });

    div()
        .size_full()
        .p(px(PADDING))
        .child(div().relative().size_full().children(tiles))
        .into_any_element()
}

struct TileCtx {
    parent_size: u64,
    parent_name: SharedString,
    hovered: Option<NodeId>,
    selected: Option<NodeId>,
}

fn render_top_tile(
    tree: &Tree,
    entry: Entry,
    rect: Rect,
    ix: usize,
    ctx: &TileCtx,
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

    let Entry::Node(id) = entry else {
        let Entry::Rest { count, size } = entry else {
            unreachable!()
        };
        return rest_tile(tile.id(("rest", ix)), inner, count, size, ctx, cx);
    };

    let node = tree.node(id);
    let is_dir = node.kind == Kind::Dir;
    let is_hovered = ctx.hovered == Some(id);
    // Variasi kecerahan supaya kotak bersebelahan dengan jenis sama tetap terbedakan.
    let shade = (ix % 3) as f32 * 0.025;
    let base = category_color(
        node.category,
        if is_dir { 0.24 } else { 0.38 } + shade,
        is_hovered,
    );
    let show_label = inner.w >= 44. && inner.h >= 18.;
    let nested_area = inner.inset(GAP + 1., LABEL_HEIGHT, GAP + 1., GAP + 1.);
    let show_nested = is_dir && nested_area.w >= 40. && nested_area.h >= 30.;

    let mut tile = tile
        .id(("tile", id as usize))
        .bg(base)
        .cursor_pointer()
        .when(ctx.selected == Some(id), |el| {
            el.border_2().border_color(gpui::white())
        })
        // Folder: klik untuk membuka. File: klik untuk memilih.
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if is_dir {
                this.navigate(id, cx)
            } else {
                this.select(id, cx)
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| this.select(id, cx)),
        )
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.set_hovered(Some(id), cx);
            } else if this_hovered_is(this, id) {
                this.set_hovered(None, cx);
            }
        }))
        .tooltip(tooltip_for(tree, id, ctx));

    if show_nested {
        // Header berisi nama folder, lalu isinya di bawah.
        tile = tile.child(label_bar(
            node.name.to_string(),
            node.size,
            LABEL_HEIGHT,
            inner.w,
        ));
        let nested_ctx = TileCtx {
            parent_size: ctx.parent_size,
            parent_name: ctx.parent_name.clone(),
            hovered: ctx.hovered,
            selected: ctx.selected,
        };
        for (sub_ix, (sub, r)) in layout(tree, id, nested_area, MAX_NESTED_ITEMS, MIN_NESTED_AREA)
            .into_iter()
            .enumerate()
        {
            tile = tile.child(render_nested_tile(
                tree,
                id,
                sub,
                r,
                sub_ix,
                &nested_ctx,
                cx,
            ));
        }
    } else if show_label {
        tile = tile.child(centered_label(node.name.to_string(), node.size, inner));
    }
    tile.into_any_element()
}

fn render_nested_tile(
    tree: &Tree,
    parent: NodeId,
    entry: Entry,
    rect: Rect,
    ix: usize,
    ctx: &TileCtx,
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
        Entry::Node(id) => id,
        Entry::Rest { count, size } => {
            return tile
                .id(("nested-rest", parent as usize * 64 + ix))
                .bg(hsla(0., 0., 0.30, 0.5))
                .tooltip(simple_tooltip(
                    t!("treemap.more_small_items", count),
                    vec![format_size(size), t!("treemap.click_open_folder").into()],
                ))
                .when(inner.w >= 50. && inner.h >= 16., |el| {
                    el.child(small_text(format!("+{count}"), inner))
                })
                .into_any_element();
        }
    };

    let node = tree.node(id);
    let is_dir = node.kind == Kind::Dir;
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
                this.select(id, cx)
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.select(id, cx)
            }),
        )
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.set_hovered(Some(id), cx);
            } else if this_hovered_is(this, id) {
                // Kursor kembali ke kotak induknya.
                this.set_hovered(Some(parent), cx);
            }
        }))
        .tooltip(tooltip_for(tree, id, ctx))
        .when(inner.w >= 56. && inner.h >= 28., |el| {
            el.child(centered_label(node.name.to_string(), node.size, inner))
        })
        .into_any_element()
}

fn rest_tile(
    tile: gpui::Stateful<gpui::Div>,
    inner: Rect,
    count: usize,
    size: u64,
    ctx: &TileCtx,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let pct = size as f64 * 100. / ctx.parent_size as f64;
    let n = format_count(count as u64);
    tile.bg(theme::rest_tile(false))
        .cursor_pointer()
        .hover(|s| s.bg(theme::rest_tile(true)))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_list(cx)))
        .tooltip(simple_tooltip(
            t!("treemap.more_small_items", count = n),
            vec![
                format!("{}  ·  {pct:.1}%", format_size(size)),
                t!("treemap.click_see_list").into(),
            ],
        ))
        .when(inner.w >= 44. && inner.h >= 18., |el| {
            el.child(centered_label(t!("treemap.more_label", n), size, inner))
        })
        .into_any_element()
}

fn this_hovered_is(this: &LegaApp, id: NodeId) -> bool {
    this.hovered() == Some(id)
}

pub(crate) fn category_color(category: Category, lightness: f32, hovered: bool) -> Hsla {
    let (hue, sat) = category.hue_sat();
    hsla(
        hue,
        sat,
        if hovered { lightness + 0.10 } else { lightness },
        1.,
    )
}

fn label_bar(name: String, size: u64, height: f32, width: f32) -> impl IntoElement {
    // Kotak sempit: ukuran disembunyikan dulu, lalu nama, supaya tidak jadi "..".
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
        .text_color(hsla(0., 0., 1., 0.92))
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
                    .text_color(hsla(0., 0., 1., 0.7))
                    .child(format_size(size)),
            )
        })
}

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
        .text_color(hsla(0., 0., 1., 0.92))
        .overflow_hidden()
        .child(div().max_w_full().truncate().child(name))
        .when(two_lines, |el| {
            el.child(
                div()
                    .text_color(hsla(0., 0., 1., 0.7))
                    .whitespace_nowrap()
                    .child(format_size(size)),
            )
        })
}

fn small_text(text: String, rect: Rect) -> impl IntoElement {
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

fn tooltip_for(
    tree: &Tree,
    id: NodeId,
    ctx: &TileCtx,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let node = tree.node(id);
    let pct = node.size as f64 * 100. / ctx.parent_size as f64;
    let (size, parent) = (format_size(node.size), &ctx.parent_name);
    let mut lines = vec![t!(
        "treemap.tooltip_share",
        size,
        pct = format!("{pct:.1}"),
        parent
    )];
    match node.kind {
        Kind::Dir => {
            let files = files_text(node.file_count);
            lines.push(t!("treemap.folder_files", files));
            if node.incomplete {
                lines.push(t!("treemap.partial_read").into());
            }
            lines.push(t!("treemap.click_open_or_select").into());
        }
        Kind::Symlink => lines.push(t!("treemap.alias_click_select").into()),
        _ => lines.push(t!("treemap.click_select").into()),
    }
    simple_tooltip(node.name.to_string(), lines)
}

pub(crate) fn simple_tooltip(
    title: String,
    lines: Vec<String>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let title: SharedString = title.into();
    let lines: Vec<SharedString> = lines.into_iter().map(Into::into).collect();
    move |_, cx| {
        cx.new(|_| Tooltip {
            title: title.clone(),
            lines: lines.clone(),
        })
        .into()
    }
}

struct Tooltip {
    title: SharedString,
    lines: Vec<SharedString>,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(360.))
            .px_3()
            .py_2()
            .rounded_md()
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .text_xs()
            .text_color(theme::text())
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .children(
                self.lines
                    .iter()
                    .map(|l| div().text_color(theme::muted()).child(l.clone())),
            )
    }
}
