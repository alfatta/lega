//! Light and dark color palettes.
//!
//! The active palette is a global that is re-selected every time the window
//! renders (see `LegaApp::render`), so the "System" theme follows macOS
//! switching between light and dark immediately.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Hsla, Rgba, hsla, rgb};

use crate::domain::category::Category;

/// Every themeable color, as `0xRRGGBB`.
struct Palette {
    bg: u32,
    surface: u32,
    surface_hover: u32,
    border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_hover: u32,
    warn: u32,
    danger: u32,
    danger_strong: u32,
    /// Lightness of the merged "+N more" treemap tile: (normal, hovered).
    rest_tile: (f32, f32),
}

const DARK: Palette = Palette {
    bg: 0x121216,
    surface: 0x1c1c22,
    surface_hover: 0x26262e,
    border: 0x2c2c35,
    text: 0xececf1,
    muted: 0x9696a3,
    accent: 0x6d8cff,
    accent_hover: 0x8aa3ff,
    warn: 0xe8a25a,
    danger: 0xe5605c,
    danger_strong: 0xb8423f,
    rest_tile: (0.22, 0.28),
};

const LIGHT: Palette = Palette {
    bg: 0xf5f5f7,
    surface: 0xffffff,
    surface_hover: 0xebebf0,
    border: 0xdadae0,
    text: 0x1d1d22,
    muted: 0x6c6c78,
    accent: 0x4a6cf7,
    accent_hover: 0x3858e0,
    warn: 0xb0640f,
    danger: 0xd0413d,
    danger_strong: 0xb8423f,
    rest_tile: (0.60, 0.54),
};

static DARK_ACTIVE: AtomicBool = AtomicBool::new(true);

/// Selects the dark (`true`) or light (`false`) palette.
pub fn set_dark(dark: bool) {
    DARK_ACTIVE.store(dark, Ordering::Relaxed);
}

/// Whether the dark palette is active.
pub fn is_dark() -> bool {
    DARK_ACTIVE.load(Ordering::Relaxed)
}

fn palette() -> &'static Palette {
    if is_dark() { &DARK } else { &LIGHT }
}

/// Generates one accessor per palette color, e.g. `theme::accent()`.
macro_rules! colors {
    ($($name:ident),* $(,)?) => {
        $(
            #[doc = concat!("The `", stringify!($name), "` color of the active palette.")]
            pub fn $name() -> Rgba { rgb(palette().$name) }
        )*
    };
}

colors!(
    bg,
    surface,
    surface_hover,
    border,
    text,
    muted,
    accent,
    accent_hover,
    warn,
    danger,
    danger_strong,
);

/// Background of the merged "+N more" treemap tile.
pub fn rest_tile(hovered: bool) -> Hsla {
    let (normal, hover) = palette().rest_tile;
    hsla(0., 0., if hovered { hover } else { normal }, 1.)
}

/// Translucent dark layer behind modal dialogs.
pub fn backdrop() -> Hsla {
    hsla(0., 0., 0., if is_dark() { 0.55 } else { 0.3 })
}

/// Hue (0..1) and saturation of each file category.
fn category_hue_saturation(category: Category) -> (f32, f32) {
    match category {
        Category::Video => (0.97, 0.55),
        Category::Image => (0.40, 0.45),
        Category::Audio => (0.78, 0.45),
        Category::Document => (0.58, 0.55),
        Category::Archive => (0.09, 0.65),
        Category::Code => (0.50, 0.40),
        Category::Other => (0.65, 0.08),
    }
}

/// The color of a file category at the given lightness, brightened slightly
/// while hovered. Shared by the treemap, list, legend and review card.
pub fn category_color(category: Category, lightness: f32, hovered: bool) -> Hsla {
    let (hue, saturation) = category_hue_saturation(category);
    let lightness = if hovered { lightness + 0.10 } else { lightness };
    hsla(hue, saturation, lightness, 1.)
}
