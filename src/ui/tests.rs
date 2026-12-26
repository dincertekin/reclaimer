//! Drives the real app headlessly: choose → scan → browse.
//! Set RECLAIMER_SHOTS=<dir> to also save a screenshot of each step.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::view::{Filter, Sort, SortKey};
use super::{Phase, ReclaimerApp};
use crate::fs::Timestamp;
use crate::media::Category;
use crate::phone::iphone::{self, Backup};
use crate::recovery::{FoundFile, Source};

fn step_until(harness: &mut Harness<'_, ReclaimerApp>, done: impl Fn(&ReclaimerApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(harness.state()) {
        let app = harness.state();
        assert!(
            Instant::now() < deadline,
            "timed out: phase {:?}, error {:?}, found {}, progress {:?}",
            app.phase,
            app.error,
            app.found.len(),
            app.progress
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    harness.run_steps(3);
}

fn shot(harness: &mut Harness<'_, ReclaimerApp>, name: &str) {
    if let Some(dir) = std::env::var_os("RECLAIMER_SHOTS") {
        let image = harness.render().expect("render");
        image
            .save(PathBuf::from(dir).join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn scan_an_image_and_browse_the_results() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = std::env::temp_dir().join(format!("reclaimer-ui-{}", std::process::id()));

    let mut harness = Harness::builder()
        // 1× scale: at 2× kittest clicks in physical pixels and misses.
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, Some(root.join("testdata/photos.img"))));
    harness.state_mut().output_dir = output.clone();
    step_until(&mut harness, |app| app.drives_listed.is_some());
    shot(&mut harness, "1-choose");

    harness.get_by_label("Scan").click();
    step_until(&mut harness, |app| app.phase == Phase::Done);
    assert_eq!(harness.state().found.len(), 2);
    assert!(
        harness
            .state()
            .found
            .iter()
            .all(|f| f.complete && f.path.exists())
    );
    step_until(&mut harness, |app| app.thumbnails.idle());
    shot(&mut harness, "2-results");

    harness.get_by_label("recovered_1.jpg").click();
    harness.run_steps(2);
    assert_eq!(harness.state().selected, Some(0));
    step_until(&mut harness, |app| app.thumbnails.idle());
    shot(&mut harness, "3-inspector");

    std::fs::remove_dir_all(output).unwrap();
}

/// Video thumbnails come from the system, so this needs one that has them.
#[cfg(target_os = "macos")]
#[test]
fn videos_have_a_play_button() {
    use super::view::ViewMode;
    let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata");
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, None));
    let file = |name: &str, category| FoundFile {
        kind: crate::media::kind_name(&crate::media::extension_of(name)),
        extension: crate::media::extension_of(name),
        places: Vec::new(),
        size: 1000,
        filename: name.into(),
        path: testdata.join(name),
        category,
        complete: true,
        folder: None,
        modified: None,
        recently_deleted: false,
    };
    let app = harness.state_mut();
    app.found = vec![
        file("video.mov", Category::Media),
        file("photo.heic", Category::Photos),
    ];
    app.phase = Phase::Done;
    app.view_mode = ViewMode::List;
    app.selected = Some(0);
    harness.run_steps(2);
    step_until(&mut harness, |app| app.thumbnails.idle());
    shot(&mut harness, "video-list");
    assert!(harness.query_by_label("Play video").is_some());

    harness.state_mut().view_mode = ViewMode::Grid;
    harness.state_mut().selected = Some(1);
    harness.run_steps(2);
    step_until(&mut harness, |app| app.thumbnails.idle());
    shot(&mut harness, "video-grid");
    assert!(harness.query_by_label("Play video").is_none(), "a photo");
}

#[test]
fn a_scan_that_failed_is_not_called_complete() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = std::env::temp_dir().join(format!("reclaimer-failed-{}", std::process::id()));
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, Some(root.join("testdata/photos.img"))));
    harness.state_mut().output_dir = output.clone();
    let ctx = harness.ctx.clone();
    harness.state_mut().start_scan(ctx);
    step_until(&mut harness, |app| app.phase == Phase::Done);
    assert!(harness.query_by_label("Scan complete").is_some());

    let app = harness.state_mut();
    app.error = Some("There\u{2019}s no room left.".into());
    app.warnings = vec!["First warning.".into(), "Second warning.".into()];
    app.progress = (40, 100);
    harness.run_steps(2);
    shot(&mut harness, "failed-scan");
    assert!(harness.query_by_label("Scan complete").is_none());
    for text in [
        "Scan not finished",
        "There\u{2019}s no room left.",
        "First warning.",
        "Second warning.",
    ] {
        assert!(harness.query_by_label(text).is_some(), "{text}");
    }
    std::fs::remove_dir_all(output).unwrap();
}

/// In debug builds egui outlines a widget in red for one frame when its id
/// changes but its place doesn't, which shows as a flash.
fn assert_no_red_outline(harness: &Harness<'_, ReclaimerApp>, when: &str) {
    for clipped in &harness.output().shapes {
        if let egui::Shape::Rect(rect) = &clipped.shape {
            assert_ne!(
                rect.stroke.color,
                egui::Color32::RED,
                "{when}: red outline at {:?}",
                rect.rect
            );
        }
    }
}

#[test]
fn scrolling_does_not_flash() {
    use super::view::ViewMode;
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, None));
    let app = harness.state_mut();
    app.found = (0..200)
        .map(|i| FoundFile {
            kind: "ZIP".into(),
            extension: "zip".into(),
            places: Vec::new(),
            size: i,
            filename: format!("file {i}.zip"),
            path: PathBuf::new(),
            category: Category::Other,
            complete: true,
            folder: None,
            modified: None,
            recently_deleted: false,
        })
        .collect();
    app.phase = Phase::Done;
    app.view_mode = ViewMode::List;
    harness.run_steps(3);
    assert!(harness.query_by_label("file 0.zip").is_some());

    harness.event(egui::Event::PointerMoved(egui::pos2(600.0, 400.0)));
    // Two rows of 40 points per frame. After a few frames of easing in, each
    // row lands exactly where another one was.
    for _ in 0..20 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -80.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        assert_no_red_outline(&harness, "scrolling");
    }
    assert!(harness.query_by_label("file 0.zip").is_none(), "scrolled");
}

#[test]
fn switching_screens_does_not_flash() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = std::env::temp_dir().join(format!("reclaimer-flash-{}", std::process::id()));
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, Some(root.join("testdata/photos.img"))));
    harness.state_mut().output_dir = output.clone();
    // Off in the app, because of scrolling, but right about this.
    #[cfg(debug_assertions)]
    harness
        .ctx
        .all_styles_mut(|style| style.debug.warn_if_rect_changes_id = true);
    step_until(&mut harness, |app| app.drives_listed.is_some());

    for _ in 0..2 {
        let ctx = harness.ctx.clone();
        harness.state_mut().start_scan(ctx);
        for _ in 0..3 {
            harness.step();
            assert_no_red_outline(&harness, "starting a scan");
        }
        step_until(&mut harness, |app| app.phase == Phase::Done);
        harness.state_mut().new_scan();
        for _ in 0..3 {
            harness.step();
            assert_no_red_outline(&harness, "going back");
        }
    }

    std::fs::remove_dir_all(output).unwrap();
}

#[test]
fn welcome_until_a_source_is_chosen() {
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, None));
    step_until(&mut harness, |app| app.drives_listed.is_some());
    harness.state_mut().source = None;
    harness.run_steps(3);
    shot(&mut harness, "0-welcome");
    assert!(harness.query_by_label("Where were your files?").is_some());
    assert!(
        harness.query_by_label("Scan").is_none(),
        "nothing to scan yet"
    );
}

/// Regenerates the README screenshots at Retina scale (1080×720 points):
/// `RECLAIMER_README_SHOTS=.github/assets cargo test readme_screenshots -- --ignored`
#[test]
#[ignore = "remakes the README screenshots"]
fn readme_screenshots() {
    use crate::phone::{Phone, PhoneKind, PhoneStatus};
    use crate::scanner::samples;
    use crate::source::drives::Drive;
    let Some(dir) = std::env::var_os("RECLAIMER_README_SHOTS").map(PathBuf::from) else {
        return;
    };
    let temp = std::env::temp_dir().join(format!("reclaimer-readme-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let harness = || {
        Harness::builder()
            .with_size(vec2(1080.0, 720.0))
            .with_pixels_per_point(2.0)
    };

    // 1. Choose: demo devices, the SD card selected.
    let mut choose = harness().build_eframe(|cc| ReclaimerApp::new(cc, None));
    step_until(&mut choose, |app| app.drives_listed.is_some());
    let card = Drive {
        path: "/dev/rdisk4".into(),
        name: "SD Card".into(),
        model: "SD Card Reader".into(),
        size: 64_000_000_000,
        removable: true,
        encrypted: false,
        mount_points: Vec::new(),
    };
    let app = choose.state_mut();
    app.drives = vec![card.clone()];
    app.backups.clear();
    app.backups_locked = false;
    app.phones = vec![
        Phone {
            kind: PhoneKind::IPhone,
            id: "demo-iphone".into(),
            name: "My iPhone".into(),
            status: PhoneStatus::Ready,
        },
        Phone {
            kind: PhoneKind::Android,
            id: "demo-android".into(),
            name: "Pixel 9".into(),
            status: PhoneStatus::Ready,
        },
    ];
    app.source = Some(Source::Drive(card));
    app.drives_listed = Some(std::time::Instant::now()); // keep the demo devices on screen
    save_both(&mut choose, &dir, "screenshot-choose");

    // 2. Results: the exFAT fixture (two deleted photos, found by name) plus
    // a few files only carving can find.
    let mut image =
        std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/exfat.img")).unwrap();
    for file in [
        samples::pdf(),
        samples::mp4(),
        samples::zip(),
        samples::sqlite(),
    ] {
        image.resize(image.len().next_multiple_of(512) + 4096, 0);
        image.extend(file);
    }
    let image_path = temp.join("demo.img");
    std::fs::write(&image_path, image).unwrap();
    let mut results = harness().build_eframe(|cc| ReclaimerApp::new(cc, Some(image_path)));
    results.state_mut().output_dir = temp.join("out");
    let ctx = results.ctx.clone();
    results.state_mut().start_scan(ctx);
    step_until(&mut results, |app| app.phase == Phase::Done);
    let home = std::env::home_dir().unwrap();
    results.state_mut().scan_folder =
        Some(home.join("Documents").join("Reclaimer").join("demo.img")); // as a user would see it
    results.state_mut().selected = Some(0);
    step_until(&mut results, |app| app.thumbnails.idle());
    save_both(&mut results, &dir, "screenshot-results");

    std::fs::remove_dir_all(temp).unwrap();
}

/// Saves `name.png` in light and `name-dark.png` in dark, as the app looks
/// with each system appearance.
fn save_both(harness: &mut Harness<'_, ReclaimerApp>, dir: &std::path::Path, name: &str) {
    for (theme, suffix) in [(egui::Theme::Light, ""), (egui::Theme::Dark, "-dark")] {
        harness.ctx.set_theme(theme);
        harness.run_steps(3);
        harness
            .render()
            .unwrap()
            .save(dir.join(format!("{name}{suffix}.png")))
            .unwrap();
    }
}

/// Runs a full scan of a fixture through the app; returns the files found
/// and the folder they were saved in.
fn scan_fixture(name: &str) -> (Vec<FoundFile>, PathBuf, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = std::env::temp_dir().join(format!("reclaimer-fs-{}-{name}", std::process::id()));
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, Some(root.join("testdata").join(name))));
    harness.state_mut().output_dir = output.clone();
    let ctx = harness.ctx.clone();
    harness.state_mut().start_scan(ctx);
    step_until(&mut harness, |app| app.phase == Phase::Done);
    let app = harness.state();
    assert_eq!(app.error, None);
    (app.found.clone(), app.scan_folder.clone().unwrap(), output)
}

#[test]
fn filesystem_scan_keeps_names_and_folders() {
    let (found, folder, output) = scan_fixture("exfat.img");
    let names: Vec<_> = found
        .iter()
        .map(|f| (f.folder.clone(), f.filename.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            (Some("/DCIM".into()), "IMG_0001.JPG"),
            (Some("/Holiday Photos".into()), "Puppy and kitten.jpg"),
        ],
        "carving must not add the same photos again"
    );
    assert!(folder.join("DCIM/IMG_0001.JPG").exists());
    assert!(folder.join("Holiday Photos/Puppy and kitten.jpg").exists());
    assert!(found.iter().all(|f| f.complete && f.modified.is_some()));
    std::fs::remove_dir_all(output).unwrap();
}

#[test]
fn carving_finds_what_the_filesystem_forgot() {
    // On this FAT12 card the second photo's folder was overwritten, so only
    // carving can find it — and it must not re-find the first photo.
    let (found, folder, output) = scan_fixture("fat12.img");
    let names: Vec<_> = found
        .iter()
        .map(|f| (f.folder.is_some(), f.filename.as_str(), f.size))
        .collect();
    assert_eq!(
        names,
        [
            (true, "_MG_0001.JPG", 94_978),
            (false, "recovered_1.jpg", 42_355)
        ]
    );
    assert!(folder.join("DCIM/_MG_0001.JPG").exists() && folder.join("recovered_1.jpg").exists());
    std::fs::remove_dir_all(output).unwrap();
}

fn fixture_backup(encrypted: bool) -> Backup {
    let folder = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/iphone-backups"
    ));
    iphone::find_backups(&[folder])
        .unwrap()
        .into_iter()
        .find(|b| b.encrypted == encrypted)
        .unwrap()
}

fn scan_backup(backup: Backup) -> Harness<'static, ReclaimerApp> {
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, None));
    let output = std::env::temp_dir().join(format!(
        "reclaimer-backup-{}-{}",
        std::process::id(),
        backup.encrypted
    ));
    harness.state_mut().output_dir = output;
    harness.state_mut().source = Some(Source::Backup(backup));
    let ctx = harness.ctx.clone();
    harness.state_mut().start_scan(ctx);
    step_until(&mut harness, |app| app.phase != Phase::Scanning);
    harness
}

#[test]
fn iphone_backup_recovers_camera_roll_and_attachments() {
    let mut harness = scan_backup(fixture_backup(false));
    let app = harness.state();
    assert_eq!(app.error, None);
    let mut found: Vec<_> = app
        .found
        .iter()
        .map(|f| {
            (
                f.folder.clone().unwrap(),
                f.filename.clone(),
                f.recently_deleted,
                f.complete,
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            (
                "/Camera Roll/100APPLE".into(),
                "IMG_0001.JPG".into(),
                false,
                true
            ),
            (
                "/Camera Roll/100APPLE".into(),
                "IMG_0002.JPG".into(),
                true,
                true
            ),
            (
                "/Messages".into(),
                "Deleted Messages.txt".into(),
                false,
                true
            ),
            ("/Messages".into(), "Menu.pdf".into(), false, true),
            ("/WhatsApp".into(), "9f8e2d1c.jpg".into(), false, true),
            (
                "/WhatsApp".into(),
                "Deleted Messages.txt".into(),
                false,
                true
            ),
        ]
    );
    let folder = app.scan_folder.clone().unwrap();
    assert!(folder.join("Camera Roll/100APPLE/IMG_0002.JPG").exists());
    let messages = std::fs::read_to_string(folder.join("Messages/Deleted Messages.txt")).unwrap();
    assert!(messages.contains("The door code is 4512"));
    assert!(folder.join("WhatsApp/9f8e2d1c.jpg").exists());

    harness.state_mut().filter = Filter::RecentlyDeleted;
    let visible = harness.state().visible_files();
    assert_eq!(visible.len(), 1);
    assert_eq!(harness.state().found[visible[0]].filename, "IMG_0002.JPG");
    std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
}

#[test]
fn encrypted_backup_asks_for_its_password() {
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, None));
    let output = std::env::temp_dir().join(format!("reclaimer-locked-{}", std::process::id()));
    harness.state_mut().output_dir = output.clone();
    harness
        .state_mut()
        .set_source(Source::Backup(fixture_backup(true)));
    harness.run_steps(3);

    let enter = |harness: &mut Harness<'_, ReclaimerApp>, password: &str| {
        let field = harness.get_by_role(egui::accesskit::Role::PasswordInput);
        field.focus();
        harness.run_steps(2);
        harness
            .get_by_role(egui::accesskit::Role::PasswordInput)
            .type_text(password);
        harness.run_steps(2);
    };

    // Without a password there's nothing to do yet.
    harness.get_by_label("Scan").click();
    harness.run_steps(2);
    assert_eq!(harness.state().phase, Phase::Choose);

    enter(&mut harness, "wrong");
    harness.get_by_label("Scan").click();
    harness.run_steps(1);
    step_until(&mut harness, |app| app.error.is_some());
    harness.run_steps(2);
    shot(&mut harness, "5-password");
    assert_eq!(harness.state().phase, Phase::Choose);
    let error = harness.state().error.clone().unwrap();
    assert!(error.contains("password doesn\u{2019}t open"), "{error}");

    // Return starts the scan too.
    harness.state_mut().password.clear();
    enter(&mut harness, "test");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    step_until(&mut harness, |app| app.phase == Phase::Done);
    let app = harness.state();
    assert_eq!(app.error, None);
    assert_eq!(app.password, "", "not kept once it has worked");
    let mut names: Vec<_> = app.found.iter().map(|f| f.filename.as_str()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "Deleted Messages.txt",
            "Deleted Messages.txt",
            "IMG_0002.JPG",
            "Menu.pdf"
        ]
    );
    assert!(app.found.iter().all(|f| f.complete));
    std::fs::remove_dir_all(output).unwrap();
}

#[test]
fn results_sort_by_date_name_kind_and_size() {
    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, None));
    let file = |name: &str, kind: &str, size: u64, day: Option<u8>| FoundFile {
        kind: kind.into(),
        extension: name.rsplit('.').next().unwrap().into(),
        places: Vec::new(),
        size,
        filename: name.into(),
        path: PathBuf::new(),
        category: Category::Photos,
        complete: true,
        folder: None,
        modified: day.map(|day| Timestamp {
            year: 2026,
            month: 11,
            day,
            hour: 0,
            minute: 0,
        }),
        recently_deleted: false,
    };
    harness.state_mut().found = vec![
        file("IMG_10.jpg", "JPEG", 300, Some(2)),
        file("IMG_2.jpg", "JPEG", 100, Some(5)),
        file("clip.mov", "MOV", 900, None), // found by content: no date
        file("a.pdf", "PDF", 50, Some(1)),
    ];
    let order = |h: &mut Harness<'_, ReclaimerApp>, sort: Sort| {
        h.state_mut().sort = sort;
        let app = h.state();
        app.visible_files()
            .iter()
            .map(|&i| app.found[i].filename.clone())
            .collect::<Vec<_>>()
    };

    assert_eq!(
        order(&mut harness, Sort::default()),
        ["IMG_2.jpg", "IMG_10.jpg", "a.pdf", "clip.mov"],
        "newest first, undated last"
    );
    assert_eq!(
        order(
            &mut harness,
            Sort {
                key: SortKey::Date,
                descending: false
            }
        ),
        ["a.pdf", "IMG_10.jpg", "IMG_2.jpg", "clip.mov"],
        "undated stay last"
    );
    assert_eq!(
        order(&mut harness, Sort::by(SortKey::Name)),
        ["a.pdf", "clip.mov", "IMG_2.jpg", "IMG_10.jpg"],
        "natural order"
    );
    assert_eq!(
        order(&mut harness, Sort::by(SortKey::Kind)),
        ["IMG_2.jpg", "IMG_10.jpg", "clip.mov", "a.pdf"]
    );
    assert_eq!(
        order(&mut harness, Sort::by(SortKey::Size)),
        ["clip.mov", "IMG_10.jpg", "IMG_2.jpg", "a.pdf"],
        "largest first"
    );
}

/// On a filesystem we can't read, carving also finds files that still exist.
/// The results have to say so.
#[test]
fn a_drive_we_cannot_fully_read_gets_a_warning() {
    let folder = std::env::temp_dir().join(format!("reclaimer-apfs-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut image = vec![0u8; 1 << 17];
    image[32..36].copy_from_slice(b"NXSB"); // the start of an APFS container
    image.extend(
        std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/photos.img")).unwrap(),
    );
    let path = folder.join("mac.img");
    std::fs::write(&path, image).unwrap();

    let mut harness = Harness::builder()
        .with_size(vec2(1080.0, 720.0))
        .build_eframe(|cc| ReclaimerApp::new(cc, Some(path)));
    harness.state_mut().output_dir = folder.clone();
    let ctx = harness.ctx.clone();
    harness.state_mut().start_scan(ctx);
    step_until(&mut harness, |app| app.phase == Phase::Done);
    harness.run_steps(2);
    shot(&mut harness, "4-warning");

    assert_eq!(harness.state().found.len(), 2);
    assert!(
        harness
            .query_by_label_contains("APFS file system, so some of these files may not be deleted")
            .is_some()
    );
    std::fs::remove_dir_all(folder).unwrap();
}
