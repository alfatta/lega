//! Cleanup: moving items to the Trash and keeping score of what was freed.
//!
//! Lega never deletes anything permanently; every cleanup goes through the
//! system Trash so the user can restore it.

/// Why moving an item to the Trash failed.
#[derive(Debug)]
pub enum TrashError {
    /// The item no longer exists on disk.
    Gone,
    /// The item exists but its metadata could not be read.
    Unreadable(String),
    /// The OS refused the move for lack of permission.
    NoPermission(TrashFailure),
    /// Any other failure reported by the Trash implementation.
    Failed(TrashFailure),
}

/// System-provided details about a failed move to the Trash.
#[derive(Debug)]
pub struct TrashFailure {
    /// The error of the last attempt.
    pub error: String,
    /// The error of an earlier attempt, when a fallback method was tried.
    pub earlier: Option<String>,
}

impl TrashError {
    /// Whether the item is gone from disk, so it should disappear from the
    /// tree even though this attempt did not move it.
    pub fn item_is_gone(&self) -> bool {
        matches!(self, TrashError::Gone)
    }
}

/// Running totals of everything moved to the Trash in this app session.
/// It deliberately survives new scans, so the user sees the overall result.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupLedger {
    freed_bytes: u64,
    trashed_items: u64,
}

impl CleanupLedger {
    /// Records one item of `bytes` moved to the Trash.
    pub fn record(&mut self, bytes: u64) {
        self.freed_bytes += bytes;
        self.trashed_items += 1;
    }

    /// Total bytes moved to the Trash.
    pub fn freed_bytes(&self) -> u64 {
        self.freed_bytes
    }

    /// Number of items moved to the Trash.
    pub fn trashed_items(&self) -> u64 {
        self.trashed_items
    }

    /// Whether nothing has been moved to the Trash yet.
    pub fn is_empty(&self) -> bool {
        self.trashed_items == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_accumulates() {
        let mut ledger = CleanupLedger::default();
        assert!(ledger.is_empty());
        ledger.record(100);
        ledger.record(50);
        assert_eq!(ledger.freed_bytes(), 150);
        assert_eq!(ledger.trashed_items(), 2);
    }
}
