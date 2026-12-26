//! Whole recoveries from damaged disk images: whatever is wrong with the
//! source, the scan must finish and keep what it can.

use std::sync::mpsc;

use super::*;
use crate::source::{self, Cancellable, Piece};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Recovers `image` in a temporary folder and returns what was found.
fn recover(test: &str, image: &[u8]) -> io::Result<Vec<FoundFile>> {
    let folder = std::env::temp_dir().join(format!("reclaimer-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("disk.img");
    std::fs::write(&path, image).unwrap();

    let (tx, rx) = mpsc::channel();
    let reporter = Reporter {
        updates: &tx,
        notify: &|| {},
        cancel: &AtomicBool::new(false),
    };
    let outcome = run(&Source::Image(path), &folder, &reporter);
    let found = rx.try_iter().filter_map(|update| match update {
        ScanUpdate::Found(file) => Some(file),
        _ => None,
    });
    let found = found.collect();
    std::fs::remove_dir_all(&folder).unwrap();
    outcome.map(|()| found)
}

/// Sizes of the two photos every fixture holds.
const PHOTOS: [u64; 2] = [94_978, 42_355];

fn assert_both_photos_intact(found: &[FoundFile]) {
    for size in PHOTOS {
        assert!(
            found.iter().any(|file| file.size == size && file.complete),
            "no intact photo of {size} bytes in {found:#?}"
        );
    }
}

#[test]
fn a_deleted_file_with_an_impossible_size_does_not_end_the_scan() {
    let mut image = fixture("fat16.img");
    let entry = image
        .windows(11)
        .position(|name| name == b"\xE5MG_0001JPG")
        .unwrap();
    image[entry + 28..entry + 32].copy_from_slice(&0x7FFF_FFFF_u32.to_le_bytes());

    let found = recover("fat-size", &image).unwrap();
    assert_both_photos_intact(&found);
    let named = found.iter().find(|file| file.folder.is_some()).unwrap();
    assert!(!named.complete);
}

#[test]
fn an_exfat_file_larger_than_its_volume_is_left_to_carving() {
    let good = fixture("exfat.img");
    let stream = (0..good.len())
        .step_by(32)
        .find(|&at| good[at] == 0x40 && good[at + 24..at + 32] == PHOTOS[0].to_le_bytes())
        .unwrap();
    // With and without the flag that says the file is in one piece.
    for flags in [0x03, 0x01] {
        let mut image = good.clone();
        image[stream + 1] = flags;
        image[stream + 24..stream + 32].copy_from_slice(&(1_u64 << 60).to_le_bytes());
        assert_both_photos_intact(&recover("exfat-size", &image).unwrap());
    }
}

#[test]
fn stopping_leaves_no_half_saved_file() {
    let folder = std::env::temp_dir().join(format!("reclaimer-stop-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let image = folder.join("disk.img");
    std::fs::write(&image, fixture("photos.img")).unwrap();
    let cancel = AtomicBool::new(false);
    let mut source = Cancellable {
        inner: FileSource::image(&image).unwrap(),
        cancel: &cancel,
        on_unreadable: &|| {},
    };
    let piece = [Piece::Disk {
        offset: 1024,
        len: PHOTOS[0],
    }];
    let path = folder.join("photo.jpg");

    cancel.store(true, Ordering::Relaxed);
    let error = source::save(&mut source, &piece, &path).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(!path.exists());

    // A whole scan that is stopped ends without an error.
    let (tx, _rx) = mpsc::channel();
    let reporter = Reporter {
        updates: &tx,
        notify: &|| {},
        cancel: &cancel,
    };
    run(&Source::Image(image), &folder, &reporter).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A folder opens like a file, but every read from it fails: a stand-in for a
/// drive's bad blocks.
#[cfg(unix)]
#[test]
fn unreadable_blocks_are_noticed_one_at_a_time() {
    use crate::source::BlockSource;

    let unreadable = std::cell::Cell::new(0);
    let folder = std::fs::File::open(std::env::temp_dir()).unwrap();
    let mut source = Cancellable {
        inner: FileSource::device(folder, 1 << 20, 512),
        cancel: &AtomicBool::new(false),
        on_unreadable: &|| unreadable.set(unreadable.get() + 1),
    };
    assert!(source.read_at(0, &mut [0; 4096]).is_err());
    assert_eq!(unreadable.get(), 0, "smaller reads may still work");
    assert!(source.read_at(0, &mut [0; 512]).is_err());
    assert_eq!(unreadable.get(), 1);
}

/// Needs a nearly full disk, with less than 40 KB free:
/// `RECLAIMER_FULL_DISK=/Volumes/FULL cargo test full_disk -- --ignored`
#[test]
#[ignore = "needs a nearly full disk"]
fn a_full_disk_ends_a_backup_scan_with_an_error() {
    let Some(disk) = std::env::var_os("RECLAIMER_FULL_DISK").map(PathBuf::from) else {
        return;
    };
    let backups = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/iphone-backups");
    for mut backup in crate::phone::iphone::find_backups(&[backups.into()]).unwrap() {
        backup.password = crate::phone::iphone::Password("test".into());
        let (tx, rx) = mpsc::channel();
        let reporter = Reporter {
            updates: &tx,
            notify: &|| {},
            cancel: &AtomicBool::new(false),
        };
        let error = run(&Source::Backup(backup), &disk, &reporter).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert!(error.to_string().contains("no room left"), "{error}");
        // What was reported is there, and nothing half-written is.
        let mut reported = Vec::new();
        let mut folder = None;
        for update in rx.try_iter() {
            match update {
                ScanUpdate::Found(file) => reported.push(file.path),
                ScanUpdate::Started { folder: started } => folder = Some(started),
                _ => {}
            }
        }
        let folder = folder.unwrap();
        let mut saved = Vec::new();
        let mut folders = vec![folder.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if !output::file_name(&path).starts_with("._") {
                    // macOS adds the "._" files on FAT disks by itself.
                    saved.push(path);
                }
            }
        }
        reported.sort();
        saved.sort();
        assert_eq!(reported, saved);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

/// Damages a volume at random and recovers it. Nothing may panic, and since
/// the output folder is fine, nothing may end the scan with an error either.
fn fuzz(test: &str, good: &[u8], hot: usize) {
    let mut rng = crate::fuzz::Rng::new(0x9E37_79B9_7F4A_7C15);
    for round in 0..crate::fuzz::rounds(10) {
        let mut image = good.to_vec();
        rng.damage(&mut image, hot);
        if let Err(error) = recover(test, &image) {
            panic!("round {round}: {error}");
        }
    }
}

#[test]
fn damaged_fat12_scans_never_panic() {
    fuzz("fuzz-fat12", &fixture("fat12.img"), 128 << 10);
}

#[test]
fn damaged_fat16_scans_never_panic() {
    fuzz("fuzz-fat16", &fixture("fat16.img"), 128 << 10);
}

#[test]
fn damaged_exfat_scans_never_panic() {
    fuzz("fuzz-exfat", &fixture("exfat.img"), 128 << 10);
}

#[test]
fn damaged_ntfs_scans_never_panic() {
    let image = crate::fs::tests::ntfs_image();
    fuzz("fuzz-ntfs", &image, (1 << 20) + (80 << 10)); // up to the MFT
}
