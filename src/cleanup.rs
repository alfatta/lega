//! Memindahkan file/folder ke Trash (macOS), Recycle Bin (Windows), atau
//! trash freedesktop (Linux). Tidak pernah menghapus permanen.

use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum TrashError {
    /// Item sudah tidak ada di disk.
    Gone,
    Unreadable(String),
    NoPermission(String),
    Failed(String),
}

impl TrashError {
    /// Pesan yang bisa dibaca orang awam, dalam bahasa yang aktif.
    pub fn message(&self) -> String {
        let trash = crate::app::trash_name();
        match self {
            TrashError::Gone => {
                t!("errors.trash_gone").into()
            }
            TrashError::Unreadable(detail) => t!("errors.trash_unreadable", detail),
            TrashError::NoPermission(detail) => t!("errors.trash_no_permission", detail),
            TrashError::Failed(detail) => t!("errors.trash_failed", trash, detail),
        }
    }
}

/// Pindahkan `path` ke Trash.
pub fn move_to_trash(path: &Path) -> Result<(), TrashError> {
    if let Err(err) = path.symlink_metadata() {
        return Err(if err.kind() == io::ErrorKind::NotFound {
            TrashError::Gone
        } else {
            TrashError::Unreadable(err.to_string())
        });
    }
    trash_platform(path)
}

#[cfg(target_os = "macos")]
fn trash_platform(path: &Path) -> Result<(), TrashError> {
    use trash::TrashContext;
    use trash::macos::{DeleteMethod, TrashContextExtMacos};

    // Lewat Finder dulu: file bisa dikembalikan dengan menu "Put Back".
    // macOS akan meminta izin "mengontrol Finder" sekali di awal.
    let finder = TrashContext::default();
    let finder_err = match finder.delete(path) {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };
    if path.symlink_metadata().is_err() {
        // Finder melapor gagal tapi item sudah pindah.
        return Ok(());
    }

    // Izin Finder ditolak atau Finder bermasalah: pakai NSFileManager.
    // Item tetap masuk Trash dan bisa dikembalikan secara manual.
    let mut fallback = TrashContext::default();
    fallback.set_delete_method(DeleteMethod::NsFileManager);
    fallback
        .delete(path)
        .map_err(|err| friendly(err, Some(finder_err)))
}

#[cfg(not(target_os = "macos"))]
fn trash_platform(path: &Path) -> Result<(), TrashError> {
    trash::delete(path).map_err(|err| friendly(err, None))
}

fn friendly(err: trash::Error, earlier: Option<trash::Error>) -> TrashError {
    let detail = match earlier {
        Some(first) => t!("errors.trash_earlier", err, first),
        None => err.to_string(),
    };
    if detail.to_lowercase().contains("permission") || detail.contains("not permitted") {
        TrashError::NoPermission(detail)
    } else {
        TrashError::Failed(detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_path_is_reported_not_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let err = move_to_trash(&dir.path().join("tidak-ada.bin")).unwrap_err();
        assert!(matches!(err, TrashError::Gone), "{err:?}");
    }

    /// Benar-benar memindahkan file ke Trash milik pengguna, jadi tidak jalan otomatis.
    /// Jalankan dengan: cargo test real_trash -- --ignored
    #[test]
    #[ignore]
    fn real_trash_moves_file_out_and_into_trash() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("lega-test-{}.txt", std::process::id());
        let path = dir.path().join(&name);
        std::fs::write(&path, b"lega trash test").unwrap();

        move_to_trash(&path).unwrap();
        assert!(!path.exists(), "file masih ada di lokasi asal");

        #[cfg(target_os = "macos")]
        {
            let trash = std::env::home_dir().unwrap().join(".Trash");
            let found = std::fs::read_dir(&trash)
                .unwrap()
                .flatten()
                .find(|e| e.file_name().to_string_lossy().starts_with(&name[..name.len() - 4]));
            let found = found.expect("file tidak ditemukan di ~/.Trash");
            // Bersihkan file uji kita sendiri dari Trash.
            std::fs::remove_file(found.path()).unwrap();
        }
    }
}
