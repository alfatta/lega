//! The file tree aggregate: every file and folder found by a scan.
//!
//! Nodes live in a flat arena (`Vec<FileNode>`) and refer to each other by
//! [`NodeId`]. A child always has a larger id than its parent, which lets the
//! builder roll sizes up in a single reverse pass.
//!
//! The tree is the single source of truth for sizes. When an item is moved to
//! the Trash it is detached with [`FileTree::remove`], which keeps every
//! ancestor's size, file count, category breakdown and child order correct.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use super::category::{Breakdown, CATEGORY_COUNT, Category, single_category_breakdown};

/// Index of a node inside a [`FileTree`].
pub type NodeId = u32;

/// What kind of filesystem entry a node represents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NodeKind {
    #[default]
    File,
    Dir,
    /// Symbolic links are never followed and always weigh zero bytes.
    Symlink,
    /// Sockets, FIFOs, device files and the like.
    Other,
}

/// One file or folder in the tree.
#[derive(Debug)]
pub struct FileNode {
    pub name: Box<str>,
    /// Bytes on disk; for a folder, the total of everything inside it.
    pub size: u64,
    /// Regular files contained (1 for a file itself; symlinks count as 0).
    pub file_count: u64,
    pub kind: NodeKind,
    /// `None` for the root and for nodes detached by [`FileTree::remove`].
    pub parent: Option<NodeId>,
    /// Children, always sorted from largest to smallest.
    pub children: Vec<NodeId>,
    /// Part of this folder's content could not be read.
    pub incomplete: bool,
    /// This node was detached after being moved to the Trash.
    pub removed: bool,
    /// File category; for a folder, the category taking the most space inside.
    pub category: Category,
    /// Index into `FileTree::breakdowns`, or `NO_BREAKDOWN` for non-folders.
    breakdown_slot: u32,
}

/// Marker for nodes that have no per-category breakdown (everything but folders).
const NO_BREAKDOWN: u32 = u32::MAX;

/// A scanned directory hierarchy rooted at an absolute path.
#[derive(Debug)]
pub struct FileTree {
    root_path: PathBuf,
    nodes: Vec<FileNode>,
    /// Bytes per category for every folder, addressed by `breakdown_slot`.
    breakdowns: Vec<Breakdown>,
}

impl FileTree {
    /// Id of the root folder.
    pub const ROOT: NodeId = 0;

    /// Absolute path of the scanned folder.
    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    /// Returns the node with the given id.
    ///
    /// # Panics
    /// Panics if `id` does not belong to this tree.
    pub fn node(&self, id: NodeId) -> &FileNode {
        &self.nodes[id as usize]
    }

    /// Every node id in the arena, including detached ones.
    pub fn node_ids(&self) -> impl Iterator<Item = NodeId> + use<> {
        0..self.nodes.len() as NodeId
    }

    /// Rebuilds the absolute path of a node by walking up to the root.
    pub fn path_of(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut cursor = id;
        while let Some(parent) = self.node(cursor).parent {
            parts.push(&*self.node(cursor).name);
            cursor = parent;
        }
        let mut path = self.root_path.clone();
        path.extend(parts.into_iter().rev());
        path
    }

    /// Bytes per category inside `id`; a file reports only its own size.
    pub fn breakdown(&self, id: NodeId) -> Breakdown {
        let node = self.node(id);
        if node.breakdown_slot != NO_BREAKDOWN {
            self.breakdowns[node.breakdown_slot as usize]
        } else {
            single_category_breakdown(node.category, node.size)
        }
    }

    /// Every regular file that is still present (not moved to the Trash).
    pub fn files(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.node_ids()
            .filter(|&id| self.node(id).kind == NodeKind::File && !self.is_removed(id))
    }

    /// Detaches `id` after it was moved to the Trash.
    ///
    /// Every ancestor loses the node's size, file count and category bytes,
    /// their dominant category is recomputed and sibling order is re-sorted.
    /// Returns the number of bytes released. The root cannot be removed and
    /// yields `0`.
    pub fn remove(&mut self, id: NodeId) -> u64 {
        let Some(parent) = self.node(id).parent else {
            return 0;
        };
        let (size, files) = (self.node(id).size, self.node(id).file_count);
        let removed_breakdown = self.breakdown(id);
        self.nodes[parent as usize].children.retain(|&c| c != id);
        self.nodes[id as usize].parent = None;
        self.nodes[id as usize].removed = true;

        let mut cursor = Some(parent);
        while let Some(ancestor) = cursor {
            let node = &mut self.nodes[ancestor as usize];
            node.size = node.size.saturating_sub(size);
            node.file_count = node.file_count.saturating_sub(files);
            cursor = node.parent;

            let slot = node.breakdown_slot as usize;
            let breakdown = &mut self.breakdowns[slot];
            for (bytes, removed) in breakdown.iter_mut().zip(removed_breakdown) {
                *bytes = bytes.saturating_sub(removed);
            }
            self.nodes[ancestor as usize].category = Category::dominant(&self.breakdowns[slot]);

            // This folder shrank, so its position among its siblings may change.
            if let Some(grandparent) = cursor {
                let mut siblings = std::mem::take(&mut self.nodes[grandparent as usize].children);
                siblings.sort_by_key(|&c| Reverse(self.nodes[c as usize].size));
                self.nodes[grandparent as usize].children = siblings;
            }
        }
        size
    }

    /// Whether `id`, or any of its ancestors, was detached by [`FileTree::remove`].
    pub fn is_removed(&self, id: NodeId) -> bool {
        let mut cursor = id;
        loop {
            let node = self.node(cursor);
            if node.removed {
                return true;
            }
            match node.parent {
                Some(parent) => cursor = parent,
                None => return false,
            }
        }
    }

    /// The chain of nodes from the root down to `id`, both included.
    /// Used to render the breadcrumb.
    pub fn ancestry(&self, id: NodeId) -> Vec<NodeId> {
        let mut chain = vec![id];
        let mut cursor = id;
        while let Some(parent) = self.node(cursor).parent {
            chain.push(parent);
            cursor = parent;
        }
        chain.reverse();
        chain
    }
}

/// Incrementally assembles a [`FileTree`] while a scan discovers entries.
///
/// Entries are added with only their own size; [`FileTreeBuilder::build`]
/// then rolls sizes, file counts and category breakdowns up into folders and
/// sorts every folder's children from largest to smallest.
#[derive(Debug)]
pub struct FileTreeBuilder {
    root_path: PathBuf,
    nodes: Vec<FileNode>,
    breakdowns: Vec<Breakdown>,
}

impl FileTreeBuilder {
    /// Starts a tree whose root folder is `root_path` and itself occupies
    /// `root_size` bytes (the folder entry, not its content).
    pub fn new(root_path: PathBuf, root_size: u64) -> Self {
        let root_name = root_path.to_string_lossy().into_owned().into_boxed_str();
        Self {
            root_path,
            nodes: vec![FileNode {
                name: root_name,
                size: root_size,
                file_count: 0,
                kind: NodeKind::Dir,
                parent: None,
                children: Vec::new(),
                incomplete: false,
                removed: false,
                category: Category::Other,
                breakdown_slot: 0,
            }],
            breakdowns: vec![[0; CATEGORY_COUNT]],
        }
    }

    /// Adds an entry under `parent` and returns its id.
    ///
    /// `size` is the entry's own size; folder totals are computed in
    /// [`FileTreeBuilder::build`]. Files are categorized by name.
    pub fn add(&mut self, parent: NodeId, name: Box<str>, kind: NodeKind, size: u64) -> NodeId {
        let id = self.nodes.len() as NodeId;
        let category = if kind == NodeKind::File {
            Category::from_file_name(&name)
        } else {
            Category::Other
        };
        let breakdown_slot = if kind == NodeKind::Dir {
            self.breakdowns.push([0; CATEGORY_COUNT]);
            (self.breakdowns.len() - 1) as u32
        } else {
            NO_BREAKDOWN
        };
        self.nodes.push(FileNode {
            name,
            size,
            file_count: u64::from(kind == NodeKind::File),
            kind,
            parent: Some(parent),
            children: Vec::new(),
            incomplete: false,
            removed: false,
            category,
            breakdown_slot,
        });
        self.nodes[parent as usize].children.push(id);
        id
    }

    /// Flags a folder whose content could not be read completely. The flag
    /// propagates to every ancestor when the tree is built.
    pub fn mark_incomplete(&mut self, id: NodeId) {
        self.nodes[id as usize].incomplete = true;
    }

    /// Finishes the tree: aggregates sizes, file counts, incompleteness and
    /// category breakdowns into folders, then sorts children by size.
    pub fn build(self) -> FileTree {
        let Self {
            root_path,
            mut nodes,
            mut breakdowns,
        } = self;

        // Children always have larger ids than their parents, so a single
        // reverse pass visits every child before its parent.
        for id in (1..nodes.len()).rev() {
            let node = &nodes[id];
            let (size, file_count, incomplete) = (node.size, node.file_count, node.incomplete);
            let contribution = if node.breakdown_slot != NO_BREAKDOWN {
                breakdowns[node.breakdown_slot as usize]
            } else {
                single_category_breakdown(node.category, size)
            };
            if let Some(parent) = node.parent {
                let parent = &mut nodes[parent as usize];
                parent.size += size;
                parent.file_count += file_count;
                parent.incomplete |= incomplete;
                let parent_breakdown = &mut breakdowns[parent.breakdown_slot as usize];
                for (bytes, added) in parent_breakdown.iter_mut().zip(contribution) {
                    *bytes += added;
                }
            }
        }
        for node in &mut nodes {
            if node.breakdown_slot != NO_BREAKDOWN {
                node.category = Category::dominant(&breakdowns[node.breakdown_slot as usize]);
            }
        }
        let sizes: Vec<u64> = nodes.iter().map(|n| n.size).collect();
        for node in &mut nodes {
            node.children
                .sort_unstable_by(|&a, &b| sizes[b as usize].cmp(&sizes[a as usize]));
        }

        FileTree {
            root_path,
            nodes,
            breakdowns,
        }
    }
}

/// Small in-memory trees for unit tests across layers.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// Builds this tree (folder sizes are zero, so totals equal file sizes):
    ///
    /// ```text
    /// /data
    /// ├── a/
    /// │   ├── deep/
    /// │   │   └── huge.mp4   800
    /// │   └── small.txt       10
    /// └── b/
    ///     └── mid.jpg        300
    /// ```
    pub fn sample_tree() -> FileTree {
        let mut builder = FileTreeBuilder::new(PathBuf::from("/data"), 0);
        let a = builder.add(FileTree::ROOT, "a".into(), NodeKind::Dir, 0);
        let deep = builder.add(a, "deep".into(), NodeKind::Dir, 0);
        builder.add(deep, "huge.mp4".into(), NodeKind::File, 800);
        builder.add(a, "small.txt".into(), NodeKind::File, 10);
        let b = builder.add(FileTree::ROOT, "b".into(), NodeKind::Dir, 0);
        builder.add(b, "mid.jpg".into(), NodeKind::File, 300);
        builder.build()
    }

    /// Finds the child of `parent` called `name`.
    pub fn child(tree: &FileTree, parent: NodeId, name: &str) -> NodeId {
        tree.node(parent)
            .children
            .iter()
            .copied()
            .find(|&c| &*tree.node(c).name == name)
            .unwrap_or_else(|| panic!("no child named {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{child, sample_tree};
    use super::*;

    #[test]
    fn build_rolls_up_sizes_counts_and_categories() {
        let tree = sample_tree();
        let root = tree.node(FileTree::ROOT);
        assert_eq!(root.size, 1110);
        assert_eq!(root.file_count, 3);
        assert_eq!(
            &*tree.node(root.children[0]).name,
            "a",
            "largest child first"
        );

        let a = child(&tree, FileTree::ROOT, "a");
        assert_eq!(tree.node(a).category, Category::Video);
        let breakdown = tree.breakdown(FileTree::ROOT);
        assert_eq!(breakdown[Category::Video as usize], 800);
        assert_eq!(breakdown[Category::Image as usize], 300);
        assert_eq!(breakdown[Category::Document as usize], 10);
    }

    #[test]
    fn paths_and_ancestry() {
        let tree = sample_tree();
        let a = child(&tree, FileTree::ROOT, "a");
        let deep = child(&tree, a, "deep");
        let huge = child(&tree, deep, "huge.mp4");
        assert_eq!(tree.path_of(huge), PathBuf::from("/data/a/deep/huge.mp4"));
        assert_eq!(tree.ancestry(huge), vec![FileTree::ROOT, a, deep, huge]);
    }

    #[test]
    fn remove_updates_ancestors_order_and_categories() {
        let mut tree = sample_tree();
        let a = child(&tree, FileTree::ROOT, "a");
        let deep = child(&tree, a, "deep");
        let huge = child(&tree, deep, "huge.mp4");

        assert_eq!(tree.remove(huge), 800);
        assert_eq!(tree.node(FileTree::ROOT).size, 310);
        assert_eq!(tree.node(FileTree::ROOT).file_count, 2);
        assert!(tree.is_removed(huge));
        assert!(!tree.is_removed(deep));
        // `b` is now larger than `a`, so the root's child order flips.
        assert_eq!(&*tree.node(tree.node(FileTree::ROOT).children[0]).name, "b");
        assert_eq!(tree.node(a).category, Category::Document);
        assert_eq!(tree.breakdown(FileTree::ROOT)[Category::Video as usize], 0);
        assert_eq!(tree.files().count(), 2);
        // The root can never be removed.
        assert_eq!(tree.remove(FileTree::ROOT), 0);
    }

    #[test]
    fn removing_a_folder_hides_its_descendants() {
        let mut tree = sample_tree();
        let a = child(&tree, FileTree::ROOT, "a");
        let small = child(&tree, a, "small.txt");
        tree.remove(a);
        assert!(tree.is_removed(small));
        assert_eq!(tree.files().count(), 1);
    }
}
