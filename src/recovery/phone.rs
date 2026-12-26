//! Recovering from a phone on a cable: copies what it hands over.

use std::io;
use std::path::{Path, PathBuf};

use super::{FoundFile, Reporter, ScanUpdate, output};
use crate::media::{Category, extension_of, kind_name};
use crate::phone::{self, Phone, PhoneFile, Sink};

pub(super) fn recover(device: &Phone, output_dir: &Path, reporter: &Reporter) -> io::Result<()> {
    let folder = output::create_scan_folder(output_dir, &device.name)?;
    reporter.send(ScanUpdate::Started {
        folder: folder.clone(),
    });
    phone::recover(
        device,
        &mut FolderSink {
            folder,
            reporter,
            total: 1,
            done: 0,
        },
    )
    .map_err(|error| {
        if phone::cannot_save(&error) {
            output::could_not_save(error)
        } else {
            error // already explained
        }
    })
}

/// Saves phone files under the scan folder, mirroring where they lived.
struct FolderSink<'a> {
    folder: PathBuf,
    reporter: &'a Reporter<'a>,
    total: u64,
    done: u64,
}

impl Sink for FolderSink<'_> {
    fn stage(&mut self, text: &'static str) {
        self.reporter.send(ScanUpdate::Stage(text));
    }

    fn listed(&mut self, bytes: u64) {
        self.total = bytes.max(1);
    }

    fn destination(&mut self, file: &PhoneFile) -> io::Result<PathBuf> {
        output::destination(&self.folder, &file.folder, &file.name)
    }

    fn saved(&mut self, file: &PhoneFile, path: PathBuf) -> bool {
        let extension = extension_of(&file.name);
        self.reporter.send(ScanUpdate::Found(FoundFile {
            kind: kind_name(&extension),
            category: Category::from_ext(&extension),
            places: Vec::new(),
            size: file.size,
            filename: output::file_name(&path),
            complete: output::content_matches_name(&path, &extension).unwrap_or(true),
            path,
            extension,
            folder: Some(file.folder.clone()),
            modified: file.modified.map(|modified| modified.local()),
            recently_deleted: file.recently_deleted,
        }));
        self.done += file.size;
        self.reporter.send(ScanUpdate::Progress {
            done: self.done,
            total: self.total,
        });
        !self.reporter.is_cancelled()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn phone_files_land_in_their_folders() {
        let folder = std::env::temp_dir().join(format!("reclaimer-phone-{}", std::process::id()));
        let (tx, rx) = mpsc::channel();
        let reporter = Reporter {
            updates: &tx,
            notify: &|| {},
            cancel: &AtomicBool::new(false),
        };
        let mut sink = FolderSink {
            folder: folder.clone(),
            reporter: &reporter,
            total: 1,
            done: 0,
        };

        let image =
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/photos.img")).unwrap();
        let photo = &image[1024..1024 + 94_978];
        let file = |name: &str, folder: &str, bytes: &[u8], recently_deleted| PhoneFile {
            name: name.into(),
            folder: folder.into(),
            size: bytes.len() as u64,
            modified: None,
            recently_deleted,
        };
        let not_a_pdf = b"%PD".as_slice();
        let files = [
            (
                file("IMG_0001.JPG", "/Camera Roll/100APPLE", photo, false),
                photo,
            ),
            (
                file("IMG_0001.JPG", "/Camera Roll/100APPLE", photo, true),
                photo,
            ),
            (
                file(
                    "a:b.pdf",
                    "/Internal shared storage/Download",
                    not_a_pdf,
                    false,
                ),
                not_a_pdf,
            ),
        ];
        sink.listed(files.iter().map(|(file, _)| file.size).sum());
        for (file, bytes) in &files {
            let path = sink.destination(file).unwrap();
            std::fs::write(&path, bytes).unwrap();
            assert!(sink.saved(file, path));
        }

        let summary: Vec<_> = rx
            .try_iter()
            .filter_map(|update| match update {
                ScanUpdate::Found(file) => Some(file),
                _ => None,
            })
            .map(|file| {
                let path = file.path.strip_prefix(&folder).unwrap().to_path_buf();
                (path, file.recently_deleted, file.complete)
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    PathBuf::from("Camera Roll/100APPLE/IMG_0001.JPG"),
                    false,
                    true
                ),
                // Same name: kept apart.
                (
                    PathBuf::from("Camera Roll/100APPLE/IMG_0001 2.JPG"),
                    true,
                    true
                ),
                // Unsafe name cleaned; not a real PDF.
                (
                    PathBuf::from("Internal shared storage/Download/a_b.pdf"),
                    false,
                    false
                ),
            ]
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
