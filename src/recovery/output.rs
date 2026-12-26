//! Where recovered files are saved: folders and names that are safe on every
//! system and never overwrite anything.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::scanner;

/// Creates a new folder for a scan: `base/name`, or `base/name 2`,
/// `base/name 3`, ... the way Finder names copies, so a new scan never
/// overwrites an earlier one.
pub(super) fn create_scan_folder(base: &Path, name: &str) -> io::Result<PathBuf> {
    let name = name.replace(['/', '\\', ':'], "-");
    let folder = first_free(|n| match n {
        1 => base.join(&name),
        _ => base.join(format!("{name} {n}")),
    });
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// Picks a path for the file `name`, recreating the folder it was in inside
/// the scan folder: `<scan>/DCIM/IMG_0001.JPG`.
pub(super) fn destination(scan_folder: &Path, folder: &str, name: &str) -> io::Result<PathBuf> {
    let dir = folder
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(scan_folder.to_path_buf(), |dir, part| {
            dir.join(safe_name(part))
        });
    std::fs::create_dir_all(&dir)?;
    Ok(unique_file(&dir, &safe_name(name)))
}

/// Explains an error from saving a file.
pub(super) fn could_not_save(error: io::Error) -> io::Error {
    let message = match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            "There\u{2019}s no room left to save files. Free up some space or choose another \
             folder, then scan again."
                .into()
        }
        _ => format!("Could not save recovered file: {error}"),
    };
    io::Error::new(error.kind(), message)
}

/// A path's last component, as text.
pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A "photo.jpg" that no longer starts like a JPEG was overwritten.
pub(super) fn content_matches_name(path: &Path, extension: &str) -> io::Result<bool> {
    let mut header = [0; 32];
    let n = File::open(path)?.read(&mut header)?;
    Ok(scanner::looks_like(extension, &header[..n]) != Some(false))
}

/// A name safe to use as one path component on every OS.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_end_matches(['.', ' ']).trim_start();
    if trimmed.is_empty() || trimmed == ".." {
        "_".into()
    } else {
        trimmed.into()
    }
}

/// `dir/name.ext`, or `dir/name 2.ext`, ... if that is taken.
fn unique_file(dir: &Path, name: &str) -> PathBuf {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    first_free(|n| match n {
        1 => dir.join(name),
        _ => dir.join(format!("{stem} {n}{extension}")),
    })
}

/// The first of `candidate(1)`, `candidate(2)`, ... that doesn't exist yet.
fn first_free(candidate: impl Fn(u32) -> PathBuf) -> PathBuf {
    (1..)
        .map(candidate)
        .find(|path| !path.exists())
        .expect("unbounded range always yields a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_on_every_system() {
        assert_eq!(safe_name("a/b:c?. "), "a_b_c_");
        assert_eq!(safe_name(".."), "_");
    }
}
