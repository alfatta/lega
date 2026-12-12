#[macro_use]
mod i18n;
mod app;
mod category;
mod cleanup;
mod duplicates;
mod scan;
mod settings;
mod theme;
mod treemap;
mod treemap_view;

use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions,
    point, prelude::*, px, size,
};
use gpui_platform::application;

actions!(lega, [Quit, OpenSettings]);

/// Menu aplikasi; dipanggil ulang saat bahasa berganti.
pub(crate) fn set_menus(cx: &mut App) {
    cx.set_menus([Menu::new("Lega").items([
        MenuItem::action(t!("menu.settings"), OpenSettings),
        MenuItem::separator(),
        MenuItem::action(t!("menu.quit"), Quit),
    ])]);
}

fn main() {
    // `lega <folder>` langsung memindai folder itu (berguna untuk demo dan testing).
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    application().run(|cx: &mut App| {
        settings::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &OpenSettings, cx| {
            // Ditunda: aksi ini bisa datang selagi jendelanya sedang diproses,
            // dan jendela yang sedang diproses tidak bisa di-update dari sini.
            cx.defer(|cx| {
                for handle in cx.windows() {
                    if let Some(handle) = handle.downcast::<app::LegaApp>() {
                        handle
                            .update(cx, |app, window, cx| app.open_settings(window, cx))
                            .ok();
                    }
                }
            });
        });
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
        ]);
        set_menus(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1080.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Title bar menyatu dengan header aplikasi.
                titlebar: Some(TitlebarOptions {
                    title: Some("Lega".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(21.))),
                }),
                window_min_size: Some(size(px(640.), px(420.))),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| app::LegaApp::new(initial, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
