//! Domain layer: the core model of Lega.
//!
//! Everything here describes *what* the app reasons about (files, folders,
//! categories, duplicates, review decisions, cleanup results, preferences)
//! without knowing *how* data is read from disk or drawn on screen. Code in
//! this layer performs no I/O and has no dependency on the UI toolkit, which
//! keeps it easy to unit test.

pub mod category;
pub mod cleanup;
pub mod duplicates;
pub mod file_tree;
pub mod preferences;
pub mod review;
pub mod scan_report;
