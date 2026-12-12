//! Lega: see what fills your disk, then clean it up safely.
//!
//! The code follows a layered, domain-driven structure:
//!
//! - [`domain`]: the core model (file tree, categories, duplicates, review,
//!   cleanup, preferences). Pure logic, no I/O.
//! - [`application`]: workspace state and background-job progress that
//!   coordinate the domain for the UI.
//! - [`infrastructure`]: adapters to the OS (filesystem scanner, hashing,
//!   Trash, config file, locale).
//! - [`ui`]: the GPUI window and its views.
//! - [`i18n`]: localized text, shared by every layer that talks to the user.
//!
//! This file is the composition root: it wires those layers together and
//! opens the main window.

// Release builds on Windows are GUI apps: do not open a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// Declared first so the `t!` macro is visible in every module below.
#[macro_use]
mod i18n;
mod application;
mod domain;
mod infrastructure;
mod ui;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use gpui_platform::application;

use ui::LegaApp;

/// Initial size of the main window.
const WINDOW_SIZE: (f32, f32) = (1080., 700.);
/// Smallest size at which the layout still works.
const MIN_WINDOW_SIZE: (f32, f32) = (640., 420.);

fn main() {
    // `lega <folder>` scans that folder right away (handy for demos and testing).
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    application().run(|cx: &mut App| {
        ui::preferences::init(cx);
        ui::menu::register_actions(cx);
        ui::menu::install_menus(cx);
        // Closing the last window quits the app.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(titlebar_options()),
                window_min_size: Some(size(px(MIN_WINDOW_SIZE.0), px(MIN_WINDOW_SIZE.1))),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| LegaApp::new(initial, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

/// On macOS the title bar is transparent and blends into the app header,
/// with the traffic lights drawn over it. Elsewhere the native title bar is
/// kept: on Windows a transparent one would hide the minimize, maximize and
/// close buttons, which the app would then have to draw itself.
fn titlebar_options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Lega".into()),
        appears_transparent: cfg!(target_os = "macos"),
        traffic_light_position: cfg!(target_os = "macos").then(|| point(px(18.), px(21.))),
    }
}
