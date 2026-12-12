//! Chooses which children of a folder get their own treemap tile and where
//! each tile goes.

use std::cmp::Reverse;

use crate::domain::file_tree::{FileTree, NodeId};

use super::squarify::{Rect, squarify};

/// What a treemap tile stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileEntry {
    /// A single file or folder.
    Node(NodeId),
    /// Several small items merged because they are too small to draw one by one.
    Rest { count: usize, size: u64 },
}

impl TileEntry {
    /// Bytes represented by this tile.
    pub fn size(self, tree: &FileTree) -> u64 {
        match self {
            TileEntry::Node(id) => tree.node(id).size,
            TileEntry::Rest { size, .. } => size,
        }
    }
}

/// Lays the children of `parent` out inside `bounds`.
///
/// At most `max_items` children get a tile of their own, and only while
/// their tile would cover at least `min_area` square pixels; the remaining
/// children are merged into one [`TileEntry::Rest`] tile. Empty children are
/// left out.
pub fn layout_children(
    tree: &FileTree,
    parent: NodeId,
    bounds: Rect,
    max_items: usize,
    min_area: f32,
) -> Vec<(TileEntry, Rect)> {
    let node = tree.node(parent);
    let total = node.size.max(1) as f64;
    let area = (bounds.w * bounds.h) as f64;

    let children: Vec<NodeId> = node
        .children
        .iter()
        .copied()
        .filter(|&c| tree.node(c).size > 0)
        .collect();
    // Children are sorted by size, so the drawable ones form a prefix.
    let keep = children
        .iter()
        .take(max_items)
        .take_while(|&&c| (tree.node(c).size as f64 / total * area) as f32 >= min_area)
        .count();

    let mut entries: Vec<TileEntry> = children[..keep]
        .iter()
        .map(|&c| TileEntry::Node(c))
        .collect();
    let rest = &children[keep..];
    if !rest.is_empty() {
        let size = rest.iter().map(|&c| tree.node(c).size).sum();
        entries.push(TileEntry::Rest {
            count: rest.len(),
            size,
        });
    }
    // The merged tile may be larger than some kept items; squarify needs
    // descending sizes.
    entries.sort_by_key(|e| Reverse(e.size(tree)));

    let sizes: Vec<u64> = entries.iter().map(|e| e.size(tree)).collect();
    entries.into_iter().zip(squarify(&sizes, bounds)).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::domain::file_tree::{FileTreeBuilder, NodeKind};

    #[test]
    fn small_children_are_merged_into_a_rest_tile() {
        let mut builder = FileTreeBuilder::new(PathBuf::from("/r"), 0);
        let big = builder.add(FileTree::ROOT, "big".into(), NodeKind::File, 1000);
        builder.add(FileTree::ROOT, "tiny1".into(), NodeKind::File, 1);
        builder.add(FileTree::ROOT, "tiny2".into(), NodeKind::File, 1);
        builder.add(FileTree::ROOT, "empty".into(), NodeKind::File, 0);
        let tree = builder.build();

        let tiles = layout_children(
            &tree,
            FileTree::ROOT,
            Rect::new(0., 0., 100., 100.),
            10,
            50.,
        );
        let entries: Vec<TileEntry> = tiles.iter().map(|(e, _)| *e).collect();
        assert_eq!(
            entries,
            vec![TileEntry::Node(big), TileEntry::Rest { count: 2, size: 2 }]
        );
    }
}
