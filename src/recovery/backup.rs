//! Recovering from an iPhone backup: its photos and attachments, then the
//! deleted messages still in its Messages and WhatsApp databases.

use std::io;
use std::path::Path;

use super::output::could_not_save;
use super::{FoundFile, Reporter, ScanUpdate, output};
use crate::media::{Category, extension_of, kind_name};
use crate::phone::cannot_save;
use crate::phone::iphone::{Backup, Manifest};
use crate::phone::messages::{self, Message};

pub(super) fn recover(backup: &Backup, output_dir: &Path, reporter: &Reporter) -> io::Result<()> {
    reporter.send(ScanUpdate::Stage(if backup.encrypted {
        "Unlocking the backup\u{2026}"
    } else {
        "Reading the backup\u{2026}"
    }));
    let manifest = Manifest::open(backup)?;
    let files = manifest.files();

    let folder = output::create_scan_folder(output_dir, &backup.device)?;
    reporter.send(ScanUpdate::Started {
        folder: folder.clone(),
    });
    let total = files.iter().map(|file| file.size).sum::<u64>().max(1);
    let mut done = 0;

    for file in &files {
        if reporter.is_cancelled() {
            return Ok(());
        }
        let path = output::destination(&folder, &file.folder, &file.name)?;
        // An interrupted backup can lack some files: skip those, keep going.
        let whole = match file.save(&path) {
            Ok(whole) => whole,
            Err(error) if cannot_save(&error) => return Err(could_not_save(error)),
            Err(_) => continue,
        };
        let extension = extension_of(&file.name);
        reporter.send(ScanUpdate::Found(FoundFile {
            kind: kind_name(&extension),
            category: Category::from_ext(&extension),
            places: Vec::new(),
            size: file.size,
            filename: output::file_name(&path),
            complete: whole && output::content_matches_name(&path, &extension)?,
            path,
            extension,
            folder: Some(file.folder.clone()),
            modified: file.modified.map(|modified| modified.local()),
            recently_deleted: file.recently_deleted,
        }));
        done += file.size;
        reporter.send(ScanUpdate::Progress { done, total });
    }

    reporter.send(ScanUpdate::Stage("Looking for deleted messages\u{2026}"));
    recover_messages(backup, &manifest, &folder, reporter)
}

/// Writes the deleted messages of each app, if there are any, to a text file.
fn recover_messages(
    backup: &Backup,
    manifest: &Manifest,
    scan_folder: &Path,
    reporter: &Reporter,
) -> io::Result<()> {
    // A damaged database shouldn't cost what was already saved.
    let imessages = manifest.deleted_messages().unwrap_or_default();
    save_messages("Messages", &imessages, backup, scan_folder, reporter)?;
    let whatsapp = manifest.deleted_whatsapp_messages().unwrap_or_default();
    save_messages("WhatsApp", &whatsapp, backup, scan_folder, reporter)
}

fn save_messages(
    app: &str,
    messages: &[Message],
    backup: &Backup,
    scan_folder: &Path,
    reporter: &Reporter,
) -> io::Result<()> {
    if messages.is_empty() || reporter.is_cancelled() {
        return Ok(());
    }
    let folder = format!("/{app}");
    let path = output::destination(scan_folder, &folder, "Deleted Messages.txt")?;
    let text = messages::document(&backup.device, app, messages);
    std::fs::write(&path, &text).map_err(could_not_save)?;
    reporter.send(ScanUpdate::Found(FoundFile {
        kind: kind_name("txt"),
        category: Category::Documents,
        extension: "txt".into(),
        places: Vec::new(),
        size: text.len() as u64,
        filename: output::file_name(&path),
        path,
        complete: true,
        folder: Some(folder),
        modified: None,
        recently_deleted: false,
    }));
    Ok(())
}
