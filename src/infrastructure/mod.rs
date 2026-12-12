//! Infrastructure layer: adapters to the operating system and third-party
//! crates.
//!
//! Each module turns an outside concern (the filesystem, hashing, the system
//! Trash, the config file, the OS locale) into the plain domain types the
//! rest of the app works with.

pub mod duplicate_finder;
pub mod filesystem_scanner;
pub mod preferences_store;
pub mod system_locale;
pub mod trash;
