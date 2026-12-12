//! Jenis file berdasarkan ekstensi, untuk pewarnaan dan legenda.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Category {
    Video,
    Image,
    Audio,
    Document,
    Archive,
    Code,
    #[default]
    Other,
}

pub const COUNT: usize = 7;

/// Ukuran per kategori, diindeks dengan `Category as usize`.
pub type Breakdown = [u64; COUNT];

impl Category {
    pub const ALL: [Category; COUNT] = [
        Category::Video,
        Category::Image,
        Category::Audio,
        Category::Document,
        Category::Archive,
        Category::Code,
        Category::Other,
    ];

    pub fn from_name(name: &str) -> Category {
        let Some((_, ext)) = name.rsplit_once('.') else {
            return Category::Other;
        };
        let ext = ext.to_ascii_lowercase();
        match ext.as_str() {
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

    pub fn label(self) -> &'static str {
        match self {
            Category::Video => t!("category.video"),
            Category::Image => t!("category.images"),
            Category::Audio => t!("category.audio"),
            Category::Document => t!("category.documents"),
            Category::Archive => t!("category.archives"),
            Category::Code => t!("category.apps"),
            Category::Other => t!("category.other"),
        }
    }

    /// Hue (0..1) dan saturasi untuk warna kategori.
    pub fn hue_sat(self) -> (f32, f32) {
        match self {
            Category::Video => (0.97, 0.55),
            Category::Image => (0.40, 0.45),
            Category::Audio => (0.78, 0.45),
            Category::Document => (0.58, 0.55),
            Category::Archive => (0.09, 0.65),
            Category::Code => (0.50, 0.40),
            Category::Other => (0.65, 0.08),
        }
    }

    /// Kategori dengan ukuran terbesar.
    pub fn dominant(breakdown: &Breakdown) -> Category {
        let (ix, max) = breakdown
            .iter()
            .enumerate()
            .max_by_key(|&(_, v)| *v)
            .unwrap_or((Category::Other as usize, &0));
        if *max == 0 {
            Category::Other
        } else {
            Category::ALL[ix]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(Category::from_name("Rapat.MOV"), Category::Video);
        assert_eq!(Category::from_name("foto.heic"), Category::Image);
        assert_eq!(Category::from_name("arsip.tar.gz"), Category::Archive);
        assert_eq!(Category::from_name("Makefile"), Category::Other);
        assert_eq!(Category::from_name(".zshrc"), Category::Other);
        assert_eq!(Category::from_name("lib.dylib"), Category::Code);
    }

    #[test]
    fn dominant_picks_largest() {
        let mut b = [0; COUNT];
        assert_eq!(Category::dominant(&b), Category::Other);
        b[Category::Video as usize] = 10;
        b[Category::Image as usize] = 30;
        assert_eq!(Category::dominant(&b), Category::Image);
    }
}
