//! Disk scanner: walks a folder in parallel and builds a [`FileTree`].
//!
//! Safety rules:
//! - Symlinks are never followed; they are recorded with a size of zero.
//! - Hardlinks and folders reachable twice (bind mounts, firmlinks) are only
//!   counted once, keyed by their (device, inode) pair.
//! - Unreadable files and folders are skipped and reported, never fatal.
//! - Sizes are the space actually allocated on disk, not the nominal length,
//!   so cloud placeholders that were never downloaded do not count.

use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use jwalk::{DirEntry, WalkDirGeneric};

use crate::application::progress::ScanProgress;
use crate::domain::file_tree::{FileTree, FileTreeBuilder, NodeId, NodeKind};
use crate::domain::scan_report::{ScanError, ScanReport, SkipReason, SkippedEntry};

/// How many skipped paths are kept as examples for the UI.
const MAX_SKIPPED_SAMPLES: usize = 200;

/// System and virtual folders that are never entered, so that scanning `/`
/// does not wander into other disks or virtual filesystems, nor count the
/// same volume twice.
const EXCLUDED_DIRS: &[&str] = &[
    "/System/Volumes",
    "/Volumes",
    "/dev",
    "/proc",
    "/sys",
    "/run",
    "/net",
    "/home/.zfs",
];

/// Scans `root` recursively and returns the resulting report.
///
/// This call blocks until the walk completes or `progress` is cancelled, so
/// run it on a background thread. `progress` is updated as entries are found
/// and is marked finished on every exit path.
pub fn scan(root: &Path, progress: Arc<ScanProgress>) -> Result<ScanReport, ScanError> {
    let _finished = progress.job().finish_guard();
    let started = Instant::now();

    let root = root.canonicalize()?;
    let root_md = fs::metadata(&root)?;
    if !root_md.is_dir() {
        return Err(ScanError::NotAFolder);
    }

    let seen = Arc::new(SeenInodes::default());
    SeenInodes::first_visit(&seen.dirs, inode_key(&root_md));

    let walk = parallel_walk(&root, seen, progress.clone());
    let mut builder = FileTreeBuilder::new(root.clone(), allocated_size(&root_md));
    // Folder path -> node id, used to attach children and to locate the
    // nearest known folder of a skipped path.
    let mut dir_ids: HashMap<PathBuf, NodeId> = HashMap::from([(root, FileTree::ROOT)]);
    let mut skips = SkipLog::default();

    for item in walk {
        if progress.job().is_cancelled() {
            break;
        }
        let entry = match item {
            Ok(entry) => entry,
            Err(err) => {
                let path = err.path().map(Path::to_path_buf).unwrap_or_default();
                let reason = skip_reason_from_walk_error(&err);
                skips.record(path, reason, &mut builder, &dir_ids, &progress);
                continue;
            }
        };
        if entry.depth == 0 {
            continue;
        }
        let info = &entry.client_state;
        if info.exclude {
            continue;
        }
        let Some(&parent) = dir_ids.get(entry.parent_path()) else {
            continue;
        };
        if let Some(reason) = &info.error {
            let path = entry.path();
            skips.record(path, reason.clone(), &mut builder, &dir_ids, &progress);
        }

        let name = entry
            .file_name
            .to_string_lossy()
            .into_owned()
            .into_boxed_str();
        let id = builder.add(parent, name, info.kind, info.size);
        progress.bytes.fetch_add(info.size, Ordering::Relaxed);

        match info.kind {
            NodeKind::Dir => {
                let path = entry.path();
                progress.dirs.fetch_add(1, Ordering::Relaxed);
                progress.set_current_dir(&path);
                // jwalk does not yield read_dir failures as `Err` items; it
                // stores them on the folder entry. Without this check a folder
                // we may not open would look empty instead of incomplete.
                let read_error = entry
                    .read_children
                    .as_ref()
                    .and_then(|children| children.error())
                    .map(skip_reason_from_walk_error);
                dir_ids.insert(path.clone(), id);
                if let Some(reason) = read_error {
                    skips.record(path, reason, &mut builder, &dir_ids, &progress);
                }
            }
            NodeKind::File => {
                progress.files.fetch_add(1, Ordering::Relaxed);
            }
            NodeKind::Symlink | NodeKind::Other => {}
        }
    }
    drop(dir_ids);

    let tree = builder.build();
    Ok(ScanReport {
        scanned_files: tree.node(FileTree::ROOT).file_count,
        tree,
        skipped: skips.samples,
        skipped_count: skips.count,
        elapsed: started.elapsed(),
        cancelled: progress.job().is_cancelled(),
    })
}

/// Per-entry facts computed in parallel on jwalk's worker threads.
#[derive(Debug, Default)]
struct EntryInfo {
    size: u64,
    kind: NodeKind,
    /// Leave out of the tree (already seen, or an excluded system folder).
    exclude: bool,
    /// The entry's metadata could not be read.
    error: Option<SkipReason>,
}

type Walk = WalkDirGeneric<((), EntryInfo)>;

/// Configures a parallel, non-following walk that inspects every entry on
/// the worker threads and prunes excluded or already-visited folders.
fn parallel_walk(root: &Path, seen: Arc<SeenInodes>, progress: Arc<ScanProgress>) -> Walk {
    Walk::new(root)
        .follow_links(false)
        .skip_hidden(false)
        .sort(false)
        .process_read_dir(move |depth, _dir, _state, children| {
            // `depth == None` means jwalk is processing the root entry itself.
            if depth.is_none() {
                return;
            }
            if progress.job().is_cancelled() {
                children.clear();
                return;
            }
            for child in children.iter_mut().flatten() {
                let info = inspect(child, &seen);
                if info.exclude {
                    child.read_children = None;
                }
                child.client_state = info;
            }
        })
}

/// Reads an entry's metadata and decides its kind, size and whether it
/// should be skipped.
fn inspect(entry: &DirEntry<((), EntryInfo)>, seen: &SeenInodes) -> EntryInfo {
    let file_type = entry.file_type;
    if file_type.is_symlink() {
        return EntryInfo {
            kind: NodeKind::Symlink,
            ..Default::default()
        };
    }
    let kind = if file_type.is_dir() {
        NodeKind::Dir
    } else if file_type.is_file() {
        NodeKind::File
    } else {
        NodeKind::Other
    };
    let path = entry.path();
    let md = match fs::symlink_metadata(&path) {
        Ok(md) => md,
        Err(err) => {
            return EntryInfo {
                kind,
                error: Some(SkipReason::from_io_error(&err)),
                ..Default::default()
            };
        }
    };
    let exclude = kind == NodeKind::Dir
        && (is_excluded(&path) || !SeenInodes::first_visit(&seen.dirs, inode_key(&md)));
    // Hardlinks: the same file appears in several places; count it once.
    let counted = kind != NodeKind::File
        || link_count(&md) <= 1
        || SeenInodes::first_visit(&seen.files, inode_key(&md));
    EntryInfo {
        size: if counted { allocated_size(&md) } else { 0 },
        kind,
        exclude,
        error: None,
    }
}

/// Whether `path` is one of the [`EXCLUDED_DIRS`].
fn is_excluded(path: &Path) -> bool {
    EXCLUDED_DIRS
        .iter()
        .any(|excluded| path == Path::new(excluded))
}

/// (device, inode) pairs already visited, shared across worker threads.
#[derive(Default)]
struct SeenInodes {
    dirs: Mutex<HashSet<(u64, u64)>>,
    files: Mutex<HashSet<(u64, u64)>>,
}

impl SeenInodes {
    /// Records `key` in `set` and returns `true` if it was not there yet.
    /// Entries without a key (non-Unix platforms) always count as new.
    fn first_visit(set: &Mutex<HashSet<(u64, u64)>>, key: Option<(u64, u64)>) -> bool {
        match key {
            Some(key) => set.lock().map(|mut seen| seen.insert(key)).unwrap_or(true),
            None => true,
        }
    }
}

/// Identity of a file on disk: its (device, inode) pair.
#[cfg(unix)]
fn inode_key(md: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((md.dev(), md.ino()))
}

#[cfg(not(unix))]
fn inode_key(_md: &Metadata) -> Option<(u64, u64)> {
    None
}

/// Number of hardlinks pointing at the file.
#[cfg(unix)]
fn link_count(md: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.nlink()
}

#[cfg(not(unix))]
fn link_count(_md: &Metadata) -> u64 {
    1
}

/// Space actually used on disk (allocated 512-byte blocks).
#[cfg(unix)]
fn allocated_size(md: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.blocks() * 512
}

#[cfg(not(unix))]
fn allocated_size(md: &Metadata) -> u64 {
    md.len()
}

/// Maps a jwalk error to a user-facing skip reason.
fn skip_reason_from_walk_error(err: &jwalk::Error) -> SkipReason {
    err.io_error().map_or_else(
        || SkipReason::Other(err.to_string()),
        SkipReason::from_io_error,
    )
}

/// Counts skipped locations and keeps a bounded sample of them.
#[derive(Default)]
struct SkipLog {
    samples: Vec<SkippedEntry>,
    count: u64,
}

impl SkipLog {
    /// Records a skipped `path` and flags the nearest folder already in the
    /// tree as incomplete.
    fn record(
        &mut self,
        path: PathBuf,
        reason: SkipReason,
        builder: &mut FileTreeBuilder,
        dir_ids: &HashMap<PathBuf, NodeId>,
        progress: &ScanProgress,
    ) {
        self.count += 1;
        progress.skipped.fetch_add(1, Ordering::Relaxed);
        if let Some(&folder) = path.ancestors().find_map(|p| dir_ids.get(p)) {
            builder.mark_incomplete(folder);
        }
        if self.samples.len() < MAX_SKIPPED_SAMPLES {
            self.samples.push(SkippedEntry { path, reason });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write;

    use super::*;
    use crate::domain::category::Category;
    use crate::domain::file_tree::FileNode;

    fn write_file(path: &Path, len: usize) {
        let mut f = File::create(path).unwrap();
        f.write_all(&vec![7u8; len]).unwrap();
    }

    fn run(root: &Path) -> ScanReport {
        scan(root, Arc::new(ScanProgress::default())).unwrap()
    }

    fn child_named<'a>(tree: &'a FileTree, parent: NodeId, name: &str) -> Option<&'a FileNode> {
        tree.node(parent)
            .children
            .iter()
            .map(|&c| tree.node(c))
            .find(|n| &*n.name == name)
    }

    #[test]
    fn sizes_roll_up_and_children_sorted_desc() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        write_file(&dir.path().join("small.bin"), 10_000);
        write_file(&dir.path().join("sub/big.bin"), 500_000);
        write_file(&dir.path().join("mid.bin"), 100_000);

        let report = run(dir.path());
        let tree = &report.tree;
        let root = tree.node(FileTree::ROOT);
        assert_eq!(root.file_count, 3);

        let sizes: Vec<u64> = root.children.iter().map(|&c| tree.node(c).size).collect();
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]), "{sizes:?}");
        assert_eq!(&*tree.node(root.children[0]).name, "sub");
        assert!(root.size >= 610_000);
        assert_eq!(report.skipped_count, 0);
    }

    #[test]
    fn categories_are_detected_from_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("media")).unwrap();
        write_file(&dir.path().join("media/film.mp4"), 400_000);
        write_file(&dir.path().join("media/photo.jpg"), 100_000);

        let report = run(dir.path());
        let media = child_named(&report.tree, FileTree::ROOT, "media").unwrap();
        assert_eq!(media.category, Category::Video);
        let breakdown = report.tree.breakdown(FileTree::ROOT);
        assert!(breakdown[Category::Video as usize] >= 400_000);
        assert!(breakdown[Category::Image as usize] >= 100_000);
    }

    #[cfg(unix)]
    #[test]
    fn hardlinks_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        write_file(&dir.path().join("a.bin"), 300_000);
        fs::hard_link(dir.path().join("a.bin"), dir.path().join("b.bin")).unwrap();

        let report = run(dir.path());
        let a = child_named(&report.tree, FileTree::ROOT, "a.bin")
            .unwrap()
            .size;
        let b = child_named(&report.tree, FileTree::ROOT, "b.bin")
            .unwrap()
            .size;
        assert!(a == 0 || b == 0, "a={a} b={b}");
        assert!(a + b >= 300_000);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_not_followed_and_loops_terminate() {
        let outside = tempfile::tempdir().unwrap();
        write_file(&outside.path().join("huge.bin"), 1_000_000);

        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link_out")).unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).unwrap();

        let report = run(dir.path());
        let link = child_named(&report.tree, FileTree::ROOT, "link_out").unwrap();
        assert_eq!(link.kind, NodeKind::Symlink);
        assert_eq!(link.size, 0);
        assert!(link.children.is_empty());
        assert!(report.tree.node(FileTree::ROOT).size < 1_000_000);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_dir_is_skipped_not_fatal() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        fs::create_dir(&locked).unwrap();
        write_file(&locked.join("secret.bin"), 50_000);
        write_file(&dir.path().join("ok.bin"), 1_000);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

        let report = run(dir.path());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        // When tests run as root the folder is still readable; that is fine too.
        let running_as_root = fs::read_dir(&locked).is_ok();
        if !running_as_root {
            assert!(report.skipped_count >= 1);
            assert!(report.tree.node(FileTree::ROOT).incomplete);
            let locked = child_named(&report.tree, FileTree::ROOT, "locked").unwrap();
            assert!(locked.incomplete, "skipped: {:?}", report.skipped);
        }
        assert!(child_named(&report.tree, FileTree::ROOT, "ok.bin").is_some());
    }

    #[test]
    fn cancel_stops_early() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..50 {
            let sub = dir.path().join(format!("d{i}"));
            fs::create_dir(&sub).unwrap();
            write_file(&sub.join("f"), 10);
        }
        let progress = Arc::new(ScanProgress::default());
        progress.job().cancel();
        let report = scan(dir.path(), progress.clone()).unwrap();
        assert!(report.cancelled);
        assert!(progress.job().is_finished());
    }

    #[test]
    fn not_a_folder_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.txt");
        write_file(&file, 5);
        let progress = Arc::new(ScanProgress::default());
        let err = scan(&file, progress.clone()).unwrap_err();
        assert!(matches!(err, ScanError::NotAFolder), "{err:?}");
        assert!(progress.job().is_finished());
    }

    #[test]
    fn path_of_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        write_file(&dir.path().join("a/b/c.txt"), 5);
        let report = run(dir.path());
        let tree = &report.tree;
        let a = tree.node(FileTree::ROOT).children[0];
        let b = tree.node(a).children[0];
        let c = tree.node(b).children[0];
        assert_eq!(
            tree.path_of(c),
            dir.path().canonicalize().unwrap().join("a/b/c.txt")
        );
        assert_eq!(tree.ancestry(c), vec![FileTree::ROOT, a, b, c]);
    }

    #[test]
    fn removal_shrinks_scanned_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("a")).unwrap();
        write_file(&dir.path().join("a/huge.bin"), 800_000);

        let mut report = run(dir.path());
        let tree = &mut report.tree;
        let a = tree.node(FileTree::ROOT).children[0];
        let huge = tree.node(a).children[0];
        let before = tree.node(FileTree::ROOT).size;
        let freed = tree.remove(huge);
        assert!(freed >= 800_000);
        assert_eq!(tree.node(FileTree::ROOT).size, before - freed);
        assert_eq!(report.scanned_files, 1, "scan totals stay unchanged");
    }
}
