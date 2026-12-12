//! The outcome of scanning a folder, and the ways a scan can fall short.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use super::file_tree::FileTree;

/// Everything a finished (or cancelled) scan produced.
#[derive(Debug)]
pub struct ScanReport {
    pub tree: FileTree,
    /// A bounded sample of locations that were skipped; see `skipped_count`
    /// for the real total.
    pub skipped: Vec<SkippedEntry>,
    /// How many locations were skipped in total.
    pub skipped_count: u64,
    /// Files found when the scan finished. Unlike the tree's own counters it
    /// does not shrink when items are later moved to the Trash.
    pub scanned_files: u64,
    pub elapsed: Duration,
    /// The user stopped the scan before it finished.
    pub cancelled: bool,
}

/// A path the scanner could not read, with the reason why.
#[derive(Debug)]
pub struct SkippedEntry {
    pub path: PathBuf,
    pub reason: SkipReason,
}

/// Why a location was skipped. Kept as data (not text) so the UI can render
/// it in whichever language is active at display time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// The OS denied access.
    NoPermission,
    /// The entry disappeared while it was being scanned.
    Gone,
    /// Any other I/O failure, with the system's description.
    Other(String),
}

impl SkipReason {
    /// Maps an I/O error to the reason shown to the user.
    pub fn from_io_error(err: &io::Error) -> SkipReason {
        match err.kind() {
            io::ErrorKind::PermissionDenied => SkipReason::NoPermission,
            io::ErrorKind::NotFound => SkipReason::Gone,
            _ => SkipReason::Other(err.to_string()),
        }
    }
}

/// Why a scan could not start at all.
#[derive(Debug)]
pub enum ScanError {
    /// The chosen path exists but is not a directory.
    NotAFolder,
    /// The root could not be resolved or read.
    Io(io::Error),
}

impl From<io::Error> for ScanError {
    fn from(err: io::Error) -> Self {
        ScanError::Io(err)
    }
}
