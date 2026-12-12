//! Deteksi file duplikat (isi sama persis).
//!
//! Tiga saringan supaya cepat walau banyak file:
//! 1. Kelompokkan per ukuran; ukuran unik pasti bukan duplikat.
//! 2. Hash blake3 dari 64 KB pertama.
//! 3. Hash blake3 seluruh isi untuk yang masih sama.
//!
//! File yang gagal dibaca dilewati, tidak membuat proses gagal.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rayon::prelude::*;

use crate::scan::NodeId;

/// File yang lebih kecil dari ini diabaikan: menghemat waktu, dan tidak
/// berarti banyak untuk ruang disk.
pub const MIN_SIZE: u64 = 1024 * 1024;
const HEAD_BYTES: usize = 64 * 1024;

pub struct Candidate {
    pub id: NodeId,
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct Group {
    /// Ukuran satu file.
    pub size: u64,
    pub ids: Vec<NodeId>,
}

impl Group {
    /// Ruang yang bisa dihemat kalau hanya disisakan satu salinan.
    pub fn wasted(&self) -> u64 {
        self.size * (self.ids.len() as u64).saturating_sub(1)
    }
}

#[derive(Default)]
pub struct Progress {
    pub done_bytes: AtomicU64,
    pub total_bytes: AtomicU64,
    cancelled: AtomicBool,
    finished: AtomicBool,
}

impl Progress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// 0.0 sampai 1.0
    pub fn fraction(&self) -> f32 {
        let total = self.total_bytes.load(Ordering::Relaxed);
        if total == 0 {
            return 0.;
        }
        (self.done_bytes.load(Ordering::Relaxed) as f64 / total as f64).min(1.) as f32
    }
}

struct FinishGuard<'a>(&'a Progress);

impl Drop for FinishGuard<'_> {
    fn drop(&mut self) {
        self.0.finished.store(true, Ordering::Release);
    }
}

/// Cari grup duplikat di antara `candidates`. Blocking: panggil dari background.
/// Hasil diurutkan dari ruang terbuang terbesar. `None` kalau dibatalkan.
pub fn find(candidates: Vec<Candidate>, progress: &Progress) -> Option<Vec<Group>> {
    let _guard = FinishGuard(progress);

    // 1. Per ukuran.
    let mut by_size: HashMap<u64, Vec<Candidate>> = HashMap::new();
    for c in candidates {
        if c.size >= MIN_SIZE {
            by_size.entry(c.size).or_default().push(c);
        }
    }
    let same_size: Vec<Vec<Candidate>> = by_size.into_values().filter(|g| g.len() > 1).collect();

    // Perkiraan total kerja: kepala semua file + seluruh isi (dikoreksi setelah tahap 2).
    let head_total: u64 = same_size
        .iter()
        .flatten()
        .map(|c| c.size.min(HEAD_BYTES as u64))
        .sum();
    let full_guess: u64 = same_size.iter().flatten().map(|c| c.size).sum();
    progress
        .total_bytes
        .store(head_total + full_guess, Ordering::Relaxed);

    // 2. Hash kepala file.
    let mut stage2: Vec<Vec<Candidate>> = Vec::new();
    for group in same_size {
        if progress.is_cancelled() {
            return None;
        }
        let hashed: Vec<(blake3::Hash, Candidate)> = group
            .into_par_iter()
            .filter_map(|c| {
                let h = hash_file(&c.path, Some(HEAD_BYTES), progress).ok()?;
                Some((h, c))
            })
            .collect();
        stage2.extend(split_by_hash(hashed));
    }

    // Koreksi total: yang lolos ke tahap 3 saja yang dibaca penuh.
    let full_total: u64 = stage2
        .iter()
        .flatten()
        .filter(|c| c.size > HEAD_BYTES as u64)
        .map(|c| c.size)
        .sum();
    progress.total_bytes.store(
        progress.done_bytes.load(Ordering::Relaxed) + full_total,
        Ordering::Relaxed,
    );

    // 3. Hash seluruh isi (kecuali file yang sudah habis terbaca di tahap 2).
    let mut groups = Vec::new();
    for group in stage2 {
        if progress.is_cancelled() {
            return None;
        }
        let size = group[0].size;
        let confirmed = if size <= HEAD_BYTES as u64 {
            vec![group]
        } else {
            let hashed: Vec<(blake3::Hash, Candidate)> = group
                .into_par_iter()
                .filter_map(|c| {
                    let h = hash_file(&c.path, None, progress).ok()?;
                    Some((h, c))
                })
                .collect();
            split_by_hash(hashed)
        };
        for g in confirmed {
            let mut ids: Vec<NodeId> = g.into_iter().map(|c| c.id).collect();
            ids.sort_unstable();
            groups.push(Group { size, ids });
        }
    }
    if progress.is_cancelled() {
        return None;
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.wasted()));
    Some(groups)
}

fn split_by_hash(hashed: Vec<(blake3::Hash, Candidate)>) -> Vec<Vec<Candidate>> {
    let mut by_hash: HashMap<blake3::Hash, Vec<Candidate>> = HashMap::new();
    for (h, c) in hashed {
        by_hash.entry(h).or_default().push(c);
    }
    by_hash.into_values().filter(|g| g.len() > 1).collect()
}

fn hash_file(path: &Path, limit: Option<usize>, progress: &Progress) -> io::Result<blake3::Hash> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut remaining = limit.unwrap_or(usize::MAX);
    while remaining > 0 {
        if progress.is_cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "dibatalkan"));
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
    use super::*;
    use std::fs;

    fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, bytes).unwrap();
        p
    }

    fn cand(id: NodeId, path: PathBuf) -> Candidate {
        let size = fs::metadata(&path).unwrap().len();
        Candidate { id, path, size }
    }

    #[test]
    fn finds_identical_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let n = 2 * MIN_SIZE as usize;
        let content: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
        let mut same_head_diff_tail = content.clone();
        *same_head_diff_tail.last_mut().unwrap() ^= 1;

        let a = file(dir.path(), "a.bin", &content);
        let b = file(dir.path(), "b.bin", &content);
        let c = file(dir.path(), "c.bin", &content);
        let d = file(dir.path(), "beda-ekor.bin", &same_head_diff_tail);
        let e = file(dir.path(), "unik.bin", &vec![9u8; n + 10]);
        let small1 = file(dir.path(), "kecil1", b"halo");
        let small2 = file(dir.path(), "kecil2", b"halo");

        let cands = vec![
            cand(1, a),
            cand(2, b),
            cand(3, d),
            cand(4, e),
            cand(5, c),
            cand(6, small1),
            cand(7, small2),
        ];
        let progress = Progress::default();
        let groups = find(cands, &progress).unwrap();

        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].ids, vec![1, 2, 5]);
        assert_eq!(groups[0].wasted(), 2 * n as u64);
        assert!(progress.is_finished());
        assert!((progress.fraction() - 1.).abs() < 0.01);
    }

    #[test]
    fn unreadable_or_missing_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let content = vec![1u8; MIN_SIZE as usize];
        let a = file(dir.path(), "a", &content);
        let b = file(dir.path(), "b", &content);
        let cands = vec![
            cand(1, a),
            cand(2, b.clone()),
            Candidate {
                id: 3,
                path: dir.path().join("hilang"),
                size: MIN_SIZE,
            },
        ];
        fs::remove_file(&b).unwrap();
        let groups = find(cands, &Progress::default()).unwrap();
        assert!(groups.is_empty());
    }

    #[test]
    fn cancel_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let content = vec![1u8; MIN_SIZE as usize];
        let cands = vec![
            cand(1, file(dir.path(), "a", &content)),
            cand(2, file(dir.path(), "b", &content)),
        ];
        let progress = Progress::default();
        progress.cancel();
        assert!(find(cands, &progress).is_none());
        assert!(progress.is_finished());
    }
}
