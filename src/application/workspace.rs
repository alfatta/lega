//! The workspace: exploring the result of one finished scan.

use crate::domain::file_tree::{FileTree, NodeId, NodeKind};
use crate::domain::scan_report::ScanReport;

/// A finished scan together with where the user is looking in it.
#[derive(Debug)]
pub struct Workspace {
    report: ScanReport,
    /// The folder currently open.
    current: NodeId,
    /// The item picked for actions such as "Move to Trash".
    selected: Option<NodeId>,
}

impl Workspace {
    /// Opens a report at its root folder with nothing selected.
    pub fn new(report: ScanReport) -> Self {
        Self {
            report,
            current: FileTree::ROOT,
            selected: None,
        }
    }

    /// The scan this workspace explores.
    pub fn report(&self) -> &ScanReport {
        &self.report
    }

    /// The scanned file tree.
    pub fn tree(&self) -> &FileTree {
        &self.report.tree
    }

    /// The folder currently open.
    pub fn current(&self) -> NodeId {
        self.current
    }

    /// The selected item, if any.
    pub fn selected(&self) -> Option<NodeId> {
        self.selected
    }

    /// Opens `target`; for a file, opens the folder containing it.
    ///
    /// Changing folders clears the selection. Returns `true` when the open
    /// folder actually changed.
    pub fn open(&mut self, target: NodeId) -> bool {
        let node = self.tree().node(target);
        let folder = if node.kind == NodeKind::Dir {
            target
        } else {
            node.parent.unwrap_or(FileTree::ROOT)
        };
        if self.current == folder {
            return false;
        }
        self.current = folder;
        self.selected = None;
        true
    }

    /// The parent of the open folder, or `None` at the root.
    pub fn parent_folder(&self) -> Option<NodeId> {
        self.tree().node(self.current).parent
    }

    /// Selects `id`, or clears the selection if `id` was already selected.
    pub fn toggle_selection(&mut self, id: NodeId) {
        self.selected = if self.selected == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    /// Selects `id`.
    pub fn select(&mut self, id: NodeId) {
        self.selected = Some(id);
    }

    /// Clears the selection.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// Removes `id` from the tree after it left the disk and returns the
    /// bytes released.
    ///
    /// The selection is cleared, and if the open folder was inside the
    /// removed item the workspace falls back to the root.
    pub fn remove(&mut self, id: NodeId) -> u64 {
        let freed = self.report.tree.remove(id);
        if self.report.tree.is_removed(self.current) {
            self.current = FileTree::ROOT;
        }
        self.selected = None;
        freed
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::domain::file_tree::fixtures::{child, sample_tree};

    fn workspace() -> Workspace {
        Workspace::new(ScanReport {
            tree: sample_tree(),
            skipped: Vec::new(),
            skipped_count: 0,
            scanned_files: 3,
            elapsed: Duration::ZERO,
            cancelled: false,
        })
    }

    #[test]
    fn opening_a_file_opens_its_folder_and_clears_selection() {
        let mut ws = workspace();
        let b = child(ws.tree(), FileTree::ROOT, "b");
        let mid = child(ws.tree(), b, "mid.jpg");

        ws.select(mid);
        assert!(ws.open(mid));
        assert_eq!(ws.current(), b);
        assert_eq!(ws.selected(), None);
        assert!(!ws.open(b), "already open");
        assert_eq!(ws.parent_folder(), Some(FileTree::ROOT));
    }

    #[test]
    fn toggling_selection() {
        let mut ws = workspace();
        let a = child(ws.tree(), FileTree::ROOT, "a");
        ws.toggle_selection(a);
        assert_eq!(ws.selected(), Some(a));
        ws.toggle_selection(a);
        assert_eq!(ws.selected(), None);
    }

    #[test]
    fn removing_the_open_folder_returns_to_root() {
        let mut ws = workspace();
        let a = child(ws.tree(), FileTree::ROOT, "a");
        let deep = child(ws.tree(), a, "deep");
        ws.open(deep);
        ws.select(deep);

        assert_eq!(ws.remove(a), 810);
        assert_eq!(ws.current(), FileTree::ROOT);
        assert_eq!(ws.selected(), None);
    }
}
