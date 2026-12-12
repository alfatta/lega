//! Scanner disk: jalan di background, hasilnya pohon (arena) node file/folder.
//!
//! Aturan keamanan:
//! - Symlink tidak pernah diikuti, ukurannya dihitung 0.
//! - Hardlink dan folder yang sama (bind mount, firmlink) hanya dihitung sekali,
//!   berdasarkan pasangan (device, inode).
//! - Folder atau file yang tidak bisa dibaca dilewati dan dicatat, tidak bikin crash.
//! - Ukuran = ruang yang benar-benar terpakai di disk (blok teralokasi), bukan
//!   ukuran nominal. File cloud yang belum diunduh jadi tidak ikut terhitung.

use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jwalk::{DirEntry, WalkDirGeneric};

use crate::category::{Breakdown, COUNT, Category};

pub type NodeId = u32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Debug)]
pub struct Node {
    pub name: Box<str>,
    /// Ukuran total (untuk folder: termasuk semua isinya).
    pub size: u64,
    /// Jumlah file biasa di dalamnya (untuk file: 1; symlink tidak dihitung).
    pub file_count: u64,
    pub kind: Kind,
    pub parent: Option<NodeId>,
    /// Anak-anak, sudah diurutkan dari yang terbesar.
    pub children: Vec<NodeId>,
    /// Isi folder ini tidak bisa dibaca seluruhnya.
    pub incomplete: bool,
    /// Sudah dipindah ke Trash.
    pub removed: bool,
    /// Jenis file; untuk folder: jenis yang paling banyak memakan ruang di dalamnya.
    pub category: Category,
    /// Indeks ke `Tree::breakdowns` (hanya folder).
    slot: u32,
}

const NO_SLOT: u32 = u32::MAX;

#[derive(Debug)]
pub struct Tree {
    root_path: PathBuf,
    nodes: Vec<Node>,
    /// Ukuran per jenis file untuk setiap folder.
    breakdowns: Vec<Breakdown>,
}

impl Tree {
    pub const ROOT: NodeId = 0;

    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id as usize]
    }

    /// Path absolut sebuah node.
    pub fn path_of(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut cur = id;
        while let Some(parent) = self.node(cur).parent {
            parts.push(&*self.node(cur).name);
            cur = parent;
        }
        let mut path = self.root_path.clone();
        path.extend(parts.into_iter().rev());
        path
    }

    /// Lepas `id` dari pohon setelah item dipindah ke Trash: ukuran dan jumlah
    /// file semua folder induknya dikurangi, dan urutan anak diperbarui.
    /// Mengembalikan ukuran yang dilepas. Root tidak bisa dilepas.
    /// Ukuran per jenis file di dalam `id` (untuk file: ukurannya sendiri).
    pub fn breakdown(&self, id: NodeId) -> Breakdown {
        let node = self.node(id);
        if node.slot != NO_SLOT {
            self.breakdowns[node.slot as usize]
        } else {
            let mut b = [0; COUNT];
            b[node.category as usize] = node.size;
            b
        }
    }

    /// Semua file yang masih ada (belum dibuang).
    pub fn files(&self) -> impl Iterator<Item = NodeId> + '_ {
        (0..self.nodes.len() as NodeId)
            .filter(|&id| self.node(id).kind == Kind::File && !self.is_removed(id))
    }

    pub fn remove(&mut self, id: NodeId) -> u64 {
        let Some(parent) = self.node(id).parent else {
            return 0;
        };
        let (size, files) = (self.node(id).size, self.node(id).file_count);
        let removed_breakdown = self.breakdown(id);
        self.nodes[parent as usize].children.retain(|&c| c != id);
        self.nodes[id as usize].parent = None;
        self.nodes[id as usize].removed = true;

        let mut cur = Some(parent);
        while let Some(a) = cur {
            let node = &mut self.nodes[a as usize];
            node.size = node.size.saturating_sub(size);
            node.file_count = node.file_count.saturating_sub(files);
            cur = node.parent;
            let slot = node.slot as usize;
            let b = &mut self.breakdowns[slot];
            for (v, r) in b.iter_mut().zip(removed_breakdown) {
                *v = v.saturating_sub(r);
            }
            self.nodes[a as usize].category = Category::dominant(&self.breakdowns[slot]);
            // Ukuran folder ini berubah, jadi urutan di folder induknya ikut berubah.
            if let Some(p) = cur {
                let mut children = std::mem::take(&mut self.nodes[p as usize].children);
                children.sort_by_key(|&c| std::cmp::Reverse(self.nodes[c as usize].size));
                self.nodes[p as usize].children = children;
            }
        }
        size
    }

    /// Apakah `id` (atau salah satu induknya) sudah dilepas lewat [`Tree::remove`].
    pub fn is_removed(&self, id: NodeId) -> bool {
        let mut cur = id;
        loop {
            let node = self.node(cur);
            if node.removed {
                return true;
            }
            match node.parent {
                Some(p) => cur = p,
                None => return false,
            }
        }
    }

    /// Rantai node dari root sampai `id` (termasuk keduanya). Untuk breadcrumb (tahap 2).
    #[allow(dead_code)]
    pub fn ancestry(&self, id: NodeId) -> Vec<NodeId> {
        let mut chain = vec![id];
        let mut cur = id;
        while let Some(parent) = self.node(cur).parent {
            chain.push(parent);
            cur = parent;
        }
        chain.reverse();
        chain
    }
}

/// Progres yang dibaca UI selagi scan berjalan.
#[derive(Debug, Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub skipped: AtomicU64,
    current_dir: Mutex<PathBuf>,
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

    pub fn current_dir(&self) -> PathBuf {
        self.current_dir
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default()
    }
}

#[derive(Debug)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: SkipReason,
}

/// Kenapa sebuah lokasi dilewati. Teksnya dibuat saat ditampilkan, supaya
/// ikut bahasa yang aktif.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    NoPermission,
    /// Terhapus selagi dipindai.
    Gone,
    Other(String),
}

impl SkipReason {
    pub fn label(&self) -> String {
        match self {
            SkipReason::NoPermission => t!("skipped.reason_no_permission").into(),
            SkipReason::Gone => t!("skipped.reason_gone").into(),
            SkipReason::Other(detail) => {
                t!("skipped.reason_other", detail)
            }
        }
    }
}

#[derive(Debug)]
pub struct ScanResult {
    pub tree: Tree,
    #[allow(dead_code)]
    /// Contoh path yang dilewati (dibatasi, lihat `Progress::skipped` untuk jumlah total).
    pub skipped: Vec<Skipped>,
    pub skipped_count: u64,
    /// Jumlah file saat scan selesai (tidak berubah walau ada item dibuang).
    pub scanned_files: u64,
    pub elapsed: Duration,
    pub cancelled: bool,
}

const MAX_SKIPPED_SAMPLES: usize = 200;

/// Folder sistem/virtual yang dilewati supaya scan "/" tidak masuk ke
/// disk lain, filesystem virtual, atau menghitung volume yang sama dua kali.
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

/// Info per entri yang dihitung paralel di worker thread jwalk.
#[derive(Debug, Default)]
struct EntryInfo {
    size: u64,
    kind: Kind,
    /// Jangan dimasukkan ke pohon (duplikat atau folder yang dikecualikan).
    exclude: bool,
    /// Metadata gagal dibaca.
    error: Option<SkipReason>,
}

type Walk = WalkDirGeneric<((), EntryInfo)>;

#[derive(Default)]
struct Seen {
    dirs: Mutex<HashSet<(u64, u64)>>,
    files: Mutex<HashSet<(u64, u64)>>,
}

impl Seen {
    fn first_visit(set: &Mutex<HashSet<(u64, u64)>>, key: Option<(u64, u64)>) -> bool {
        match key {
            Some(key) => set.lock().map(|mut s| s.insert(key)).unwrap_or(true),
            None => true,
        }
    }
}

#[cfg(unix)]
fn file_key(md: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((md.dev(), md.ino()))
}

#[cfg(not(unix))]
fn file_key(_md: &Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(unix)]
fn link_count(md: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.nlink()
}

#[cfg(not(unix))]
fn link_count(_md: &Metadata) -> u64 {
    1
}

/// Ruang disk yang benar-benar dipakai.
#[cfg(unix)]
fn allocated_size(md: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.blocks() * 512
}

#[cfg(not(unix))]
fn allocated_size(md: &Metadata) -> u64 {
    md.len()
}

fn is_excluded(path: &Path) -> bool {
    EXCLUDED_DIRS.iter().any(|ex| path == Path::new(ex))
}

fn inspect(entry: &DirEntry<((), EntryInfo)>, seen: &Seen) -> EntryInfo {
    let ft = entry.file_type;
    if ft.is_symlink() {
        return EntryInfo {
            kind: Kind::Symlink,
            ..Default::default()
        };
    }
    let kind = if ft.is_dir() {
        Kind::Dir
    } else if ft.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    let path = entry.path();
    let md = match fs::symlink_metadata(&path) {
        Ok(md) => md,
        Err(err) => {
            return EntryInfo {
                kind,
                error: Some(friendly_reason(&err)),
                ..Default::default()
            };
        }
    };
    let exclude = match kind {
        Kind::Dir => is_excluded(&path) || !Seen::first_visit(&seen.dirs, file_key(&md)),
        _ => false,
    };
    // Hardlink: file yang sama muncul di beberapa tempat, hitung sekali saja.
    let counted =
        kind != Kind::File || link_count(&md) <= 1 || Seen::first_visit(&seen.files, file_key(&md));
    EntryInfo {
        size: if counted { allocated_size(&md) } else { 0 },
        kind,
        exclude,
        error: None,
    }
}

#[derive(Default)]
struct SkipLog {
    samples: Vec<Skipped>,
    count: u64,
}

impl SkipLog {
    fn record(
        &mut self,
        path: PathBuf,
        reason: SkipReason,
        nodes: &mut [Node],
        dir_ids: &HashMap<PathBuf, NodeId>,
        progress: &Progress,
    ) {
        self.count += 1;
        progress.skipped.fetch_add(1, Ordering::Relaxed);
        // Tandai folder terdekat yang kita kenal sebagai tidak lengkap.
        let mut p = path.as_path();
        loop {
            if let Some(&id) = dir_ids.get(p) {
                nodes[id as usize].incomplete = true;
                break;
            }
            match p.parent() {
                Some(parent) => p = parent,
                None => break,
            }
        }
        if self.samples.len() < MAX_SKIPPED_SAMPLES {
            self.samples.push(Skipped { path, reason });
        }
    }
}

/// Alasan dalam bahasa sehari-hari untuk ditampilkan ke pengguna.
fn friendly_reason(err: &io::Error) -> SkipReason {
    match err.kind() {
        io::ErrorKind::PermissionDenied => SkipReason::NoPermission,
        io::ErrorKind::NotFound => SkipReason::Gone,
        _ => SkipReason::Other(err.to_string()),
    }
}

fn friendly_jwalk_reason(err: &jwalk::Error) -> SkipReason {
    err.io_error()
        .map_or_else(|| SkipReason::Other(err.to_string()), friendly_reason)
}

/// Menandai `finished` saat scan selesai, termasuk kalau keluar lewat error.
struct FinishGuard(Arc<Progress>);

impl Drop for FinishGuard {
    fn drop(&mut self) {
        self.0.finished.store(true, Ordering::Release);
    }
}

/// Scan `root` secara rekursif. Fungsi ini blocking: panggil dari background thread.
pub fn scan(root: &Path, progress: Arc<Progress>) -> io::Result<ScanResult> {
    let _guard = FinishGuard(progress.clone());
    let started = Instant::now();

    let root = root.canonicalize()?;
    let root_md = fs::metadata(&root)?;
    if !root_md.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t!("errors.not_a_folder"),
        ));
    }

    let seen = Arc::new(Seen::default());
    Seen::first_visit(&seen.dirs, file_key(&root_md));

    let walk = {
        let seen = seen.clone();
        let progress = progress.clone();
        Walk::new(&root)
            .follow_links(false)
            .skip_hidden(false)
            .sort(false)
            .process_read_dir(move |depth, _dir, _state, children| {
                // depth == None: jwalk sedang memproses entri root itu sendiri.
                if depth.is_none() {
                    return;
                }
                if progress.is_cancelled() {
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
    };

    let root_name = root.to_string_lossy().into_owned().into_boxed_str();
    let mut nodes = vec![Node {
        name: root_name,
        size: allocated_size(&root_md),
        file_count: 0,
        kind: Kind::Dir,
        parent: None,
        children: Vec::new(),
        incomplete: false,
        removed: false,
        category: Category::Other,
        slot: 0,
    }];
    let mut breakdowns: Vec<Breakdown> = vec![[0; COUNT]];
    let mut dir_ids: HashMap<PathBuf, NodeId> = HashMap::from([(root.clone(), Tree::ROOT)]);
    let mut skips = SkipLog::default();

    for item in walk {
        if progress.is_cancelled() {
            break;
        }
        let entry = match item {
            Ok(entry) => entry,
            Err(err) => {
                let path = err.path().map(Path::to_path_buf).unwrap_or_default();
                let reason = friendly_jwalk_reason(&err);
                skips.record(path, reason, &mut nodes, &dir_ids, &progress);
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
            skips.record(
                entry.path(),
                reason.clone(),
                &mut nodes,
                &dir_ids,
                &progress,
            );
        }

        let id = nodes.len() as NodeId;
        let name = entry
            .file_name
            .to_string_lossy()
            .into_owned()
            .into_boxed_str();
        let category = if info.kind == Kind::File {
            Category::from_name(&name)
        } else {
            Category::Other
        };
        let slot = if info.kind == Kind::Dir {
            breakdowns.push([0; COUNT]);
            (breakdowns.len() - 1) as u32
        } else {
            NO_SLOT
        };
        nodes.push(Node {
            name,
            size: info.size,
            file_count: u64::from(info.kind == Kind::File),
            kind: info.kind,
            parent: Some(parent),
            children: Vec::new(),
            incomplete: false,
            removed: false,
            category,
            slot,
        });
        nodes[parent as usize].children.push(id);
        progress.bytes.fetch_add(info.size, Ordering::Relaxed);

        if info.kind == Kind::Dir {
            let path = entry.path();
            progress.dirs.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut cur) = progress.current_dir.lock() {
                cur.clone_from(&path);
            }
            // jwalk tidak mengembalikan error read_dir sebagai item `Err`, tapi
            // menyimpannya di entri foldernya. Tanpa cek ini folder tanpa izin
            // akan terlihat seperti folder kosong.
            let read_error = entry
                .read_children
                .as_ref()
                .and_then(|rc| rc.error())
                .map(friendly_jwalk_reason);
            dir_ids.insert(path.clone(), id);
            if let Some(reason) = read_error {
                skips.record(path, reason, &mut nodes, &dir_ids, &progress);
            }
        } else if info.kind == Kind::File {
            progress.files.fetch_add(1, Ordering::Relaxed);
        }
    }
    drop(dir_ids);

    // Anak selalu punya id lebih besar dari induknya, jadi cukup satu putaran mundur.
    for id in (1..nodes.len()).rev() {
        let n = &nodes[id];
        let (size, count, incomplete) = (n.size, n.file_count, n.incomplete);
        let contribution = if n.slot != NO_SLOT {
            breakdowns[n.slot as usize]
        } else {
            let mut b = [0; COUNT];
            b[n.category as usize] = size;
            b
        };
        if let Some(parent) = n.parent {
            let p = &mut nodes[parent as usize];
            p.size += size;
            p.file_count += count;
            p.incomplete |= incomplete;
            for (v, c) in breakdowns[p.slot as usize].iter_mut().zip(contribution) {
                *v += c;
            }
        }
    }
    for node in &mut nodes {
        if node.slot != NO_SLOT {
            node.category = Category::dominant(&breakdowns[node.slot as usize]);
        }
    }
    let sizes: Vec<u64> = nodes.iter().map(|n| n.size).collect();
    for node in &mut nodes {
        node.children
            .sort_unstable_by(|&a, &b| sizes[b as usize].cmp(&sizes[a as usize]));
    }

    let scanned_files = nodes[Tree::ROOT as usize].file_count;
    Ok(ScanResult {
        scanned_files,
        tree: Tree {
            root_path: root,
            nodes,
            breakdowns,
        },
        skipped: skips.samples,
        skipped_count: skips.count,
        elapsed: started.elapsed(),
        cancelled: progress.is_cancelled(),
    })
}

/// Format ukuran memakai satuan desimal (seperti Finder dan Explorer modern).
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// 1234567 -> "1.234.567" (Indonesia) atau "1,234,567" (Inggris).
pub fn format_count(n: u64) -> String {
    let sep = t!("format.thousands_sep");
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    fn write_file(path: &Path, len: usize) {
        let mut f = File::create(path).unwrap();
        f.write_all(&vec![7u8; len]).unwrap();
    }

    fn run(root: &Path) -> ScanResult {
        scan(root, Arc::new(Progress::default())).unwrap()
    }

    fn child_id(tree: &Tree, parent: NodeId, name: &str) -> Option<NodeId> {
        tree.node(parent)
            .children
            .iter()
            .copied()
            .find(|&c| &*tree.node(c).name == name)
    }

    fn child_named<'a>(tree: &'a Tree, parent: NodeId, name: &str) -> Option<&'a Node> {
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

        let res = run(dir.path());
        let tree = &res.tree;
        let root = tree.node(Tree::ROOT);
        assert_eq!(root.file_count, 3);

        let sizes: Vec<u64> = root.children.iter().map(|&c| tree.node(c).size).collect();
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]), "{sizes:?}");
        assert_eq!(&*tree.node(root.children[0]).name, "sub");
        assert!(root.size >= 610_000);
        assert_eq!(res.skipped_count, 0);
    }

    #[cfg(unix)]
    #[test]
    fn hardlinks_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        write_file(&dir.path().join("a.bin"), 300_000);
        fs::hard_link(dir.path().join("a.bin"), dir.path().join("b.bin")).unwrap();

        let res = run(dir.path());
        let a = child_named(&res.tree, Tree::ROOT, "a.bin").unwrap().size;
        let b = child_named(&res.tree, Tree::ROOT, "b.bin").unwrap().size;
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

        let res = run(dir.path());
        let link = child_named(&res.tree, Tree::ROOT, "link_out").unwrap();
        assert_eq!(link.kind, Kind::Symlink);
        assert_eq!(link.size, 0);
        assert!(link.children.is_empty());
        assert!(res.tree.node(Tree::ROOT).size < 1_000_000);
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

        let res = run(dir.path());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        // Kalau test jalan sebagai root, folder tetap terbaca; itu juga oke.
        let is_root = fs::read_dir(&locked).is_ok();
        if !is_root {
            assert!(res.skipped_count >= 1);
            assert!(res.tree.node(Tree::ROOT).incomplete);
            let locked = child_named(&res.tree, Tree::ROOT, "locked").unwrap();
            assert!(locked.incomplete, "skipped: {:?}", res.skipped);
        }
        assert!(child_named(&res.tree, Tree::ROOT, "ok.bin").is_some());
    }

    #[test]
    fn cancel_stops_early() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..50 {
            let sub = dir.path().join(format!("d{i}"));
            fs::create_dir(&sub).unwrap();
            write_file(&sub.join("f"), 10);
        }
        let progress = Arc::new(Progress::default());
        progress.cancel();
        let res = scan(dir.path(), progress.clone()).unwrap();
        assert!(res.cancelled);
        assert!(progress.is_finished());
    }

    #[test]
    fn path_of_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        write_file(&dir.path().join("a/b/c.txt"), 5);
        let res = run(dir.path());
        let tree = &res.tree;
        let a = tree.node(Tree::ROOT).children[0];
        let b = tree.node(a).children[0];
        let c = tree.node(b).children[0];
        assert_eq!(
            tree.path_of(c),
            dir.path().canonicalize().unwrap().join("a/b/c.txt")
        );
        assert_eq!(tree.ancestry(c), vec![Tree::ROOT, a, b, c]);
    }

    #[test]
    fn remove_updates_ancestors_and_order() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/deep")).unwrap();
        fs::create_dir(dir.path().join("b")).unwrap();
        write_file(&dir.path().join("a/deep/huge.bin"), 800_000);
        write_file(&dir.path().join("a/small.bin"), 10_000);
        write_file(&dir.path().join("b/mid.bin"), 300_000);

        let mut res = run(dir.path());
        let tree = &mut res.tree;
        let a_id = child_id(tree, Tree::ROOT, "a").unwrap();
        assert_eq!(
            tree.node(Tree::ROOT).children[0],
            a_id,
            "a terbesar sebelum dihapus"
        );

        let deep = tree.node(a_id).children[0];
        let huge = tree.node(deep).children[0];
        let root_before = tree.node(Tree::ROOT).size;
        let files_before = tree.node(Tree::ROOT).file_count;
        let freed = tree.remove(huge);

        assert!(freed >= 800_000);
        assert_eq!(tree.node(Tree::ROOT).size, root_before - freed);
        assert_eq!(tree.node(Tree::ROOT).file_count, files_before - 1);
        assert!(tree.is_removed(huge));
        assert!(!tree.is_removed(deep));
        // Sekarang b lebih besar dari a, jadi urutannya harus berganti.
        assert_eq!(&*tree.node(tree.node(Tree::ROOT).children[0]).name, "b");
        // Root tidak bisa dihapus.
        assert_eq!(tree.remove(Tree::ROOT), 0);
    }

    #[test]
    fn categories_roll_up_and_follow_removal() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("media")).unwrap();
        write_file(&dir.path().join("media/film.mp4"), 400_000);
        write_file(&dir.path().join("media/foto.jpg"), 100_000);
        write_file(&dir.path().join("catatan.txt"), 5_000);

        let mut res = run(dir.path());
        let tree = &mut res.tree;
        let media = child_id(tree, Tree::ROOT, "media").unwrap();
        assert_eq!(tree.node(media).category, Category::Video);
        let b = tree.breakdown(Tree::ROOT);
        assert!(b[Category::Video as usize] >= 400_000);
        assert!(b[Category::Image as usize] >= 100_000);
        assert!(b[Category::Document as usize] >= 5_000);
        assert_eq!(
            b.iter().sum::<u64>(),
            tree.node(Tree::ROOT).size - dir_overhead(tree)
        );

        let film = child_id(tree, media, "film.mp4").unwrap();
        tree.remove(film);
        assert_eq!(tree.node(media).category, Category::Image);
        assert_eq!(tree.breakdown(Tree::ROOT)[Category::Video as usize], 0);
        assert_eq!(tree.files().count(), 2);
    }

    /// Ukuran blok milik folder itu sendiri (tidak masuk kategori mana pun).
    fn dir_overhead(tree: &Tree) -> u64 {
        (0..tree.nodes.len() as NodeId)
            .filter(|&id| tree.node(id).kind == Kind::Dir)
            .map(|id| {
                let n = tree.node(id);
                n.size - n.children.iter().map(|&c| tree.node(c).size).sum::<u64>()
            })
            .sum()
    }

    #[test]
    fn formatting() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1_500), "1.5 KB");
        assert_eq!(format_size(250_000_000), "250 MB");
        assert_eq!(format_size(12_300_000_000), "12.3 GB");
        use crate::i18n::{Lang, with_lang};
        with_lang(Lang::Id, || assert_eq!(format_count(1234567), "1.234.567"));
        with_lang(Lang::En, || assert_eq!(format_count(1234567), "1,234,567"));
        assert_eq!(format_count(999), "999");
    }
}
