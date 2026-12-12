//! Palet warna terang dan gelap.
//!
//! Palet aktif disimpan global dan dipilih ulang setiap kali jendela digambar
//! (lihat `LegaApp::render`), jadi mode "Sistem" langsung ikut saat macOS
//! berganti terang/gelap.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Hsla, Rgba, hsla, rgb};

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
    /// Kotak gabungan "+N lainnya" di treemap.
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

pub fn set_dark(dark: bool) {
    DARK_ACTIVE.store(dark, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK_ACTIVE.load(Ordering::Relaxed)
}

fn palette() -> &'static Palette {
    if is_dark() { &DARK } else { &LIGHT }
}

macro_rules! colors {
    ($($name:ident),* $(,)?) => {
        $(pub fn $name() -> Rgba { rgb(palette().$name) })*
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

pub fn rest_tile(hovered: bool) -> Hsla {
    let (normal, hover) = palette().rest_tile;
    hsla(0., 0., if hovered { hover } else { normal }, 1.)
}

/// Latar gelap transparan di belakang dialog.
pub fn backdrop() -> Hsla {
    hsla(0., 0., 0., if is_dark() { 0.55 } else { 0.3 })
}
