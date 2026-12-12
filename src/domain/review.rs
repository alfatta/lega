//! Review session: walk through the largest files one at a time and decide
//! to keep or trash each of them.

use std::cmp::Reverse;

use super::file_tree::{FileTree, NodeId};

/// How many files a single review session offers.
pub const REVIEW_QUEUE_LEN: usize = 30;
/// Files smaller than this are not worth reviewing.
pub const MIN_REVIEW_SIZE: u64 = 1024 * 1024;

/// The state of one review pass over the largest files.
#[derive(Debug)]
pub struct ReviewSession {
    /// Files to review, largest first.
    queue: Vec<NodeId>,
    /// Position of the next undecided file in `queue`.
    index: usize,
    kept: u64,
    trashed: u64,
    trashed_bytes: u64,
}

impl ReviewSession {
    /// Starts a session with the largest present files of `tree`.
    pub fn new(tree: &FileTree) -> Self {
        let mut files: Vec<NodeId> = tree
            .files()
            .filter(|&id| tree.node(id).size >= MIN_REVIEW_SIZE)
            .collect();
        files.sort_by_key(|&id| Reverse(tree.node(id).size));
        files.truncate(REVIEW_QUEUE_LEN);
        Self {
            queue: files,
            index: 0,
            kept: 0,
            trashed: 0,
            trashed_bytes: 0,
        }
    }

    /// Number of files in the queue (decided or not).
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    /// Whether there was nothing large enough to review.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Files the user chose to keep.
    pub fn kept(&self) -> u64 {
        self.kept
    }

    /// Files moved to the Trash during this session.
    pub fn trashed(&self) -> u64 {
        self.trashed
    }

    /// Bytes freed by files trashed during this session.
    pub fn trashed_bytes(&self) -> u64 {
        self.trashed_bytes
    }

    /// The queue position and id of the file awaiting a decision, skipping
    /// files that were removed elsewhere in the meantime. `None` when the
    /// session is finished.
    pub fn current(&self, tree: &FileTree) -> Option<(usize, NodeId)> {
        self.queue
            .iter()
            .enumerate()
            .skip(self.index)
            .find(|&(_, &id)| !tree.is_removed(id))
            .map(|(pos, &id)| (pos, id))
    }

    /// Keeps the current file and advances. Returns `false` when there was
    /// nothing left to decide.
    pub fn keep_current(&mut self, tree: &FileTree) -> bool {
        let Some((pos, _)) = self.current(tree) else {
            return false;
        };
        self.kept += 1;
        self.index = pos + 1;
        true
    }

    /// Records that `id` was moved to the Trash and advances past it.
    ///
    /// Only files that are still ahead in the queue count; anything else
    /// (already decided, or not part of this session) is ignored and `false`
    /// is returned.
    pub fn record_trashed(&mut self, id: NodeId, freed: u64) -> bool {
        match self.queue.iter().position(|&queued| queued == id) {
            Some(pos) if pos >= self.index => {
                self.trashed += 1;
                self.trashed_bytes += freed;
                self.index = pos + 1;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::domain::file_tree::{FileTreeBuilder, NodeKind};

    const MB: u64 = MIN_REVIEW_SIZE;

    /// Root with three files of 3, 2 and 1 MB plus one tiny file.
    fn tree() -> (FileTree, [NodeId; 3]) {
        let mut builder = FileTreeBuilder::new(PathBuf::from("/r"), 0);
        let one = builder.add(FileTree::ROOT, "one.bin".into(), NodeKind::File, MB);
        let three = builder.add(FileTree::ROOT, "three.bin".into(), NodeKind::File, 3 * MB);
        builder.add(FileTree::ROOT, "tiny.bin".into(), NodeKind::File, 10);
        let two = builder.add(FileTree::ROOT, "two.bin".into(), NodeKind::File, 2 * MB);
        (builder.build(), [three, two, one])
    }

    #[test]
    fn queues_largest_files_only() {
        let (tree, [three, ..]) = tree();
        let session = ReviewSession::new(&tree);
        assert_eq!(session.len(), 3);
        assert_eq!(session.current(&tree), Some((0, three)));
    }

    #[test]
    fn keep_and_trash_advance_the_queue() {
        let (mut tree, [three, two, one]) = tree();
        let mut session = ReviewSession::new(&tree);

        assert!(session.keep_current(&tree));
        assert_eq!(session.current(&tree), Some((1, two)));

        let freed = tree.remove(two);
        assert!(session.record_trashed(two, freed));
        assert!(!session.record_trashed(three, 0), "already decided");
        assert_eq!(session.current(&tree), Some((2, one)));

        // Removed elsewhere: silently skipped.
        tree.remove(one);
        assert_eq!(session.current(&tree), None);
        assert!(!session.keep_current(&tree));
        assert_eq!((session.kept(), session.trashed()), (1, 1));
        assert_eq!(session.trashed_bytes(), 2 * MB);
    }
}
