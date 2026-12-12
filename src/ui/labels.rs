//! Localized wording for domain values: categories, errors and the name of
//! the system Trash on each platform.

use crate::domain::category::Category;
use crate::domain::cleanup::{TrashError, TrashFailure};
use crate::domain::scan_report::{ScanError, SkipReason};

/// Display name of a file category.
pub fn category_label(category: Category) -> &'static str {
    match category {
        Category::Video => t!("category.video"),
        Category::Image => t!("category.images"),
        Category::Audio => t!("category.audio"),
        Category::Document => t!("category.documents"),
        Category::Archive => t!("category.archives"),
        Category::Code => t!("category.apps"),
        Category::Other => t!("category.other"),
    }
}

/// Explanation of why a location was skipped during a scan.
pub fn skip_reason_label(reason: &SkipReason) -> String {
    match reason {
        SkipReason::NoPermission => t!("skipped.reason_no_permission").into(),
        SkipReason::Gone => t!("skipped.reason_gone").into(),
        SkipReason::Other(detail) => t!("skipped.reason_other", detail),
    }
}

/// Message shown when a scan could not run.
pub fn scan_error_message(error: &ScanError) -> String {
    let err = match error {
        ScanError::NotAFolder => t!("errors.not_a_folder").to_string(),
        ScanError::Io(io) => io.to_string(),
    };
    t!("scan.failed", err)
}

/// Plain-language message for a failed move to the Trash.
pub fn trash_error_message(error: &TrashError) -> String {
    let trash = trash_name();
    match error {
        TrashError::Gone => t!("errors.trash_gone").into(),
        TrashError::Unreadable(detail) => t!("errors.trash_unreadable", detail),
        TrashError::NoPermission(failure) => {
            let detail = failure_detail(failure);
            t!("errors.trash_no_permission", detail)
        }
        TrashError::Failed(failure) => {
            let detail = failure_detail(failure);
            t!("errors.trash_failed", trash, detail)
        }
    }
}

/// Combines the last error with the earlier one, when a fallback was tried.
fn failure_detail(failure: &TrashFailure) -> String {
    match &failure.earlier {
        Some(first) => {
            let err = &failure.error;
            t!("errors.trash_earlier", err, first)
        }
        None => failure.error.clone(),
    }
}

/// What the system Trash is called on this platform.
pub fn trash_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Trash"
    } else if cfg!(target_os = "windows") {
        "Recycle Bin"
    } else {
        t!("trash.name_generic")
    }
}

/// Label of the "show in file manager" button on this platform.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        t!("trash.reveal_finder")
    } else if cfg!(target_os = "windows") {
        t!("trash.reveal_explorer")
    } else {
        t!("trash.reveal_other")
    }
}

/// "Move to Trash", using this platform's name for the Trash.
pub fn move_to_trash_label() -> String {
    let trash = trash_name();
    t!("trash.move_to", trash)
}
