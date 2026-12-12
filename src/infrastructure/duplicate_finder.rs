//! Finds files with identical content by hashing them with blake3.
//!
//! Three successive filters keep the work small even with many files:
//! 1. Group by size; a file with a unique size cannot have a duplicate.
//! 2. Hash the first 64 KB of each remaining file.
//! 3. Hash the full content of files whose heads still match.
//!
//! Files that cannot be read are skipped instead of failing the search.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::Ordering;

use rayon::prelude::*;

use crate::application::progress::DuplicateProgress;
use crate::domain::duplicates::{DuplicateCandidate, DuplicateGroup, MIN_DUPLICATE_SIZE};
use crate::domain::file_tree::NodeId;

/// Bytes hashed in the quick "head" pass.
const HEAD_BYTES: usize = 64 * 1024;
/// Read buffer size for hashing.
const READ_BUFFER: usize = 256 * 1024;

/// Groups `candidates` into sets of identical files.
///
/// Blocking: call from a background thread. Groups are sorted by wasted space,
/// largest first. Returns `None` if `progress` was cancelled.
pub fn find_duplicates(
    candidates: Vec<DuplicateCandidate>,
    progress: &DuplicateProgress,
) -> Option<Vec<DuplicateGroup>> {
    let _finished = progress.job().finish_guard();

    // Pass 1: only sizes shared by several files can hold duplicates.
    let same_size = group_by_size(candidates);

    // Initial work estimate: every head plus every full body. Corrected after
    // pass 2, once we know which files really need a full read.
    let head_total: u64 = same_size
        .iter()
        .flatten()
        .map(|c| c.size.min(HEAD_BYTES as u64))
        .sum();
    let full_guess: u64 = same_size.iter().flatten().map(|c| c.size).sum();
    progress
        .total_bytes
        .store(head_total + full_guess, Ordering::Relaxed);

    // Pass 2: hash the head of each file.
    let mut same_head: Vec<Vec<DuplicateCandidate>> = Vec::new();
    for group in same_size {
        if progress.job().is_cancelled() {
            return None;
        }
        same_head.extend(split_by_hash(group, Some(HEAD_BYTES), progress));
    }

    let full_total: u64 = same_head
        .iter()
        .flatten()
        .filter(|c| c.size > HEAD_BYTES as u64)
        .map(|c| c.size)
        .sum();
    progress.total_bytes.store(
        progress.done_bytes.load(Ordering::Relaxed) + full_total,
        Ordering::Relaxed,
    );

    // Pass 3: hash full contents, except for files already read entirely in pass 2.
    let mut groups = Vec::new();
    for group in same_head {
        if progress.job().is_cancelled() {
            return None;
        }
        let size = group[0].size;
        let confirmed = if size <= HEAD_BYTES as u64 {
            vec![group]
        } else {
            split_by_hash(group, None, progress)
        };
        for identical in confirmed {
            let mut ids: Vec<NodeId> = identical.into_iter().map(|c| c.id).collect();
            ids.sort_unstable();
            groups.push(DuplicateGroup { size, ids });
        }
    }
    if progress.job().is_cancelled() {
        return None;
    }
    groups.sort_by_key(|g| Reverse(g.wasted()));
    Some(groups)
}

/// Buckets candidates by size, dropping files below [`MIN_DUPLICATE_SIZE`]
/// and sizes that occur only once.
fn group_by_size(candidates: Vec<DuplicateCandidate>) -> Vec<Vec<DuplicateCandidate>> {
    let mut by_size: HashMap<u64, Vec<DuplicateCandidate>> = HashMap::new();
    for candidate in candidates {
        if candidate.size >= MIN_DUPLICATE_SIZE {
            by_size.entry(candidate.size).or_default().push(candidate);
        }
    }
    by_size.into_values().filter(|g| g.len() > 1).collect()
}

/// Hashes every file of `group` in parallel (up to `limit` bytes each) and
/// returns the sub-groups that share a hash. Unreadable files are dropped.
fn split_by_hash(
    group: Vec<DuplicateCandidate>,
    limit: Option<usize>,
    progress: &DuplicateProgress,
) -> Vec<Vec<DuplicateCandidate>> {
    let hashed: Vec<(blake3::Hash, DuplicateCandidate)> = group
        .into_par_iter()
        .filter_map(|c| Some((hash_file(&c.path, limit, progress).ok()?, c)))
        .collect();

    let mut by_hash: HashMap<blake3::Hash, Vec<DuplicateCandidate>> = HashMap::new();
    for (hash, candidate) in hashed {
        by_hash.entry(hash).or_default().push(candidate);
    }
    by_hash.into_values().filter(|g| g.len() > 1).collect()
}

/// Hashes up to `limit` bytes of `path` (the whole file when `None`),
/// reporting progress and stopping early when cancelled.
fn hash_file(
    path: &Path,
    limit: Option<usize>,
    progress: &DuplicateProgress,
) -> io::Result<blake3::Hash> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; READ_BUFFER];
    let mut remaining = limit.unwrap_or(usize::MAX);
    while remaining > 0 {
        if progress.job().is_cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let want = buf.len().min(remaining);
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        remaining -= n;
        progress.done_bytes.fetch_add(n as u64, Ordering::Relaxed);
    }
    Ok(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn candidate(id: NodeId, path: PathBuf) -> DuplicateCandidate {
        let size = fs::metadata(&path).unwrap().len();
        DuplicateCandidate { id, path, size }
    }

    #[test]
    fn finds_identical_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let n = 2 * MIN_DUPLICATE_SIZE as usize;
        let content: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
        let mut same_head_diff_tail = content.clone();
        *same_head_diff_tail.last_mut().unwrap() ^= 1;

        let a = file(dir.path(), "a.bin", &content);
        let b = file(dir.path(), "b.bin", &content);
        let c = file(dir.path(), "c.bin", &content);
        let d = file(dir.path(), "different-tail.bin", &same_head_diff_tail);
        let e = file(dir.path(), "unique.bin", &vec![9u8; n + 10]);
        let small1 = file(dir.path(), "small1", b"hello");
        let small2 = file(dir.path(), "small2", b"hello");

        let candidates = vec![
            candidate(1, a),
            candidate(2, b),
            candidate(3, d),
            candidate(4, e),
            candidate(5, c),
            candidate(6, small1),
            candidate(7, small2),
        ];
        let progress = DuplicateProgress::default();
        let groups = find_duplicates(candidates, &progress).unwrap();

        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].ids, vec![1, 2, 5]);
        assert_eq!(groups[0].wasted(), 2 * n as u64);
        assert!(progress.job().is_finished());
        assert!((progress.fraction() - 1.).abs() < 0.01);
    }

    #[test]
    fn unreadable_or_missing_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let content = vec![1u8; MIN_DUPLICATE_SIZE as usize];
        let a = file(dir.path(), "a", &content);
        let b = file(dir.path(), "b", &content);
        let candidates = vec![
            candidate(1, a),
            candidate(2, b.clone()),
            DuplicateCandidate {
                id: 3,
                path: dir.path().join("missing"),
                size: MIN_DUPLICATE_SIZE,
            },
        ];
        fs::remove_file(&b).unwrap();
        let groups = find_duplicates(candidates, &DuplicateProgress::default()).unwrap();
        assert!(groups.is_empty());
    }

    #[test]
    fn cancel_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let content = vec![1u8; MIN_DUPLICATE_SIZE as usize];
        let candidates = vec![
            candidate(1, file(dir.path(), "a", &content)),
            candidate(2, file(dir.path(), "b", &content)),
        ];
        let progress = DuplicateProgress::default();
        progress.job().cancel();
        assert!(find_duplicates(candidates, &progress).is_none());
        assert!(progress.job().is_finished());
    }
}
