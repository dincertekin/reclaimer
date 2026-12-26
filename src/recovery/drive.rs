//! Recovering from a drive or a disk image: first by name from the
//! filesystem, then by content from every block.

use std::cell::Cell;
use std::collections::HashSet;
use std::io;
use std::ops::Range;
use std::path::Path;

use super::output::could_not_save;
use super::{FoundFile, Reporter, ScanUpdate, output};
use crate::fs::{self, DeletedFile, Volume};
use crate::media::{Category, extension_of, kind_name};
use crate::scanner::{self, ScanEvent};
use crate::source::{self, BlockSource, Cancellable, FileSource, Piece};

pub(super) fn recover(
    source: FileSource,
    name: &str,
    output_dir: &Path,
    reporter: &Reporter,
) -> io::Result<()> {
    let warned = Cell::new(false);
    let warn_unreadable = || {
        if !warned.replace(true) {
            reporter.send(ScanUpdate::Warning(
                "Parts of this drive can\u{2019}t be read, so the scan may be slow and some \
                 files may be missing or Partial."
                    .into(),
            ));
        }
    };

    // A second handle for saving, as the scan holds the first. Cloning
    // (rather than reopening) means one permission prompt, not two.
    let mut saver = Cancellable {
        inner: source.try_clone()?,
        cancel: reporter.cancel,
        on_unreadable: &warn_unreadable,
    };
    let mut reader = Cancellable {
        inner: source,
        cancel: reporter.cancel,
        on_unreadable: &warn_unreadable,
    };

    let folder = output::create_scan_folder(output_dir, name)?;
    reporter.send(ScanUpdate::Started {
        folder: folder.clone(),
    });
    // The clock starts once permission is granted, so the estimate is honest.
    reporter.send(ScanUpdate::Progress {
        done: 0,
        total: reader.size(),
    });

    reporter.send(ScanUpdate::Stage("Looking for deleted files\u{2026}"));
    let volumes = fs::analyze(&mut reader).unwrap_or_default();
    if let Some(warning) = existing_files_warning(&volumes) {
        reporter.send(ScanUpdate::Warning(warning));
    }
    let named_starts = recover_named(&mut saver, &volumes, &folder, reporter)?;
    if reporter.is_cancelled() {
        return Ok(());
    }

    reporter.send(ScanUpdate::Stage("Searching every block\u{2026}"));
    carve(
        &mut reader,
        &mut saver,
        &volumes,
        &named_starts,
        &folder,
        reporter,
    )
}

/// Carving finds files that still exist as well as lost ones. Where we can't
/// tell them apart, say so.
fn existing_files_warning(volumes: &[Volume]) -> Option<String> {
    let mut names: Vec<&str> = volumes
        .iter()
        .filter(|volume| volume.allocation.is_none())
        .map(|volume| volume.filesystem)
        .collect();
    names.sort_unstable();
    names.dedup();
    (!names.is_empty()).then(|| {
        format!(
            "Reclaimer can\u{2019}t read this drive\u{2019}s {} file system, so some of these \
             files may not be deleted.",
            names.join(" and "),
        )
    })
}

/// Saves the deleted files the filesystem still lists, with their names and
/// folders. Returns where on the source they start, so that carving doesn't
/// report them twice.
fn recover_named(
    saver: &mut dyn BlockSource,
    volumes: &[Volume],
    scan_folder: &Path,
    reporter: &Reporter,
) -> io::Result<HashSet<u64>> {
    let mut starts = HashSet::new();
    for file in volumes.iter().flat_map(|volume| &volume.files) {
        if reporter.is_cancelled() {
            break;
        }
        let Some(found) = save_named(saver, file, scan_folder).map_err(could_not_save)? else {
            continue;
        };
        // A file cut short had a wrong size or position in its record, so
        // carving should still look for the real one there.
        if found.size == file.size {
            starts.extend(file.start());
        }
        reporter.send(ScanUpdate::Found(found));
    }
    Ok(starts)
}

/// Saves one file. `None` when its record points to nothing on the source.
fn save_named(
    saver: &mut dyn BlockSource,
    file: &DeletedFile,
    scan_folder: &Path,
) -> io::Result<Option<FoundFile>> {
    let path = output::destination(scan_folder, &file.folder, &file.name)?;
    let saved = source::save(saver, &file.pieces, &path)?;
    if saved.len == 0 {
        std::fs::remove_file(&path)?; // the empty file just created
        return Ok(None);
    }

    let extension = extension_of(&file.name);
    let looks_right = output::content_matches_name(&path, &extension)?;
    Ok(Some(FoundFile {
        kind: kind_name(&extension),
        category: Category::from_ext(&extension),
        extension,
        places: places(&file.pieces),
        size: saved.len,
        filename: output::file_name(&path),
        path,
        complete: file.intact && saved.complete && looks_right,
        folder: Some(file.folder.clone()),
        modified: file.modified.map(|modified| modified.local()),
        recently_deleted: false,
    }))
}

/// The stretches of the source that hold these pieces.
fn places(pieces: &[Piece]) -> Vec<Range<u64>> {
    pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Disk { offset, len } => Some(*offset..offset.saturating_add(*len)),
            // Never on the disk, or already read from the file system.
            Piece::Zeros(_) | Piece::Bytes(_) => None,
        })
        .collect()
}

/// Searches every block for files the filesystem has forgotten, skipping
/// ones already recovered by name, and space that belongs to files that still
/// exist (those aren't lost).
fn carve(
    reader: &mut dyn BlockSource,
    saver: &mut dyn BlockSource,
    volumes: &[Volume],
    named_starts: &HashSet<u64>,
    scan_folder: &Path,
    reporter: &Reporter,
) -> io::Result<()> {
    let in_use = |offset: u64| {
        volumes
            .iter()
            .filter_map(|volume| volume.allocation.as_ref())
            .any(|allocation| allocation.contains(offset))
    };
    let mut saved = 0_u32;

    scanner::scan(reader, reporter.cancel, |event| {
        let item = match event {
            ScanEvent::Progress { done, total } => {
                reporter.send(ScanUpdate::Progress { done, total });
                return Ok(());
            }
            ScanEvent::Found(item) => item,
        };
        if named_starts.contains(&item.offset) || in_use(item.offset) {
            return Ok(());
        }
        let filename = format!("recovered_{}.{}", saved + 1, item.kind.ext);
        let path = scan_folder.join(&filename);
        // Can't save (disk full, permissions): stop rather than keep
        // reporting files that aren't there.
        let exported = scanner::export(saver, &item, &path).map_err(could_not_save)?;
        saved += 1;
        reporter.send(ScanUpdate::Found(FoundFile {
            kind: item.kind.name.to_string(),
            category: Category::from_ext(item.kind.ext),
            extension: item.kind.ext.to_string(),
            places: places(&[Piece::Disk {
                offset: item.offset,
                len: exported.len,
            }]),
            size: exported.len,
            filename,
            path,
            complete: item.complete && exported.complete,
            folder: None,
            modified: None,
            recently_deleted: false,
        }));
        Ok(())
    })
}
