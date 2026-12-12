//! Moves files and folders to the system Trash: the Trash on macOS, the
//! Recycle Bin on Windows, and the freedesktop trash on Linux.
//! Nothing is ever deleted permanently.

use std::io;
use std::path::Path;

use crate::domain::cleanup::{TrashError, TrashFailure};

/// Moves `path` to the system Trash.
///
/// Fails with [`TrashError::Gone`] if the item no longer exists, so callers
/// can still drop it from their view.
pub fn move_to_trash(path: &Path) -> Result<(), TrashError> {
    if let Err(err) = path.symlink_metadata() {
        return Err(if err.kind() == io::ErrorKind::NotFound {
            TrashError::Gone
        } else {
            TrashError::Unreadable(err.to_string())
        });
    }
    trash_with_platform(path)
}

/// macOS: go through Finder first so "Put Back" works, and fall back to
/// NSFileManager when Finder is unavailable or not permitted.
#[cfg(target_os = "macos")]
fn trash_with_platform(path: &Path) -> Result<(), TrashError> {
    use trash::TrashContext;
    use trash::macos::{DeleteMethod, TrashContextExtMacos};

    // Finder lets the user restore the item with "Put Back". macOS asks once
    // for permission to control Finder.
    let finder_err = match TrashContext::default().delete(path) {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };
    if path.symlink_metadata().is_err() {
        // Finder reported a failure, but the item did move.
        return Ok(());
    }

    // Finder permission denied or Finder misbehaving: use NSFileManager. The
    // item still lands in the Trash, but can only be restored manually.
    let mut fallback = TrashContext::default();
    fallback.set_delete_method(DeleteMethod::NsFileManager);
    fallback
        .delete(path)
        .map_err(|err| classify_failure(err, Some(finder_err)))
}

#[cfg(not(target_os = "macos"))]
fn trash_with_platform(path: &Path) -> Result<(), TrashError> {
    trash::delete(path).map_err(|err| classify_failure(err, None))
}

/// Turns errors from the `trash` crate into a domain [`TrashError`],
/// recognising permission problems by their message.
fn classify_failure(err: trash::Error, earlier: Option<trash::Error>) -> TrashError {
    let failure = TrashFailure {
        error: err.to_string(),
        earlier: earlier.map(|e| e.to_string()),
    };
    let mentions_permission = |text: &str| {
        text.to_lowercase().contains("permission") || text.contains("not permitted")
    };
    let denied = mentions_permission(&failure.error)
        || failure.earlier.as_deref().is_some_and(mentions_permission);
    if denied {
        TrashError::NoPermission(failure)
    } else {
        TrashError::Failed(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_path_is_reported_not_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let err = move_to_trash(&dir.path().join("does-not-exist.bin")).unwrap_err();
        assert!(matches!(err, TrashError::Gone), "{err:?}");
    }

    /// Really moves a file into the user's Trash, so it does not run by default.
    /// Run it with: cargo test real_trash -- --ignored
    #[test]
    #[ignore]
    fn real_trash_moves_file_out_and_into_trash() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("lega-test-{}.txt", std::process::id());
        let path = dir.path().join(&name);
        std::fs::write(&path, b"lega trash test").unwrap();

        move_to_trash(&path).unwrap();
        assert!(!path.exists(), "file is still at its original location");

        #[cfg(target_os = "macos")]
        {
            let trash = std::env::home_dir().unwrap().join(".Trash");
            let found = std::fs::read_dir(&trash).unwrap().flatten().find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&name[..name.len() - 4])
            });
            let found = found.expect("file not found in ~/.Trash");
            // Clean our own test file out of the Trash.
            std::fs::remove_file(found.path()).unwrap();
        }
    }
}
