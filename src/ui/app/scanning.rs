//! The scanning screen: live counters while the scan runs.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Instant;

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, relative};

use super::LegaApp;
use crate::application::progress::ScanProgress;
use crate::ui::components::{button, stat};
use crate::ui::format::{format_count, format_size};
use crate::ui::theme;

/// Duration of one sweep of the indeterminate progress bar, in milliseconds.
const SWEEP_MILLIS: u128 = 1600;

impl LegaApp {
    /// Renders the progress card for a scan of `root` started at `started`.
    pub(super) fn render_scanning(
        &self,
        root: &Path,
        progress: &ScanProgress,
        started: Instant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = progress.files.load(Ordering::Relaxed);
        let dirs = progress.dirs.load(Ordering::Relaxed);
        let bytes = progress.bytes.load(Ordering::Relaxed);
        let skipped = progress.skipped.load(Ordering::Relaxed);
        let current = progress.current_dir();
        let shown = current.strip_prefix(root).unwrap_or(&current);
        let cancelling = progress.job().is_cancelled();
        let secs = started.elapsed().as_secs();

        // The total size is unknown while scanning, so the bar simply sweeps.
        let sweep = (started.elapsed().as_millis() % SWEEP_MILLIS) as f32 / SWEEP_MILLIS as f32;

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
                                    .left(relative(sweep * 1.3 - 0.3))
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
}
