//! What kind of file something is, from its extension. Shared by the
//! recovery code (which files on a phone are worth copying) and the UI
//! (filters, icons).

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Photos,
    Media,
    Documents,
    Other,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Photos,
        Category::Media,
        Category::Documents,
        Category::Other,
    ];

    pub fn from_ext(ext: &str) -> Self {
        match ext {
            "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "avif" | "webp" | "bmp" | "tif"
            | "tiff" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" => {
                Category::Photos
            }
            "mp4" | "mov" | "m4v" | "avi" | "mkv" | "wmv" | "3gp" | "mts" | "m2ts" | "m4a"
            | "mp3" | "wav" | "aac" | "flac" | "ogg" | "wma" => Category::Media,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
            | "rtf" | "txt" | "md" | "csv" | "pages" | "numbers" | "key" | "epub" => {
                Category::Documents
            }
            _ => Category::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Photos => "Photos",
            Category::Media => "Videos & Audio",
            Category::Documents => "Documents",
            Category::Other => "Other",
        }
    }
}

/// Moving pictures, as opposed to the audio files in the same category.
pub fn is_video(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "mov" | "m4v" | "avi" | "mkv" | "wmv" | "3gp" | "mts" | "m2ts"
    )
}

/// Photos, videos, audio and documents: the files people want back.
pub fn is_personal(ext: &str) -> bool {
    Category::from_ext(ext) != Category::Other
}

/// What to call a file's kind, from its extension: "JPEG", "MOV", "File".
pub fn kind_name(ext: &str) -> String {
    match ext {
        "" => "File".into(),
        "jpg" | "jpeg" => "JPEG".into(),
        "sqlite" | "sqlite3" | "db" => "SQLite".into(),
        other => other.to_uppercase(),
    }
}

/// The extension of a file name, lowercase: "IMG_1.JPG" → "jpg".
pub fn extension_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_come_from_extensions() {
        assert_eq!(kind_name("jpg"), "JPEG");
        assert_eq!(extension_of("IMG_0001.JPG"), "jpg");
    }
}
