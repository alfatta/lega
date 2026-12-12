//! The main window view and its state machine.
//!
//! [`LegaApp`] moves through three phases: idle (choose a folder), scanning
//! (show live progress), and exploring (browse the finished scan). Each
//! screen and feature is rendered by a child module of this one, which all
//! extend `LegaApp` with their own `impl` block:
//!
//! - `idle`, `scanning`: the first two phases.
//! - `explorer`: header, breadcrumb, legend, footer and skipped panel.
//! - `list`, `treemap`: the two folder views.
//! - `cleanup`: selection, the Trash confirmation dialog and toasts.
//! - `duplicates`, `review`: the "Duplicates" and "Review" tabs.
//! - `settings`: the preferences dialog.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    ClickEvent, Context, FocusHandle, PathPromptOptions, SharedString, Task,
    UniformListScrollHandle, Window, WindowAppearance, div, prelude::*, px,
};

use crate::application::progress::ScanProgress;
use crate::application::workspace::Workspace;
use crate::domain::cleanup::CleanupLedger;
use crate::domain::file_tree::NodeId;
use crate::domain::preferences::Preferences;
use crate::domain::review::ReviewSession;
use crate::infrastructure::filesystem_scanner;

use super::components::drag_area;
use super::labels::scan_error_message;
use super::theme;

mod cleanup;
mod duplicates;
mod explorer;
mod idle;
mod list;
mod review;
mod scanning;
mod settings;
mod treemap;

use cleanup::Toast;
use duplicates::DuplicateSearch;

/// Header and footer have fixed heights so the treemap area can be computed
/// directly from the window size.
const HEADER_HEIGHT: f32 = 56.;
const FOOTER_HEIGHT: f32 = 32.;
const LEGEND_HEIGHT: f32 = 30.;
/// Height of the bar showing the selected item, below the folder view.
const ACTION_BAR_HEIGHT: f32 = 60.;
/// How often progress is redrawn while a background job runs.
const PROGRESS_REFRESH: Duration = Duration::from_millis(100);

/// Where the user is in the scan lifecycle.
enum Phase {
    /// Waiting for a folder to scan, optionally explaining why the last
    /// scan did not finish.
    Idle { notice: Option<SharedString> },
    /// A scan is running in the background.
    Scanning {
        root: PathBuf,
        progress: Arc<ScanProgress>,
        started: Instant,
    },
    /// Browsing a finished scan.
    Exploring(Workspace),
}

/// The tab shown while exploring a scan.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Treemap,
    List,
    Duplicates,
    Review,
}

/// Root view of the Lega window.
pub struct LegaApp {
    phase: Phase,
    /// Keeps the scan's progress poller alive.
    scan_task: Option<Task<()>>,
    list_scroll: UniformListScrollHandle,
    view: ViewMode,
    /// Item under the mouse cursor, described in the footer.
    hovered: Option<NodeId>,
    show_skipped: bool,
    /// Item awaiting confirmation before it is moved to the Trash.
    confirm: Option<NodeId>,
    /// A move to the Trash is in progress.
    trashing: bool,
    trash_task: Option<Task<()>>,
    /// Totals of everything moved to the Trash during this session.
    ledger: CleanupLedger,
    toast: Option<Toast>,
    toast_task: Option<Task<()>>,
    /// Receives keyboard input for dialogs and the review tab.
    focus: FocusHandle,
    duplicates: DuplicateSearch,
    /// Created the first time the Review tab is opened for a scan.
    review: Option<ReviewSession>,
    show_settings: bool,
}

impl LegaApp {
    /// Creates the view, and starts scanning `initial` right away if given.
    pub fn new(initial: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // "System" theme: redraw when macOS switches between light and dark.
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let mut this = Self {
            phase: Phase::Idle { notice: None },
            scan_task: None,
            list_scroll: UniformListScrollHandle::new(),
            view: ViewMode::Treemap,
            hovered: None,
            show_skipped: false,
            confirm: None,
            trashing: false,
            trash_task: None,
            ledger: CleanupLedger::default(),
            toast: None,
            toast_task: None,
            focus: cx.focus_handle(),
            duplicates: DuplicateSearch::NotStarted,
            review: None,
            show_settings: false,
        };
        if let Some(path) = initial {
            this.start_scan(path, cx);
        }
        this
    }

    /// The finished scan being explored, if any.
    fn workspace(&self) -> Option<&Workspace> {
        match &self.phase {
            Phase::Exploring(workspace) => Some(workspace),
            _ => None,
        }
    }

    /// Mutable access to the finished scan being explored, if any.
    fn workspace_mut(&mut self) -> Option<&mut Workspace> {
        match &mut self.phase {
            Phase::Exploring(workspace) => Some(workspace),
            _ => None,
        }
    }

    // ---------- Scan lifecycle ----------

    /// Asks the user for a folder, then scans it.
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

    /// Scans the user's home folder.
    fn scan_home(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(home) = std::env::home_dir() {
            self.start_scan(home, cx);
        }
    }

    /// Starts scanning `root` in the background, discarding the previous
    /// scan along with its duplicate search and review session.
    fn start_scan(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let progress = Arc::new(ScanProgress::default());
        let worker = cx.background_executor().spawn({
            let root = root.clone();
            let progress = progress.clone();
            async move { filesystem_scanner::scan(&root, progress) }
        });

        self.phase = Phase::Scanning {
            root,
            progress: progress.clone(),
            started: Instant::now(),
        };
        self.hovered = None;
        self.show_skipped = false;
        self.duplicates = DuplicateSearch::NotStarted;
        self.review = None;
        if matches!(self.view, ViewMode::Duplicates | ViewMode::Review) {
            self.view = ViewMode::Treemap;
        }
        cx.notify();

        self.scan_task = Some(cx.spawn(async move |this, cx| {
            // Redraw the progress while the worker runs; stop the worker if
            // the window went away.
            while !progress.job().is_finished() {
                cx.background_executor().timer(PROGRESS_REFRESH).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    progress.job().cancel();
                    return;
                }
            }
            let outcome = worker.await;
            this.update(cx, |this, cx| {
                this.phase = match outcome {
                    Ok(report) if report.cancelled => Phase::Idle {
                        notice: Some(t!("scan.cancelled").into()),
                    },
                    Ok(report) => Phase::Exploring(Workspace::new(report)),
                    Err(err) => Phase::Idle {
                        notice: Some(scan_error_message(&err).into()),
                    },
                };
                this.scan_task = None;
                this.list_scroll = UniformListScrollHandle::new();
                cx.notify();
            })
            .ok();
        }));
    }

    /// Requests cancellation of the running scan.
    fn cancel_scan(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Scanning { progress, .. } = &self.phase {
            progress.job().cancel();
            cx.notify();
        }
    }

    /// Leaves the current scan and returns to the start screen.
    fn new_scan(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Idle { notice: None };
        self.hovered = None;
        self.show_skipped = false;
        cx.notify();
    }

    // ---------- Navigation ----------

    /// Opens folder `to`; for a file, opens the folder containing it.
    fn navigate(&mut self, to: NodeId, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace_mut() else {
            return;
        };
        if workspace.open(to) {
            self.hovered = None;
            self.list_scroll = UniformListScrollHandle::new();
            cx.notify();
        }
    }

    /// Opens the parent of the current folder.
    fn go_up(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.workspace().and_then(Workspace::parent_folder) {
            self.navigate(parent, cx);
        }
    }

    /// Updates the item described in the footer.
    fn set_hovered(&mut self, id: Option<NodeId>, cx: &mut Context<Self>) {
        if self.hovered != id {
            self.hovered = id;
            cx.notify();
        }
    }

    /// Switches to the List tab.
    fn show_list(&mut self, cx: &mut Context<Self>) {
        self.view = ViewMode::List;
        cx.notify();
    }

    /// Switches tabs. Entering the Review tab also prepares its session.
    fn set_view(&mut self, view: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = None;
        if view == ViewMode::Review {
            self.enter_review(window, cx);
        } else {
            self.view = view;
            cx.notify();
        }
    }

    /// Shows or hides the panel listing skipped locations.
    fn toggle_skipped(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.show_skipped = !self.show_skipped;
        cx.notify();
    }
}

impl Render for LegaApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let system_is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        theme::set_dark(cx.global::<Preferences>().resolve_dark_mode(system_is_dark));

        let body = match &self.phase {
            Phase::Idle { notice } => self.render_idle(notice.clone(), cx),
            Phase::Scanning {
                root,
                progress,
                started,
            } => self.render_scanning(root, progress, *started, cx),
            Phase::Exploring(workspace) => self.render_explorer(workspace, window, cx),
        };
        let confirm = self.render_confirm(cx);
        let settings = self.render_settings(cx);
        let toast = self.render_toast();
        // The start and scanning screens have no header yet: provide a strip
        // to drag the window by, with the settings button in the corner.
        let top_strip = (!matches!(self.phase, Phase::Exploring(_))).then(|| {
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
