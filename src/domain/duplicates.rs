//! Duplicate files: files whose content is byte-for-byte identical.
//!
//! This module defines what counts as a duplicate candidate and how a group
//! of duplicates is valued. Actually comparing file contents is done by
//! `infrastructure::duplicate_finder`.

use std::path::PathBuf;

use super::file_tree::{FileTree, NodeId};

/// Files smaller than this are ignored: hashing them costs time while
/// removing them would barely free any space.
pub const MIN_DUPLICATE_SIZE: u64 = 1024 * 1024;

/// A file that may have identical copies elsewhere in the tree.
#[derive(Debug)]
pub struct DuplicateCandidate {
    pub id: NodeId,
    pub path: PathBuf,
    pub size: u64,
}

/// Two or more files with identical content.
#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    /// Size of a single copy.
    pub size: u64,
    /// The identical files, sorted by id.
    pub ids: Vec<NodeId>,
}

impl DuplicateGroup {
    /// Space that would be freed by keeping just one copy.
    pub fn wasted(&self) -> u64 {
        self.size * (self.ids.len() as u64).saturating_sub(1)
    }

    /// This group without the files that have since been moved to the Trash,
    /// or `None` once fewer than two copies remain (no longer a duplicate).
    pub fn without_removed(&self, tree: &FileTree) -> Option<DuplicateGroup> {
        let ids: Vec<NodeId> = self
            .ids
            .iter()
            .copied()
            .filter(|&id| !tree.is_removed(id))
            .collect();
        (ids.len() > 1).then_some(DuplicateGroup {
            size: self.size,
            ids,
        })
    }
}

/// Collects every present file large enough to be worth comparing.
pub fn candidates_in(tree: &FileTree) -> Vec<DuplicateCandidate> {
    tree.files()
        .filter(|&id| tree.node(id).size >= MIN_DUPLICATE_SIZE)
        .map(|id| DuplicateCandidate {
            id,
            path: tree.path_of(id),
            size: tree.node(id).size,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::file_tree::fixtures::{child, sample_tree};

    #[test]
    fn wasted_counts_all_but_one_copy() {
        let group = DuplicateGroup {
            size: 100,
            ids: vec![1, 2, 3],
        };
        assert_eq!(group.wasted(), 200);
    }

    #[test]
    fn removed_copies_are_dropped_from_groups() {
        let mut tree = sample_tree();
        let b = child(&tree, FileTree::ROOT, "b");
        let mid = child(&tree, b, "mid.jpg");
        let a = child(&tree, FileTree::ROOT, "a");
        let small = child(&tree, a, "small.txt");
        let group = DuplicateGroup {
            size: 10,
            ids: vec![small, mid],
        };
        assert!(group.without_removed(&tree).is_some());
        tree.remove(mid);
        assert!(group.without_removed(&tree).is_none());
    }
}
