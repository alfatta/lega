use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, FocusHandle, FontWeight, Hsla, MouseButton, MouseDownEvent,
    PathPromptOptions, SharedString, Task, UniformListScrollHandle, Window, div, prelude::*, px,
    relative, rgb, uniform_list,
};

use crate::category::Category;
use crate::scan::{self, Kind, NodeId, Progress, ScanResult, Tree, format_count, format_size};
use crate::settings::Settings;
use crate::theme;
use crate::treemap_view::{self, category_color};

mod cleanup_ui;
mod duplicates_ui;
mod review_ui;
mod settings_ui;
pub(crate) use cleanup_ui::trash_name;
use cleanup_ui::{ACTION_BAR_HEIGHT, Toast};
use duplicates_ui::DupState;
use review_ui::Review;

const ROW_HEIGHT: f32 = 36.;
/// Tinggi header dan footer dibuat tetap supaya ukuran area treemap bisa
/// dihitung langsung dari ukuran jendela.
pub(crate) const HEADER_HEIGHT: f32 = 56.;
pub(crate) const FOOTER_HEIGHT: f32 = 32.;
pub(crate) const LEGEND_HEIGHT: f32 = 30.;
/// Lebar area kiri header untuk tombol tutup/kecilkan/besarkan macOS.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHT_SPACE: f32 = 80.;
#[cfg(not(target_os = "macos"))]
const TRAFFIC_LIGHT_SPACE: f32 = 16.;

enum Phase {
    Idle {
        notice: Option<SharedString>,
    },
    Scanning {
        root: PathBuf,
        progress: Arc<Progress>,
        started: Instant,
    },
    Done {
        result: ScanResult,
        current: NodeId,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Treemap,
    List,
    Duplicates,
    Review,
}

pub struct LegaApp {
    phase: Phase,
    scan_task: Option<Task<()>>,
    list_scroll: UniformListScrollHandle,
    view: ViewMode,
    /// Item di bawah kursor, ditampilkan di footer.
    hovered: Option<NodeId>,
    show_skipped: bool,
    /// Item yang dipilih untuk dibuang/ditampilkan.
    selected: Option<NodeId>,
    /// Item yang sedang dikonfirmasi untuk dipindah ke Trash.
    confirm: Option<NodeId>,
    trashing: bool,
    trash_task: Option<Task<()>>,
    /// Total ukuran dan jumlah item yang sudah dipindah ke Trash sesi ini.
    freed: u64,
    trashed_items: u64,
    toast: Option<Toast>,
    toast_task: Option<Task<()>>,
    focus: FocusHandle,
    dup: DupState,
    review: Option<Review>,
    show_settings: bool,
}

impl LegaApp {
    pub fn new(initial: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Mode tema "Sistem": gambar ulang saat macOS berganti terang/gelap.
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let mut this = Self {
            phase: Phase::Idle { notice: None },
            scan_task: None,
            list_scroll: UniformListScrollHandle::new(),
            view: ViewMode::Treemap,
            hovered: None,
            show_skipped: false,
            selected: None,
            confirm: None,
            trashing: false,
            trash_task: None,
            freed: 0,
            trashed_items: 0,
            toast: None,
            toast_task: None,
            focus: cx.focus_handle(),
            dup: DupState::NotStarted,
            review: None,
            show_settings: false,
        };
        if let Some(path) = initial {
            this.start_scan(path, cx);
        }
        this
    }

    fn pick_folder(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("scan.pick_prompt").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                this.update(cx, |this, cx| this.start_scan(path, cx)).ok();
            }
        })
        .detach();
    }

    fn scan_home(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(home) = std::env::home_dir() {
            self.start_scan(home, cx);
        }
    }

    pub fn start_scan(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let progress = Arc::new(Progress::default());
        let worker = cx.background_executor().spawn({
            let root = root.clone();
            let progress = progress.clone();
            async move { scan::scan(&root, progress) }
        });

        self.phase = Phase::Scanning {
            root,
            progress: progress.clone(),
            started: Instant::now(),
        };
        self.hovered = None;
        self.selected = None;
        self.show_skipped = false;
        self.dup = DupState::NotStarted;
        self.review = None;
        if matches!(self.view, ViewMode::Duplicates | ViewMode::Review) {
            self.view = ViewMode::Treemap;
        }
        cx.notify();

        self.scan_task = Some(cx.spawn(async move |this, cx| {
            // Refresh progres 10x per detik selagi worker jalan.
            while !progress.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    progress.cancel();
                    return;
                }
            }
            let result = worker.await;
            this.update(cx, |this, cx| {
                this.phase = match result {
                    Ok(result) if result.cancelled => Phase::Idle {
                        notice: Some(t!("scan.cancelled").into()),
                    },
                    Ok(result) => Phase::Done {
                        result,
                        current: Tree::ROOT,
                    },
                    Err(err) => Phase::Idle {
                        notice: Some(t!("scan.failed", err).into()),
                    },
                };
                this.scan_task = None;
                this.list_scroll = UniformListScrollHandle::new();
                cx.notify();
            })
            .ok();
        }));
    }

    fn cancel_scan(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Scanning { progress, .. } = &self.phase {
            progress.cancel();
            cx.notify();
        }
    }

    /// Pindah ke folder `to`. Kalau `to` adalah file, pindah ke folder induknya.
    pub(crate) fn navigate(&mut self, to: NodeId, cx: &mut Context<Self>) {
        if let Phase::Done { result, current } = &mut self.phase {
            let node = result.tree.node(to);
            let target = if node.kind == Kind::Dir {
                to
            } else {
                node.parent.unwrap_or(Tree::ROOT)
            };
            if *current != target {
                *current = target;
                self.hovered = None;
                self.selected = None;
                self.list_scroll = UniformListScrollHandle::new();
                cx.notify();
            }
        }
    }

    pub(crate) fn set_hovered(&mut self, id: Option<NodeId>, cx: &mut Context<Self>) {
        if self.hovered != id {
            self.hovered = id;
            cx.notify();
        }
    }

    pub(crate) fn hovered(&self) -> Option<NodeId> {
        self.hovered
    }

    pub(crate) fn show_list(&mut self, cx: &mut Context<Self>) {
        self.view = ViewMode::List;
        cx.notify();
    }

    fn go_up(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Done { result, current } = &self.phase
            && let Some(parent) = result.tree.node(*current).parent
        {
            self.navigate(parent, cx);
        }
    }

    fn new_scan(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Idle { notice: None };
        self.hovered = None;
        self.selected = None;
        self.show_skipped = false;
        cx.notify();
    }

    fn set_view(&mut self, view: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = None;
        if view == ViewMode::Review {
            self.enter_review(window, cx);
        } else {
            self.view = view;
            cx.notify();
        }
    }

    fn toggle_skipped(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.show_skipped = !self.show_skipped;
        cx.notify();
    }
}

impl Render for LegaApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::set_dark(cx.global::<Settings>().is_dark(window.appearance()));
        let body = match &self.phase {
            Phase::Idle { notice } => self.render_idle(notice.clone(), cx),
            Phase::Scanning {
                root,
                progress,
                started,
            } => self.render_scanning(root, progress, *started, cx),
            Phase::Done { result, current } => self.render_done(result, *current, window, cx),
        };
        let confirm = self.render_confirm(cx);
        let settings = self.render_settings(cx);
        let toast = self.render_toast();
        // Di layar awal dan saat memindai belum ada header: sediakan strip untuk
        // menggeser jendela, dengan tombol pengaturan di pojok kanan.
        let top_strip = (!matches!(self.phase, Phase::Done { .. })).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(HEADER_HEIGHT))
                .flex()
                .items_center()
                .pr_4()
                .child(drag_area("drag-top").flex_1().h_full())
                .child(self.settings_button(cx))
        });
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::bg())
            .text_color(theme::text())
            .text_sm()
            .child(body)
            .children(top_strip)
            .children(toast)
            .children(confirm)
            .children(settings)
    }
}

// ---------- Tampilan per fase ----------

impl LegaApp {
    fn render_idle(&self, notice: Option<SharedString>, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(div().text_3xl().font_weight(FontWeight::BOLD).child("Lega"))
            .child(div().text_color(theme::muted()).child(t!("idle.tagline")))
            .child(
                div()
                    .mt_4()
                    .flex()
                    .gap_2()
                    .child(
                        button("scan-home", t!("idle.scan_home"), true)
                            .on_click(cx.listener(Self::scan_home)),
                    )
                    .child(
                        button("pick-folder", t!("idle.pick_folder"), false)
                            .on_click(cx.listener(Self::pick_folder)),
                    ),
            )
            .when_some(notice, |el, notice| {
                el.child(div().mt_2().text_color(theme::warn()).child(notice))
            })
            .into_any_element()
    }

    fn render_scanning(
        &self,
        root: &PathBuf,
        progress: &Progress,
        started: Instant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = progress.files.load(Ordering::Relaxed);
        let dirs = progress.dirs.load(Ordering::Relaxed);
        let bytes = progress.bytes.load(Ordering::Relaxed);
        let skipped = progress.skipped.load(Ordering::Relaxed);
        let current = progress.current_dir();
        let shown = current.strip_prefix(root).unwrap_or(&current);
        let cancelling = progress.is_cancelled();
        let secs = started.elapsed().as_secs();

        // Bar "berjalan" sederhana, karena total ukuran belum diketahui.
        let phase = (started.elapsed().as_millis() % 1600) as f32 / 1600.;

        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(520.))
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::border())
                    .rounded_lg()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if cancelling {
                                        t!("common.cancelling")
                                    } else {
                                        t!("scan.scanning")
                                    }),
                            )
                            .child(div().text_color(theme::muted()).child(format!(
                                "{}:{:02}",
                                secs / 60,
                                secs % 60
                            ))),
                    )
                    .child(
                        div()
                            .text_color(theme::muted())
                            .truncate()
                            .child(root.display().to_string()),
                    )
                    .child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(theme::border())
                            .overflow_hidden()
                            .relative()
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .h_full()
                                    .w(relative(0.3))
                                    .left(relative(phase * 1.3 - 0.3))
                                    .rounded_full()
                                    .bg(theme::accent()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_6()
                            .child(stat(t!("scan.size"), format_size(bytes)))
                            .child(stat(t!("scan.files"), format_count(files)))
                            .child(stat(t!("scan.folders"), format_count(dirs)))
                            .when(skipped > 0, |el| {
                                el.child(stat(t!("scan.skipped"), format_count(skipped)))
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .text_ellipsis_start()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(shown.display().to_string()),
                    )
                    .child(
                        div().flex().justify_end().child(
                            button("cancel", t!("common.cancel"), false)
                                .on_click(cx.listener(Self::cancel_scan)),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_done(
        &self,
        result: &ScanResult,
        current: NodeId,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tree = &result.tree;
        let node = tree.node(current);
        let at_root = node.parent.is_none();

        let header = div()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .pr_4()
            .border_b_1()
            .border_color(theme::border())
            // Ruang untuk tombol jendela macOS; sekaligus area untuk menggeser jendela.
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
                // Kalau sempit, potong dari kiri supaya folder yang sedang dibuka tetap terlihat.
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
            .child(self.settings_button(cx));

        let action_bar = self.render_action_bar(result, current, cx);
        let folder_view = matches!(self.view, ViewMode::Treemap | ViewMode::List);
        let content: AnyElement = if self.view == ViewMode::Duplicates {
            self.render_duplicates(tree, cx)
        } else if self.view == ViewMode::Review {
            self.render_review(tree, cx)
        } else if node.children.is_empty() || node.size == 0 {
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
        } else {
            match self.view {
                ViewMode::Treemap => treemap_view::render(
                    tree,
                    current,
                    self.hovered,
                    self.selected,
                    if action_bar.is_some() {
                        ACTION_BAR_HEIGHT
                    } else {
                        0.
                    },
                    window,
                    cx,
                ),
                _ => self.render_list(node.children.len(), node.size, cx),
            }
        };

        let body = div()
            .flex_1()
            .relative()
            .overflow_hidden()
            .child(content)
            .when(self.show_skipped, |el| {
                el.child(self.render_skipped_panel(result, cx))
            });

        div()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .when(folder_view, |el| el.child(render_legend(tree, current)))
            .child(body)
            .children(action_bar)
            .child(self.render_footer(result, current, cx))
            .into_any_element()
    }

    fn render_view_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, mode: ViewMode, active: bool| {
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
                self.view == ViewMode::Treemap,
            ))
            .child(tab(
                "view-list",
                t!("header.view_list"),
                ViewMode::List,
                self.view == ViewMode::List,
            ))
            .child(tab(
                "view-dup",
                t!("header.view_duplicates"),
                ViewMode::Duplicates,
                self.view == ViewMode::Duplicates,
            ))
            .child(tab(
                "view-review",
                t!("header.view_review"),
                ViewMode::Review,
                self.view == ViewMode::Review,
            ))
    }

    fn render_list(
        &self,
        child_count: usize,
        parent_size: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let parent_size = parent_size.max(1);
        uniform_list(
            "entries",
            child_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let Phase::Done { result, current } = &this.phase else {
                    return Vec::new();
                };
                let tree = &result.tree;
                let node = tree.node(*current);
                range
                    .filter_map(|ix| node.children.get(ix).map(|&id| (ix, id)))
                    .map(|(ix, id)| render_row(tree, id, ix, parent_size, this.selected, cx))
                    .collect()
            }),
        )
        .track_scroll(&self.list_scroll)
        .size_full()
        .into_any_element()
    }

    fn render_footer(
        &self,
        result: &ScanResult,
        current: NodeId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tree = &result.tree;
        let left: AnyElement = match self.hovered {
            Some(id) => {
                let node = tree.node(id);
                let parent_size = tree.node(current).size.max(1);
                let rel = tree.path_of(id);
                let rel = rel
                    .strip_prefix(tree.path_of(current))
                    .unwrap_or(&rel)
                    .to_path_buf();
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
                    .child(div().whitespace_nowrap().child(format!(
                        "{:.1}%",
                        node.size as f64 * 100. / parent_size as f64
                    )))
                    .child(
                        div()
                            .text_color(theme::text())
                            .truncate()
                            .child(rel.display().to_string()),
                    )
                    .into_any_element()
            }
            _ => div()
                .child({
                    let files = format_count(result.scanned_files);
                    let secs = result.elapsed.as_secs_f32();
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
            .when(result.skipped_count > 0, |el| {
                el.child(
                    div()
                        .id("skipped-toggle")
                        .flex_none()
                        .cursor_pointer()
                        .text_color(theme::warn())
                        .hover(|s| s.underline())
                        .on_click(cx.listener(Self::toggle_skipped))
                        .child({
                            let n = format_count(result.skipped_count);
                            t!("footer.skipped", n)
                        }),
                )
            })
            .into_any_element()
    }

    fn render_skipped_panel(&self, result: &ScanResult, cx: &mut Context<Self>) -> AnyElement {
        let root = result.tree.root_path();
        let more = result
            .skipped_count
            .saturating_sub(result.skipped.len() as u64);
        div()
            .id("skipped-panel")
            // Blok klik dan hover supaya tidak tembus ke treemap di belakang panel.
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
                    .children(result.skipped.iter().map(|s| {
                        let shown = s.path.strip_prefix(root).unwrap_or(&s.path);
                        div()
                            .py_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .child(shown.display().to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(s.reason.label()),
                            )
                    }))
                    .when(more > 0, |el| {
                        el.child(div().py_2().text_xs().text_color(theme::muted()).child({
                            let n = format_count(more);
                            t!("skipped.more", n)
                        }))
                    }),
            )
            .into_any_element()
    }
}

fn render_breadcrumb(tree: &Tree, current: NodeId, cx: &mut Context<LegaApp>) -> impl IntoElement {
    let chain = tree.ancestry(current);
    // Kalau terlalu dalam: tampilkan root, "…", lalu tiga level terakhir.
    let shown: Vec<Option<NodeId>> = if chain.len() > 5 {
        let mut v = vec![Some(chain[0]), None];
        v.extend(chain[chain.len() - 3..].iter().copied().map(Some));
        v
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
        let label = if id == Tree::ROOT {
            root_label(tree)
        } else {
            tree.node(id).name.to_string()
        };
        let chip = div()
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
        row = row.child(chip);
    }
    row
}

/// Legenda warna: jenis file di folder ini beserta porsinya.
fn render_legend(tree: &Tree, current: NodeId) -> impl IntoElement {
    let breakdown = tree.breakdown(current);
    let total: u64 = breakdown.iter().sum::<u64>().max(1);
    let mut cats: Vec<(Category, u64)> = Category::ALL
        .iter()
        .map(|&c| (c, breakdown[c as usize]))
        .filter(|&(_, v)| v > 0)
        .collect();
    cats.sort_by_key(|&(_, v)| std::cmp::Reverse(v));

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
        .children(cats.into_iter().map(|(cat, size)| {
            let pct = size as f64 * 100. / total as f64;
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .size(px(9.))
                        .rounded_sm()
                        .bg(category_color(cat, 0.5, false)),
                )
                .child(div().child(cat.label()))
                .child(div().text_color(theme::muted()).child(if pct >= 1. {
                    format!("{pct:.0}%")
                } else {
                    "<1%".into()
                }))
        }))
}

pub(crate) fn root_label(tree: &Tree) -> String {
    let root = tree.root_path();
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

fn render_row(
    tree: &Tree,
    id: NodeId,
    ix: usize,
    parent_size: u64,
    selected: Option<NodeId>,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let node = tree.node(id);
    let fraction = node.size as f32 / parent_size as f32;
    let is_dir = node.kind == Kind::Dir;
    let swatch = category_color(node.category, 0.5, false);
    let detail = match node.kind {
        Kind::Dir => files_text(node.file_count),
        Kind::Symlink => t!("list.alias").to_string(),
        _ => String::new(),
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
        .when(selected == Some(id), |row| row.bg(theme::surface_hover()))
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
        // Folder kotak, file bulat; warnanya mengikuti jenis file.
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
                        .bg(if fraction > 0.5 {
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

/// "1 file" / "12 files".
pub(crate) fn files_text(n: u64) -> String {
    if n == 1 {
        t!("common.files_one").into()
    } else {
        let count = format_count(n);
        t!("common.files", count)
    }
}

/// Area kosong yang bisa diseret untuk memindahkan jendela (title bar transparan).
/// Klik dua kali memperbesar jendela, seperti title bar biasa.
fn drag_area(id: &'static str) -> gpui::Stateful<gpui::Div> {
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

fn button(id: &'static str, label: &'static str, primary: bool) -> gpui::Stateful<gpui::Div> {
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

fn stat(label: &'static str, value: String) -> impl IntoElement {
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
