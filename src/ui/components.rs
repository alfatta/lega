//! Small reusable UI building blocks: buttons, cards, tooltips and the
//! window drag area.

use gpui::{
    AnyElement, AnyView, App, Context, Div, ElementId, FontWeight, Hsla, MouseButton,
    MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb,
};

use super::theme;

/// A standard button. `primary` buttons use the accent color.
pub fn button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    let (bg, hover, fg): (Hsla, Hsla, Hsla) = if primary {
        (
            theme::accent().into(),
            theme::accent_hover().into(),
            rgb(0xffffff).into(),
        )
    } else {
        (
            theme::surface().into(),
            theme::surface_hover().into(),
            theme::text().into(),
        )
    };
    div()
        .id(id)
        .px_4()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(theme::border())
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label)
}

/// A red button for destructive actions such as moving to the Trash.
pub fn danger_button(id: &'static str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px_4()
        .py_2()
        .rounded_md()
        .bg(theme::danger_strong())
        .text_color(rgb(0xffffff))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.bg(theme::danger()))
        .child(label)
}

/// A compact bordered button for dense lists; `danger` colors its label red.
pub fn small_button(id: impl Into<ElementId>, label: &'static str, danger: bool) -> Stateful<Div> {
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

/// A labelled figure, e.g. "Files / 12,345", used on the scanning card.
pub fn stat(label: &'static str, value: String) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(div().text_xs().text_color(theme::muted()).child(label))
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
}

/// A fixed-width card centered in the available space.
pub fn centered_card(content: impl IntoElement) -> AnyElement {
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

/// An empty area that moves the window when dragged, standing in for the
/// title bar (which is transparent). Double-clicking zooms the window, like
/// a regular title bar.
pub fn drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, window, _| {
            if ev.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
}

/// Builds a tooltip with a bold `title` followed by muted `lines`.
pub fn simple_tooltip(
    title: String,
    lines: Vec<String>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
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

/// The view rendered by [`simple_tooltip`].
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
                    .map(|line| div().text_color(theme::muted()).child(line.clone())),
            )
    }
}
