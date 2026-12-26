//! A whole recovery, from a chosen source to files saved in a folder. This
//! ties the reading modules (`fs`, `scanner`, `phone`) together and reports
//! what happens as it goes. It knows nothing about the interface, which runs
//! it on a background thread.

mod backup;
mod drive;
mod output;
mod phone;

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use crate::fs::Timestamp;
use crate::media::Category;
use crate::phone::Phone;
use crate::phone::iphone::Backup;
use crate::source::FileSource;
use crate::source::drives::{self, Drive};

/// What we scan: an image file, a whole drive, an iPhone backup, or a
/// phone on a cable.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Image(PathBuf),
    Drive(Drive),
    Backup(Backup),
    Phone(Phone),
}

impl Source {
    pub fn name(&self) -> String {
        match self {
            Source::Image(path) => output::file_name(path),
            Source::Drive(drive) => drive.name.clone(),
            Source::Backup(backup) => backup.device.clone(),
            Source::Phone(phone) => phone.name.clone(),
        }
    }
}

/// A file recovered and saved during a scan.
#[derive(Clone, Debug)]
pub struct FoundFile {
    /// "JPEG", "MP4", ...
    pub kind: String,
    /// Lowercase, without the dot.
    pub extension: String,
    /// Where its content is on the source: one stretch, or several when it was
    /// in pieces. Read from the source, so it may point past the end. Empty
    /// for phones and backups, which give files rather than a disk to read,
    /// and for tiny files kept inside the file system's own records.
    pub places: Vec<Range<u64>>,
    pub size: u64,
    pub filename: String,
    /// Where the recovered copy was saved.
    pub path: PathBuf,
    pub category: Category,
    /// False when the file may be damaged: truncated, fragmented, or partly
    /// overwritten since it was deleted.
    pub complete: bool,
    /// Where it was before deletion, when the filesystem remembers.
    pub folder: Option<String>,
    pub modified: Option<Timestamp>,
    /// In the iPhone's Recently Deleted album when it was backed up.
    pub recently_deleted: bool,
}

/// News from a running scan.
pub enum ScanUpdate {
    /// The scan opened its source and created its output folder.
    Started {
        folder: PathBuf,
    },
    Progress {
        done: u64,
        total: u64,
    },
    Found(FoundFile),
    /// What the scan is doing, in words.
    Stage(&'static str),
    /// Something the user should know about the results.
    Warning(String),
    Done,
    Error(String),
}

/// How a scan talks to whoever started it.
pub struct Reporter<'a> {
    pub updates: &'a Sender<ScanUpdate>,
    /// Called after each update, so the receiver knows to look.
    pub notify: &'a dyn Fn(),
    /// Set by the receiver to stop the scan.
    pub cancel: &'a AtomicBool,
}

impl Reporter<'_> {
    pub fn send(&self, update: ScanUpdate) {
        // The receiver hangs up when a scan is cancelled. That's not an
        // error: `cancel` stops the scan soon after.
        let _ = self.updates.send(update);
        (self.notify)();
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Recovers everything it can from `source` into a new folder inside
/// `output_dir`. Returns early, without error, when cancelled.
pub fn run(source: &Source, output_dir: &Path, reporter: &Reporter) -> io::Result<()> {
    match recover(source, output_dir, reporter) {
        // Stopping makes a read in progress fail.
        Err(error) if error.kind() == io::ErrorKind::Interrupted && reporter.is_cancelled() => {
            Ok(())
        }
        outcome => outcome,
    }
}

fn recover(source: &Source, output_dir: &Path, reporter: &Reporter) -> io::Result<()> {
    match source {
        Source::Image(path) => drive::recover(
            FileSource::image(path)?,
            &source.name(),
            output_dir,
            reporter,
        ),
        Source::Drive(drive) => {
            // Writing to the drive being recovered could overwrite the very
            // files we are after. Check before touching the disk at all.
            if drive.holds(output_dir) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "{} is on {}. Choose a folder on another drive \u{2014} saving there \
                         could overwrite the files you want back.",
                        output_dir.display(),
                        drive.name,
                    ),
                ));
            }
            drive::recover(drives::open(drive)?, &drive.name, output_dir, reporter)
        }
        Source::Backup(backup) => backup::recover(backup, output_dir, reporter),
        Source::Phone(device) => phone::recover(device, output_dir, reporter),
    }
}

#[cfg(test)]
mod tests;
