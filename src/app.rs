use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, PathPromptOptions, SharedString, Task,
    UniformListScrollHandle, Window, div, prelude::*, px, relative, rgb, uniform_list,
};

use crate::scan::{self, Kind, NodeId, Progress, ScanResult, Tree, format_count, format_size};

mod theme {
    pub const BG: u32 = 0x121216;
    pub const SURFACE: u32 = 0x1c1c22;
    pub const SURFACE_HOVER: u32 = 0x26262e;
    pub const BORDER: u32 = 0x2c2c35;
    pub const TEXT: u32 = 0xececf1;
    pub const MUTED: u32 = 0x9696a3;
    pub const ACCENT: u32 = 0x6d8cff;
    pub const ACCENT_HOVER: u32 = 0x8aa3ff;
    pub const DIR: u32 = 0xf2b84b;
    pub const FILE: u32 = 0x5fb3d9;
    pub const LINK: u32 = 0x8a8a96;
    pub const WARN: u32 = 0xe8a25a;
    pub const DANGER: u32 = 0xe5605c;
}

const ROW_HEIGHT: f32 = 36.;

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

pub struct LegaApp {
    phase: Phase,
    scan_task: Option<Task<()>>,
    list_scroll: UniformListScrollHandle,
}

impl LegaApp {
    pub fn new(initial: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            phase: Phase::Idle { notice: None },
            scan_task: None,
            list_scroll: UniformListScrollHandle::new(),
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
            prompt: Some("Pindai".into()),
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
                        notice: Some("Pemindaian dibatalkan.".into()),
                    },
                    Ok(result) => Phase::Done {
                        result,
                        current: Tree::ROOT,
                    },
                    Err(err) => Phase::Idle {
                        notice: Some(format!("Gagal memindai: {err}").into()),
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

    fn navigate(&mut self, to: NodeId, cx: &mut Context<Self>) {
        if let Phase::Done { current, .. } = &mut self.phase {
            *current = to;
            self.list_scroll = UniformListScrollHandle::new();
            cx.notify();
        }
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
        cx.notify();
    }
}

impl Render for LegaApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.phase {
            Phase::Idle { notice } => self.render_idle(notice.clone(), cx),
            Phase::Scanning {
                root,
                progress,
                started,
            } => self.render_scanning(root, progress, *started, cx),
            Phase::Done { result, current } => self.render_done(result, *current, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG))
            .text_color(rgb(theme::TEXT))
            .text_sm()
            .child(body)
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
            .child(
                div()
                    .text_color(rgb(theme::MUTED))
                    .child("Lihat apa yang bikin disk kamu penuh."),
            )
            .child(
                div()
                    .mt_4()
                    .flex()
                    .gap_2()
                    .child(
                        button("scan-home", "Pindai folder Home", true)
                            .on_click(cx.listener(Self::scan_home)),
                    )
                    .child(
                        button("pick-folder", "Pilih folder lain…", false)
                            .on_click(cx.listener(Self::pick_folder)),
                    ),
            )
            .when_some(notice, |el, notice| {
                el.child(div().mt_2().text_color(rgb(theme::WARN)).child(notice))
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
                    .bg(rgb(theme::SURFACE))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .rounded_lg()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(if cancelling {
                                "Membatalkan…"
                            } else {
                                "Memindai…"
                            }))
                            .child(
                                div()
                                    .text_color(rgb(theme::MUTED))
                                    .child(format!("{}:{:02}", secs / 60, secs % 60)),
                            ),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme::MUTED))
                            .truncate()
                            .child(root.display().to_string()),
                    )
                    .child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(rgb(theme::BORDER))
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
                                    .bg(rgb(theme::ACCENT)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_6()
                            .child(stat("Ukuran", format_size(bytes)))
                            .child(stat("File", format_count(files)))
                            .child(stat("Folder", format_count(dirs)))
                            .when(skipped > 0, |el| {
                                el.child(stat("Dilewati", format_count(skipped)))
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(theme::MUTED))
                            .text_ellipsis_start()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(shown.display().to_string()),
                    )
                    .child(
                        div().flex().justify_end().child(
                            button("cancel", "Batal", false)
                                .on_click(cx.listener(Self::cancel_scan)),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_done(&self, result: &ScanResult, current: NodeId, cx: &mut Context<Self>) -> AnyElement {
        let tree = &result.tree;
        let node = tree.node(current);
        let child_count = node.children.len();
        let parent_size = node.size.max(1);
        let at_root = node.parent.is_none();

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                button("up", "↑ Naik", false)
                    .when(at_root, |b| b.opacity(0.4))
                    .on_click(cx.listener(Self::go_up)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(if at_root {
                                tree.root_path()
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| node.name.to_string())
                            } else {
                                node.name.to_string()
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(theme::MUTED))
                            .text_ellipsis_start()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(tree.path_of(current).display().to_string()),
                    ),
            )
            .child(
                div()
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
                            .text_color(rgb(theme::MUTED))
                            .child(format!("{} file", format_count(node.file_count))),
                    ),
            )
            .child(
                button("new-scan", "Pindai ulang", false).on_click(cx.listener(Self::new_scan)),
            );

        let list: AnyElement = if child_count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::MUTED))
                .child(if node.incomplete {
                    "Lega tidak punya izin untuk membuka folder ini."
                } else {
                    "Folder ini kosong."
                })
                .into_any_element()
        } else {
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
                        .map(|(ix, id)| render_row(tree, id, ix, parent_size, cx))
                        .collect()
                }),
            )
            .track_scroll(&self.list_scroll)
            .flex_1()
            .into_any_element()
        };

        let mut footer = vec![format!(
            "{} file dipindai dalam {:.1} detik",
            format_count(tree.node(Tree::ROOT).file_count),
            result.elapsed.as_secs_f32()
        )];
        if result.skipped_count > 0 {
            footer.push(format!(
                "{} lokasi dilewati (tanpa izin akses)",
                format_count(result.skipped_count)
            ));
        }

        div()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(list)
            .child(
                div()
                    .px_4()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .text_xs()
                    .text_color(rgb(theme::MUTED))
                    .child(footer.join("  ·  ")),
            )
            .into_any_element()
    }
}

fn render_row(
    tree: &Tree,
    id: NodeId,
    ix: usize,
    parent_size: u64,
    cx: &mut Context<LegaApp>,
) -> AnyElement {
    let node = tree.node(id);
    let fraction = node.size as f32 / parent_size as f32;
    let is_dir = node.kind == Kind::Dir;
    let swatch = match node.kind {
        Kind::Dir => theme::DIR,
        Kind::Symlink => theme::LINK,
        _ => theme::FILE,
    };
    let detail = match node.kind {
        Kind::Dir => format!("{} file", format_count(node.file_count)),
        Kind::Symlink => "pintasan".to_string(),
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
        .border_color(rgb(theme::SURFACE))
        .when(is_dir, |row| {
            row.cursor_pointer()
                .hover(|s| s.bg(rgb(theme::SURFACE_HOVER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(id, cx)))
        })
        .child(div().size(px(10.)).rounded_sm().bg(rgb(swatch)))
        .child(
            div()
                .flex_1()
                .flex()
                .items_baseline()
                .gap_2()
                .overflow_hidden()
                .child(div().truncate().child(node.name.to_string()))
                .when(node.incomplete, |el| {
                    el.child(div().text_xs().text_color(rgb(theme::WARN)).child("sebagian"))
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme::MUTED))
                        .whitespace_nowrap()
                        .child(detail),
                ),
        )
        .child(
            div()
                .w(px(140.))
                .h(px(6.))
                .rounded_full()
                .bg(rgb(theme::BORDER))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction.clamp(0., 1.)))
                        .rounded_full()
                        .bg(rgb(if fraction > 0.5 { theme::DANGER } else { theme::ACCENT })),
                ),
        )
        .child(
            div()
                .w(px(44.))
                .text_xs()
                .text_right()
                .text_color(rgb(theme::MUTED))
                .child(format!("{:.0}%", fraction * 100.)),
        )
        .child(
            div()
                .w(px(76.))
                .text_right()
                .font_weight(FontWeight::MEDIUM)
                .child(format_size(node.size)),
        )
        .into_any_element()
}

fn button(id: &'static str, label: &'static str, primary: bool) -> gpui::Stateful<gpui::Div> {
    let (bg, hover, fg): (Hsla, Hsla, Hsla) = if primary {
        (
            rgb(theme::ACCENT).into(),
            rgb(theme::ACCENT_HOVER).into(),
            rgb(0xffffff).into(),
        )
    } else {
        (
            rgb(theme::SURFACE).into(),
            rgb(theme::SURFACE_HOVER).into(),
            rgb(theme::TEXT).into(),
        )
    };
    div()
        .id(id)
        .px_4()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme::BORDER))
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
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::MUTED))
                .child(label),
        )
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
}
