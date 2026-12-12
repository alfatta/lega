//! Progress reporting and cancellation for background jobs.
//!
//! A background worker updates these structures with atomics while the UI
//! polls them a few times per second. Cancellation is cooperative: the UI
//! raises a flag and the worker checks it between units of work.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Cancellation and completion flags shared by a job and its observers.
#[derive(Debug, Default)]
pub struct JobControl {
    cancelled: AtomicBool,
    finished: AtomicBool,
}

impl JobControl {
    /// Asks the job to stop as soon as possible.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Whether cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Whether the job has returned (successfully, with an error, or after
    /// being cancelled).
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Returns a guard that marks the job finished when dropped, so the flag
    /// is raised on every exit path of the worker, including early returns.
    pub fn finish_guard(&self) -> FinishGuard<'_> {
        FinishGuard(self)
    }
}

/// Marks its [`JobControl`] as finished when dropped.
pub struct FinishGuard<'a>(&'a JobControl);

impl Drop for FinishGuard<'_> {
    fn drop(&mut self) {
        self.0.finished.store(true, Ordering::Release);
    }
}

/// Live counters of a folder scan.
#[derive(Debug, Default)]
pub struct ScanProgress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub skipped: AtomicU64,
    /// Folder most recently entered, shown to reassure the user.
    current_dir: Mutex<PathBuf>,
    job: JobControl,
}

impl ScanProgress {
    /// Cancellation and completion state of the scan.
    pub fn job(&self) -> &JobControl {
        &self.job
    }

    /// The folder the scanner entered most recently.
    pub fn current_dir(&self) -> PathBuf {
        self.current_dir
            .lock()
            .map(|path| path.clone())
            .unwrap_or_default()
    }

    /// Records the folder the scanner just entered.
    pub fn set_current_dir(&self, path: &Path) {
        if let Ok(mut current) = self.current_dir.lock() {
            current.clear();
            current.push(path);
        }
    }
}

/// Live counters of a duplicate search, measured in bytes hashed.
#[derive(Debug, Default)]
pub struct DuplicateProgress {
    pub done_bytes: AtomicU64,
    /// Estimated total; refined once it is known which files need a full read.
    pub total_bytes: AtomicU64,
    job: JobControl,
}

impl DuplicateProgress {
    /// Cancellation and completion state of the search.
    pub fn job(&self) -> &JobControl {
        &self.job
    }

    /// Completed share of the work, from 0.0 to 1.0.
    pub fn fraction(&self) -> f32 {
        let total = self.total_bytes.load(Ordering::Relaxed);
        if total == 0 {
            return 0.;
        }
        (self.done_bytes.load(Ordering::Relaxed) as f64 / total as f64).min(1.) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_guard_marks_job_finished_on_drop() {
        let job = JobControl::default();
        {
            let _guard = job.finish_guard();
            assert!(!job.is_finished());
        }
        assert!(job.is_finished());
    }

    #[test]
    fn duplicate_fraction_is_clamped() {
        let progress = DuplicateProgress::default();
        assert_eq!(progress.fraction(), 0.);
        progress.total_bytes.store(10, Ordering::Relaxed);
        progress.done_bytes.store(20, Ordering::Relaxed);
        assert_eq!(progress.fraction(), 1.);
    }
}
