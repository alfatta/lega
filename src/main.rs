mod app;
mod category;
mod cleanup;
mod duplicates;
mod scan;
mod treemap;
mod treemap_view;

use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions,
    point, prelude::*, px, size,
};
use gpui_platform::application;

actions!(lega, [Quit]);

fn main() {
    // `lega <folder>` langsung memindai folder itu (berguna untuk demo dan testing).
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    application().run(|cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus([Menu::new("Lega").items([MenuItem::action("Keluar dari Lega", Quit)])]);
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
                // Title bar menyatu dengan header gelap aplikasi.
                titlebar: Some(TitlebarOptions {
                    title: Some("Lega".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(21.))),
                }),
                window_min_size: Some(size(px(640.), px(420.))),
                ..Default::default()
            },
            move |_, cx| cx.new(|cx| app::LegaApp::new(initial, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
