//! Formatting of numbers, sizes, ages and paths for display.

use std::path::Path;
use std::time::SystemTime;

use crate::domain::file_tree::FileTree;

/// Formats a byte count with decimal units, like Finder and modern Explorer:
/// `512 B`, `1.5 KB`, `250 MB`, `12.3 GB`.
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

/// Formats an integer with the active language's thousands separator:
/// `1.234.567` in Indonesian, `1,234,567` in English.
pub fn format_count(n: u64) -> String {
    let separator = t!("format.thousands_sep");
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(separator);
        }
        out.push(ch);
    }
    out
}

/// "1 file" or "12 files", in the active language.
pub fn files_text(n: u64) -> String {
    if n == 1 {
        t!("common.files_one").into()
    } else {
        let count = format_count(n);
        t!("common.files", count)
    }
}

/// `part` as a percentage of `whole`; an empty `whole` counts as one byte
/// so the result is always finite.
pub fn percent_of(part: u64, whole: u64) -> f64 {
    part as f64 * 100. / whole.max(1) as f64
}

/// A human description of how long ago `time` was, e.g. "3 months ago".
pub fn age_text(time: SystemTime) -> String {
    let Ok(age) = SystemTime::now().duration_since(time) else {
        return t!("age.just_now").into();
    };
    let days = age.as_secs() / 86_400;
    let (months, years) = (days / 30, days / 365);
    match days {
        0 => t!("age.today").into(),
        1 => t!("age.yesterday").into(),
        2..=30 => t!("age.days", days),
        31..=59 => t!("age.one_month").into(),
        60..=364 => t!("age.months", months),
        365..=729 => t!("age.one_year").into(),
        _ => t!("age.years", years),
    }
}

/// The name shown for the scanned root: its folder name, or the full path
/// for filesystem roots such as `/`.
pub fn root_label(tree: &FileTree) -> String {
    let root = tree.root_path();
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

/// `path` relative to the scanned root and prefixed with the root's label
/// (e.g. `Downloads/video/clip.mp4`), or the full path if it lies outside.
pub fn path_from_root_label(tree: &FileTree, path: &Path) -> String {
    path.strip_prefix(tree.root_path())
        .map(|relative| format!("{}/{}", root_label(tree), relative.display()))
        .unwrap_or_else(|_| path.display().to_string())
}

/// `path` relative to `base`, or the full path if it lies outside `base`.
pub fn path_relative_to(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::i18n::{Language, with_language};

    #[test]
    fn sizes_and_counts() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1_500), "1.5 KB");
        assert_eq!(format_size(250_000_000), "250 MB");
        assert_eq!(format_size(12_300_000_000), "12.3 GB");
        with_language(Language::Indonesian, || {
            assert_eq!(format_count(1234567), "1.234.567")
        });
        with_language(Language::English, || {
            assert_eq!(format_count(1234567), "1,234,567")
        });
        assert_eq!(format_count(999), "999");
    }

    #[test]
    fn percentages_never_divide_by_zero() {
        assert_eq!(percent_of(1, 4), 25.);
        assert_eq!(percent_of(0, 0), 0.);
    }

    #[test]
    fn ages() {
        let now = SystemTime::now();
        let days = |d: u64| now - Duration::from_secs(86_400 * d + 60);

        with_language(Language::English, || {
            assert_eq!(age_text(now), "today");
            assert_eq!(age_text(days(1)), "yesterday");
            assert_eq!(age_text(days(10)), "10 days ago");
            assert_eq!(age_text(days(40)), "1 month ago");
            assert_eq!(age_text(days(95)), "3 months ago");
            assert_eq!(age_text(days(400)), "1 year ago");
            assert_eq!(age_text(days(800)), "2 years ago");
        });

        with_language(Language::Indonesian, || {
            assert_eq!(age_text(now), "hari ini");
            assert_eq!(age_text(days(1)), "kemarin");
            assert_eq!(age_text(days(10)), "10 hari lalu");
            assert_eq!(age_text(days(95)), "3 bulan lalu");
            assert_eq!(age_text(days(800)), "2 tahun lalu");
        });
    }
}
