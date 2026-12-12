//! Cleanup flow: selecting an item, confirming, moving it to the Trash in
//! the background, and reporting the result (toast and freed-space chip).

use std::time::Duration;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, SharedString, Window, div, hsla,
    prelude::*, px,
};

use super::{ACTION_BAR_HEIGHT, FOOTER_HEIGHT, LegaApp};
use crate::application::workspace::Workspace;
use crate::domain::cleanup::TrashError;
use crate::domain::file_tree::{FileTree, NodeId, NodeKind};
use crate::infrastructure::trash;
use crate::ui::components::{button, danger_button, simple_tooltip};
use crate::ui::format::{files_text, format_count, format_size, path_from_root_label, percent_of};
use crate::ui::labels::{move_to_trash_label, reveal_label, trash_error_message, trash_name};
use crate::ui::theme;

/// How long a toast stays on screen.
const TOAST_DURATION: Duration = Duration::from_secs(5);

/// A short message shown above the footer.
pub(super) struct Toast {
    message: SharedString,
    /// Errors get a red border and text.
    error: bool,
}

impl LegaApp {
    // ---------- Selection ----------

    /// Selects `id`, or clears the selection when it was already selected.
    pub(super) fn toggle_selection(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspace_mut() {
            workspace.toggle_selection(id);
            cx.notify();
        }
    }

    fn clear_selection(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspace_mut() {
            workspace.clear_selection();
            cx.notify();
        }
    }

    /// Reveals `id` in the system file manager.
    pub(super) fn reveal(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspace() {
            cx.reveal_path(&workspace.tree().path_of(id));
        }
    }

    // ---------- Moving to the Trash ----------

    /// Opens the confirmation dialog for moving `id` to the Trash.
    pub(super) fn request_trash(
        &mut self,
        id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == FileTree::ROOT {
            self.show_toast(t!("trash.cannot_trash_root").into(), true, cx);
            return;
        }
        if let Some(workspace) = self.workspace_mut() {
            workspace.select(id);
        }
        self.confirm = Some(id);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Closes the confirmation dialog, unless a move is already underway.
    fn cancel_trash(&mut self, cx: &mut Context<Self>) {
        if !self.trashing {
            self.confirm = None;
            cx.notify();
        }
    }

    /// Confirms the dialog and starts the move.
    fn confirm_trash(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.confirm {
            self.start_trash(id, cx);
        }
    }

    /// Moves `id` to the Trash on a background thread, without asking.
    /// Ignored while another move is still running.
    pub(super) fn start_trash(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if self.trashing {
            return;
        }
        let Some(workspace) = self.workspace() else {
            return;
        };
        let path = workspace.tree().path_of(id);
        let name = workspace.tree().node(id).name.to_string();
        self.trashing = true;
        cx.notify();

        let job = cx
            .background_executor()
            .spawn(async move { trash::move_to_trash(&path) });
        self.trash_task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            this.update(cx, |this, cx| this.finish_trash(id, name, outcome, cx))
                .ok();
        }));
    }

    /// Applies the outcome of a move: updates the tree, the session totals
    /// and the review session, then shows a toast.
    fn finish_trash(
        &mut self,
        id: NodeId,
        name: String,
        outcome: Result<(), TrashError>,
        cx: &mut Context<Self>,
    ) {
        self.trashing = false;
        self.confirm = None;
        self.trash_task = None;
        let Some(workspace) = self.workspace_mut() else {
            return;
        };

        // An item that is already gone from disk also leaves the view.
        let gone = match &outcome {
            Ok(()) => true,
            Err(err) => err.item_is_gone(),
        };
        if gone {
            let freed = workspace.remove(id);
            self.hovered = None;
            if outcome.is_ok() {
                self.ledger.record(freed);
                self.record_review_trash(id, freed);
            }
        }
        match outcome {
            Ok(()) => {
                let trash = trash_name();
                self.show_toast(t!("trash.moved_toast", name, trash).into(), false, cx)
            }
            Err(err) => self.show_toast(trash_error_message(&err).into(), true, cx),
        }
        cx.notify();
    }

    /// Shows a toast that disappears after [`TOAST_DURATION`].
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

    // ---------- Rendering ----------

    /// Header chip summarizing what was moved to the Trash this session.
    pub(super) fn render_freed_chip(&self) -> Option<AnyElement> {
        if self.ledger.is_empty() {
            return None;
        }
        let trash = trash_name();
        let freed = format_size(self.ledger.freed_bytes());
        let single = self.ledger.trashed_items() == 1;
        let items = format_count(self.ledger.trashed_items());
        // English needs a singular form; each string has a "_one" variant.
        let items_label = if single {
            t!("freed.items_one").to_string()
        } else {
            t!("freed.items", items)
        };
        let items_in_trash = if single {
            t!("freed.items_in_trash_one", trash)
        } else {
            t!("freed.items_in_trash", items, trash)
        };
        Some(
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
                .text_color(gpui::white())
                .tooltip(simple_tooltip(
                    t!("freed.tooltip_title", freed, trash),
                    vec![
                        items_label,
                        t!("freed.tooltip_emptied", trash),
                        t!("freed.tooltip_restore", trash),
                    ],
                ))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t!("freed.freed", freed)),
                )
                .child(
                    div()
                        .text_color(hsla(0., 0., 1., 0.7))
                        .child(items_in_trash),
                )
                .into_any_element(),
        )
    }

    /// Bar below the treemap or list describing the selected item, with
    /// "Open", "Show in Finder" and "Move to Trash" actions.
    pub(super) fn render_action_bar(
        &self,
        workspace: &Workspace,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = workspace.selected()?;
        let tree = workspace.tree();
        if tree.is_removed(id) {
            return None;
        }
        let node = tree.node(id);
        let is_dir = node.kind == NodeKind::Dir;
        let share = percent_of(node.size, tree.node(workspace.current()).size);
        let location = path_from_root_label(tree, &tree.path_of(id));
        let detail = if is_dir {
            format!(
                "{}  ·  {share:.1}%  ·  folder, {}",
                format_size(node.size),
                files_text(node.file_count)
            )
        } else {
            format!("{}  ·  {share:.1}%", format_size(node.size))
        };

        Some(
            div()
                .h(px(ACTION_BAR_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .bg(theme::surface())
                .border_t_1()
                .border_color(theme::border())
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
                                        .text_color(theme::muted())
                                        .child(detail),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .text_ellipsis_start()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(location),
                        ),
                )
                .when(is_dir, |el| {
                    el.child(button("sel-open", t!("trash.open"), false).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(id, cx)),
                    ))
                })
                .child(
                    button("sel-reveal", reveal_label(), false).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(id, cx)),
                    ),
                )
                .child(
                    danger_button("sel-trash", move_to_trash_label()).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| this.request_trash(id, window, cx),
                    )),
                )
                .child(
                    div()
                        .id("sel-close")
                        .flex_none()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_color(theme::muted())
                        .hover(|s| s.bg(theme::surface_hover()).text_color(theme::text()))
                        .on_click(cx.listener(Self::clear_selection))
                        .child("✕"),
                )
                .into_any_element(),
        )
    }

    /// Modal dialog confirming a move to the Trash. Enter confirms, Escape
    /// or a click outside the card cancels.
    pub(super) fn render_confirm(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.confirm?;
        let tree = self.workspace()?.tree();
        let node = tree.node(id);
        let is_dir = node.kind == NodeKind::Dir;
        let trashing = self.trashing;
        let trash = trash_name();

        let card = div()
            .id("confirm-card")
            .occlude()
            .w(px(460.))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .rounded_lg()
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            // Clicks inside the card must not close the dialog.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(t!("trash.confirm_title", trash)),
            )
            .child(
                div()
                    .p_3()
                    .rounded_md()
                    .bg(theme::bg())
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
                        el.child(div().text_xs().text_color(theme::warn()).child({
                            let files = files_text(node.file_count);
                            t!("trash.confirm_folder_warning", files)
                        }))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .text_ellipsis_start()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(tree.path_of(id).display().to_string()),
                    ),
            )
            .child(
                div()
                    .text_color(theme::muted())
                    .child(t!("trash.confirm_body", trash)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("confirm-cancel", t!("common.cancel"), false)
                            .when(trashing, |b| b.opacity(0.4))
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_trash(cx)),
                            ),
                    )
                    .child(
                        danger_button(
                            "confirm-ok",
                            if trashing {
                                t!("common.moving").to_string()
                            } else {
                                move_to_trash_label()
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
                .bg(theme::backdrop())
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

    /// The current toast, if any, centered above the footer.
    pub(super) fn render_toast(&self) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(FOOTER_HEIGHT + 12.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(px(560.))
                        .px_4()
                        .py_2()
                        .rounded_lg()
                        .bg(theme::surface())
                        .border_1()
                        .border_color(if toast.error {
                            theme::danger()
                        } else {
                            theme::border()
                        })
                        .shadow_lg()
                        .when(toast.error, |el| el.text_color(theme::danger()))
                        .child(toast.message.clone()),
                )
                .into_any_element(),
        )
    }
}
