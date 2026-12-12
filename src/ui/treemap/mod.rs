//! Treemap geometry, independent of rendering.
//!
//! - [`squarify`] turns a list of sizes into near-square rectangles.
//! - [`layout`] decides which folder children get a tile of their own.

pub mod layout;
pub mod squarify;
