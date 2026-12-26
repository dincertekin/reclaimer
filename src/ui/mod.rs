//! Two screens, one thing at a time:
//!   Choose  — pick a drive or disk image, press Scan.
//!   Results — watch files appear while scanning, then browse them.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;

mod choose;
mod desktop;
mod drive_map;
mod format;
mod icons;
#[cfg(target_os = "macos")]
mod menu;
mod results;
mod scan;
#[cfg(test)]
mod tests;
mod theme;
mod thumbnails;
mod view;

use crate::phone::iphone::{self, Backup};
use crate::phone::{self as phones, Phone};
use crate::source::drives::{self, Drive};

use crate::recovery::{FoundFile, ScanUpdate, Source};
use desktop::default_output_dir;
use drive_map::DriveMap;
use thumbnails::Thumbnails;
use view::{Filter, Sort, ViewMode};

const OUTPUT_DIR_KEY: &str = "output_dir";
const SORT_KEY: &str = "sort";
const VIEW_KEY: &str = "view";
/// Drives are re-listed this often while choosing, so a card plugged in
/// shows up by itself.
const DRIVE_REFRESH: Duration = Duration::from_secs(3);

/// Where the app is in its one job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Choose,
    Scanning,
    Done,
}

/// What the background listing found: drives, phones on a cable, and
/// iPhone backups.
struct Listing {
    drives: io::Result<Vec<Drive>>,
    phones: Vec<Phone>,
    backups: io::Result<Vec<Backup>>,
}

/// What a cached results view was computed from.
#[derive(PartialEq)]
struct ViewKey {
    scan: u64,
    files: usize,
    filter: Filter,
    search: String,
    sort: Sort,
}

pub struct ReclaimerApp {
    // Choosing
    source: Option<Source>,
    drives: Vec<Drive>,
    phones: Vec<Phone>,
    backups: Vec<Backup>,
    /// macOS hides iPhone backups until the app has Full Disk Access.
    backups_locked: bool,
    drives_rx: Option<mpsc::Receiver<Listing>>,
    drives_listed: Option<Instant>,
    output_dir: PathBuf,
    /// For the chosen backup, if it's encrypted. Never saved.
    password: String,
    error: Option<String>,

    // Scanning
    phase: Phase,
    found: Vec<FoundFile>,
    progress: (u64, u64), // bytes done, total
    stage: &'static str,
    started: Instant,
    stopped: bool,
    /// What the user should know about the results.
    warnings: Vec<String>,
    /// Counts scans, so a new scan's results never reuse the last one's view.
    scan_number: u64,
    scan_folder: Option<PathBuf>,
    scan_rx: Option<mpsc::Receiver<ScanUpdate>>,
    scan_cancel: Option<Arc<AtomicBool>>,

    // Browsing results
    filter: Filter,
    search: String,
    sort: Sort,
    view_mode: ViewMode,
    /// The last filtered-and-sorted list, reused until something changes.
    view: std::cell::RefCell<Option<(ViewKey, Vec<usize>)>>,
    selected: Option<usize>,
    map: DriveMap,
    thumbnails: Thumbnails,

    // Native dialogs run on their own threads so the window stays live.
    image_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    folder_rx: Option<mpsc::Receiver<Option<PathBuf>>>,

    #[cfg(target_os = "macos")]
    menu: Option<menu::Menu>,
}

impl ReclaimerApp {
    /// `image`: a disk image to start with, e.g. from the command line.
    pub fn new(cc: &eframe::CreationContext<'_>, image: Option<PathBuf>) -> Self {
        theme::install(&cc.egui_ctx);
        let output_dir = cc
            .storage
            .and_then(|s| eframe::get_value(s, OUTPUT_DIR_KEY))
            .unwrap_or_else(default_output_dir);
        Self {
            source: image.map(Source::Image),
            drives: Vec::new(),
            phones: Vec::new(),
            backups: Vec::new(),
            backups_locked: false,
            drives_rx: None,
            drives_listed: None,
            output_dir,
            password: String::new(),
            error: None,
            phase: Phase::Choose,
            found: Vec::new(),
            progress: (0, 0),
            stage: "",
            started: Instant::now(),
            stopped: false,
            warnings: Vec::new(),
            scan_number: 0,
            scan_folder: None,
            scan_rx: None,
            scan_cancel: None,
            filter: Filter::All,
            search: String::new(),
            sort: cc
                .storage
                .and_then(|s| eframe::get_value::<String>(s, SORT_KEY))
                .and_then(|s| Sort::from_setting(&s))
                .unwrap_or_default(),
            view_mode: cc
                .storage
                .and_then(|s| eframe::get_value::<String>(s, VIEW_KEY))
                .and_then(|s| ViewMode::from_setting(&s))
                .unwrap_or(ViewMode::List),
            view: Default::default(),
            selected: None,
            map: DriveMap::default(),
            thumbnails: Thumbnails::new(&cc.egui_ctx),
            image_rx: None,
            folder_rx: None,
            #[cfg(target_os = "macos")]
            menu: None,
        }
    }

    /// Puts Reclaimer's own menus in the menu bar. Tests don't have one.
    #[cfg(target_os = "macos")]
    pub fn with_menu_bar(mut self, ctx: &egui::Context) -> Self {
        self.menu = menu::install(ctx);
        self
    }

    // ── Actions ────────────────────────────────────────────────────────────

    fn choose_image(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.image_rx = Some(rx);
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title("Choose a Disk Image")
                .add_filter("Disk Images", &["img", "dd", "raw", "iso", "bin", "dmg"])
                .add_filter("All Files", &["*"])
                .pick_file();
            let _ = tx.send(path);
        });
    }

    fn choose_output_folder(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.folder_rx = Some(rx);
        let start = self.output_dir.clone();
        std::thread::spawn(move || {
            let folder = rfd::FileDialog::new()
                .set_title("Save Recovered Files To")
                .set_directory(start)
                .pick_folder();
            let _ = tx.send(folder);
        });
    }

    /// Listing drives shells out to the OS, so it runs off the UI thread.
    /// iPhone backups are listed alongside.
    fn list_drives(&mut self, ctx: &egui::Context) {
        if self.drives_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.drives_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let backups = iphone::find_backups(&iphone::backup_folders());
            let _ = tx.send(Listing {
                drives: drives::list(),
                phones: phones::connected(),
                backups,
            });
            ctx.request_repaint();
        });
    }

    fn set_source(&mut self, source: Source) {
        self.source = Some(source);
        self.password.clear();
        self.error = None;
    }

    fn open_file(&self, index: usize) {
        if let Some(file) = self.found.get(index) {
            let _ = open::that(&file.path);
        }
    }

    // ── Queries ────────────────────────────────────────────────────────────

    fn count(&self, filter: Filter) -> usize {
        self.found.iter().filter(|f| filter.includes(f)).count()
    }

    /// Indices of the files that pass the filter and search, in sort order.
    /// Computed once and reused until the files or the choices change.
    fn visible_files(&self) -> Vec<usize> {
        let key = ViewKey {
            scan: self.scan_number,
            files: self.found.len(),
            filter: self.filter,
            search: self.search.clone(),
            sort: self.sort,
        };
        if let Some((cached, ids)) = self.view.borrow().as_ref()
            && *cached == key
        {
            return ids.clone();
        }
        let query = self.search.trim().to_lowercase();
        let mut ids: Vec<usize> = self
            .found
            .iter()
            .enumerate()
            .filter(|(_, f)| self.filter.includes(f))
            .filter(|(_, f)| {
                query.is_empty()
                    || f.filename.to_lowercase().contains(&query)
                    || f.kind.to_lowercase().contains(&query)
                    || f.folder
                        .as_ref()
                        .is_some_and(|d| d.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        // Ties keep the order files were found in.
        ids.sort_by(|&a, &b| {
            self.sort
                .compare(&self.found[a], &self.found[b])
                .then(a.cmp(&b))
        });
        *self.view.borrow_mut() = Some((key, ids.clone()));
        ids
    }

    // ── Background results ─────────────────────────────────────────────────

    /// Takes in whatever the background threads have sent since last frame.
    fn poll(&mut self, ctx: &egui::Context) {
        self.thumbnails.poll(ctx);
        #[cfg(target_os = "macos")]
        self.poll_menu(ctx);
        if self.phase == Phase::Choose {
            self.poll_dropped_file(ctx);
            self.refresh_drives(ctx);
        }
        self.poll_dialogs();
        self.poll_listing();
        self.poll_scan();
        if self.phase == Phase::Scanning {
            // Keeps the time estimate moving between updates.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn poll_dropped_file(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        if let Some(path) = dropped {
            self.set_source(Source::Image(path));
        }
    }

    fn refresh_drives(&mut self, ctx: &egui::Context) {
        let stale = self
            .drives_listed
            .is_none_or(|t| t.elapsed() >= DRIVE_REFRESH);
        if stale {
            self.list_drives(ctx);
        }
        ctx.request_repaint_after(DRIVE_REFRESH);
    }

    fn poll_dialogs(&mut self) {
        if let Some(rx) = &self.image_rx
            && let Ok(choice) = rx.try_recv()
        {
            self.image_rx = None;
            if let Some(path) = choice {
                self.set_source(Source::Image(path));
            }
        }

        if let Some(rx) = &self.folder_rx
            && let Ok(choice) = rx.try_recv()
        {
            self.folder_rx = None;
            if let Some(folder) = choice {
                self.output_dir = folder;
                self.error = None;
            }
        }
    }

    fn poll_listing(&mut self) {
        let Some(Ok(listing)) = self.drives_rx.as_ref().map(mpsc::Receiver::try_recv) else {
            return;
        };
        self.drives_rx = None;
        self.drives_listed = Some(Instant::now());

        // A failed listing keeps the last good one: images still work.
        if let Ok(drives) = listing.drives {
            // Keep the chosen drive in sync; forget it if it was unplugged.
            if let Some(Source::Drive(chosen)) = &self.source {
                let current = drives.iter().find(|d| d.path == chosen.path).cloned();
                self.source = current.map(Source::Drive);
            }
            self.drives = drives;
        }

        // Same for a phone that was unplugged.
        if let Some(Source::Phone(chosen)) = &self.source {
            let current = listing.phones.iter().find(|p| p.id == chosen.id).cloned();
            self.source = current.map(Source::Phone);
        }
        // A phone that shows up is almost certainly what the user came for:
        // choose it if nothing else is chosen.
        if self.source.is_none() {
            let is_new = |phone: &&Phone| !self.phones.iter().any(|old| old.id == phone.id);
            self.source = listing
                .phones
                .iter()
                .find(is_new)
                .cloned()
                .map(Source::Phone);
        }
        self.phones = listing.phones;

        match listing.backups {
            Ok(backups) => {
                self.backups = backups;
                self.backups_locked = false;
            }
            Err(e) => self.backups_locked = e.kind() == io::ErrorKind::PermissionDenied,
        }
    }

    fn poll_scan(&mut self) {
        let updates: Vec<ScanUpdate> = match &self.scan_rx {
            Some(rx) => rx.try_iter().collect(),
            None => return,
        };
        for update in updates {
            match update {
                ScanUpdate::Started { folder } => {
                    self.scan_folder = Some(folder);
                    self.password.clear(); // it worked: no need to keep it
                }
                ScanUpdate::Progress { done, total } => self.progress = (done, total),
                ScanUpdate::Found(file) => self.found.push(file),
                ScanUpdate::Stage(stage) => self.stage = stage,
                ScanUpdate::Warning(warning) => self.warnings.push(warning),
                ScanUpdate::Done => {
                    self.phase = Phase::Done;
                    self.thumbnails.retry_failed();
                    self.scan_rx = None;
                    self.scan_cancel = None;
                }
                ScanUpdate::Error(message) => {
                    self.scan_rx = None;
                    self.scan_cancel = None;
                    self.error = Some(message);
                    // Nothing to show? Go back so the problem can be fixed.
                    self.phase = if self.found.is_empty() {
                        Phase::Choose
                    } else {
                        Phase::Done
                    };
                }
            }
        }
    }
}

impl eframe::App for ReclaimerApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, OUTPUT_DIR_KEY, &self.output_dir);
        eframe::set_value(storage, SORT_KEY, &self.sort.to_setting());
        eframe::set_value(storage, VIEW_KEY, &self.view_mode.to_setting());
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.selected = None;
        }

        match self.phase {
            Phase::Choose => self.choose_screen(ui),
            Phase::Scanning | Phase::Done => self.results_screen(ui),
        }

        // No drag handling here: macOS's own (transparent) title bar already
        // moves the window. Asking it to drag as well made the two race and
        // log "Window move completed without beginning".

        if self.phase == Phase::Choose && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            paint_drop_hint(&ctx);
        }
    }
}

/// Covers the window while a file is dragged over it.
fn paint_drop_hint(ctx: &egui::Context) {
    let palette = theme::colors(ctx);
    let window = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop"));
    let painter = ctx.layer_painter(layer);
    painter.rect_filled(window, 0.0, palette.bg.gamma_multiply(0.92));
    painter.rect_stroke(
        window.shrink(16.0),
        egui::CornerRadius::same(theme::RADIUS + 4),
        egui::Stroke::new(2.0_f32, palette.accent),
        egui::StrokeKind::Inside,
    );
    painter.text(
        window.center(),
        egui::Align2::CENTER_CENTER,
        "Drop to scan this disk image",
        theme::semibold(theme::TITLE),
        palette.text,
    );
}
