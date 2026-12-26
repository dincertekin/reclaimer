//! Starting and stopping a scan. The recovery itself runs on its own thread
//! and reports back over a channel, which `poll` reads every frame.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use eframe::egui;

use super::view::Filter;
use super::{Phase, ReclaimerApp};
use crate::phone::iphone::Password;
use crate::recovery::{self, Reporter, ScanUpdate, Source};

impl ReclaimerApp {
    pub(super) fn start_scan(&mut self, ctx: egui::Context) {
        let Some(mut source) = self.source.clone() else {
            return;
        };
        if let Source::Backup(backup) = &mut source {
            backup.password = Password(self.password.clone());
        }
        let output_dir = self.output_dir.clone();

        self.clear_results();
        self.phase = Phase::Scanning;
        self.progress = (0, 0);
        self.started = Instant::now();
        self.stopped = false;
        self.scan_folder = None;
        self.stage = "";

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.scan_rx = Some(rx);
        self.scan_cancel = Some(Arc::clone(&cancel));

        std::thread::spawn(move || {
            let reporter = Reporter {
                updates: &tx,
                notify: &|| ctx.request_repaint(),
                cancel: &cancel,
            };
            let outcome = match recovery::run(&source, &output_dir, &reporter) {
                Ok(()) => ScanUpdate::Done,
                Err(error) => ScanUpdate::Error(error.to_string()),
            };
            reporter.send(outcome);
        });
    }

    /// Stop button: end the scan but keep what was found.
    pub(super) fn stop_scan(&mut self) {
        self.cancel_scan();
        self.phase = Phase::Done;
        self.thumbnails.retry_failed();
        self.stopped = true;
    }

    /// Back to the Choose screen, keeping the chosen source.
    pub(super) fn new_scan(&mut self) {
        self.clear_results();
        self.phase = Phase::Choose;
        self.drives_listed = None; // refresh now
    }

    /// Stops any running scan and forgets the last one's results.
    fn clear_results(&mut self) {
        self.cancel_scan();
        self.scan_number += 1;
        self.found.clear();
        self.thumbnails.clear();
        self.selected = None;
        self.filter = Filter::All;
        self.search.clear();
        self.error = None;
        self.warnings.clear();
    }

    /// Stops a running scan; its thread exits at the next block.
    fn cancel_scan(&mut self) {
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.scan_rx = None;
    }
}
