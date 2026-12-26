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
