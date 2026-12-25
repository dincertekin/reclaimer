//! What differs between desktops: the file manager and the default folder.

use std::path::{Path, PathBuf};

/// Default home for recovered files: ~/Documents/Reclaimer.
pub fn default_output_dir() -> PathBuf {
    std::env::home_dir()
        .map(|home| home.join("Documents").join("Reclaimer"))
        .unwrap_or_else(|| PathBuf::from("Recovered"))
}

/// What the platform calls its file manager.
pub const FILE_MANAGER: &str = if cfg!(target_os = "macos") {
    "Finder"
} else if cfg!(windows) {
    "Explorer"
} else {
    "Files"
};

/// Shows a file selected in the file manager.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = open::that(path.parent().unwrap_or(path));
}
