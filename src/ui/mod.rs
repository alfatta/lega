//! Presentation layer: the GPUI window, its views and visual styling.
//!
//! - [`app`] holds the root view and every screen built on it.
//! - [`components`], [`theme`], [`format`] and [`labels`] are shared helpers
//!   for building those screens.
//! - [`treemap`] holds the treemap geometry, independent of rendering.
//! - [`menu`] and [`preferences`] wire app-wide actions and settings.

pub mod app;
pub mod components;
pub mod format;
pub mod labels;
pub mod menu;
pub mod preferences;
pub mod theme;
pub mod treemap;

pub use app::LegaApp;
