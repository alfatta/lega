//! File categories, derived from file extensions.
//!
//! Categories drive the treemap colors and the legend. Folders take the
//! category that occupies the most space inside them.

/// The kind of content a file holds, guessed from its extension.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Category {
    Video,
    Image,
    Audio,
    Document,
    Archive,
    /// Source code, compiled code and application bundles.
    Code,
    #[default]
    Other,
}

/// Number of [`Category`] variants.
pub const CATEGORY_COUNT: usize = 7;

/// Bytes per category, indexed with `Category as usize`.
pub type Breakdown = [u64; CATEGORY_COUNT];

impl Category {
    /// Every category, in index order (matches `Category as usize`).
    pub const ALL: [Category; CATEGORY_COUNT] = [
        Category::Video,
        Category::Image,
        Category::Audio,
        Category::Document,
        Category::Archive,
        Category::Code,
        Category::Other,
    ];

    /// Classifies a file by the extension of its name (case-insensitive).
    ///
    /// Names without an extension, including dotfiles such as `.zshrc`,
    /// fall back to [`Category::Other`]. Only the last extension counts, so
    /// `backup.tar.gz` is an archive.
    pub fn from_file_name(name: &str) -> Category {
        let Some((_, ext)) = name.rsplit_once('.') else {
            return Category::Other;
        };
        match ext.to_ascii_lowercase().as_str() {
            "mp4" | "mov" | "mkv" | "avi" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "3gp" | "mts" | "m2ts" | "vob" => Category::Video,
            "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "webp" | "tif" | "tiff" | "bmp"
            | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "psd" | "svg" | "ico" | "icns"
            | "avif" => Category::Image,
            "mp3" | "wav" | "aac" | "flac" | "m4a" | "ogg" | "aif" | "aiff" | "wma" | "opus"
            | "caf" | "mid" | "midi" | "alac" | "exs" => Category::Audio,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "rtf" | "md"
            | "pages" | "numbers" | "key" | "odt" | "ods" | "odp" | "csv" | "epub" | "html"
            | "htm" => Category::Document,
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "dmg" | "iso"
            | "pkg" | "msi" | "exe" | "deb" | "rpm" | "appimage" | "apk" | "ipa" | "xip"
            | "img" => Category::Archive,
            "dylib" | "so" | "dll" | "a" | "o" | "rlib" | "rmeta" | "jar" | "class" | "js"
            | "mjs" | "ts" | "tsx" | "py" | "pyc" | "rs" | "go" | "c" | "h" | "cpp" | "hpp"
            | "java" | "swift" | "kt" | "wasm" | "node" | "car" | "nib" | "framework"
            | "bundle" => Category::Code,
            _ => Category::Other,
        }
    }

    /// Returns the category holding the most bytes in `breakdown`, or
    /// [`Category::Other`] when the breakdown is empty.
    pub fn dominant(breakdown: &Breakdown) -> Category {
        let (ix, max) = breakdown
            .iter()
            .enumerate()
            .max_by_key(|&(_, bytes)| *bytes)
            .unwrap_or((Category::Other as usize, &0));
        if *max == 0 {
            Category::Other
        } else {
            Category::ALL[ix]
        }
    }
}

/// A breakdown with all of `bytes` attributed to a single `category`.
pub fn single_category_breakdown(category: Category, bytes: u64) -> Breakdown {
    let mut breakdown = [0; CATEGORY_COUNT];
    breakdown[category as usize] = bytes;
    breakdown
}

/// The non-empty categories of `breakdown`, largest first.
pub fn ranked_categories(breakdown: &Breakdown) -> Vec<(Category, u64)> {
    let mut ranked: Vec<(Category, u64)> = Category::ALL
        .iter()
        .map(|&category| (category, breakdown[category as usize]))
        .filter(|&(_, bytes)| bytes > 0)
        .collect();
    ranked.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_last_extension() {
        assert_eq!(Category::from_file_name("Meeting.MOV"), Category::Video);
        assert_eq!(Category::from_file_name("photo.heic"), Category::Image);
        assert_eq!(
            Category::from_file_name("archive.tar.gz"),
            Category::Archive
        );
        assert_eq!(Category::from_file_name("Makefile"), Category::Other);
        assert_eq!(Category::from_file_name(".zshrc"), Category::Other);
        assert_eq!(Category::from_file_name("lib.dylib"), Category::Code);
    }

    #[test]
    fn dominant_picks_largest() {
        let mut breakdown = [0; CATEGORY_COUNT];
        assert_eq!(Category::dominant(&breakdown), Category::Other);
        breakdown[Category::Video as usize] = 10;
        breakdown[Category::Image as usize] = 30;
        assert_eq!(Category::dominant(&breakdown), Category::Image);
    }

    #[test]
    fn ranking_skips_empty_and_sorts_descending() {
        let mut breakdown = single_category_breakdown(Category::Audio, 5);
        breakdown[Category::Video as usize] = 20;
        assert_eq!(
            ranked_categories(&breakdown),
            vec![(Category::Video, 20), (Category::Audio, 5)]
        );
    }
}
