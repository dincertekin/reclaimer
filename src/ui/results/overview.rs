//! The top of the results: what is being scanned, how far along it is, and
//! the map of the drive.

use eframe::egui::{self, Align, CornerRadius, Layout, Rect, Sense, Ui, vec2};

use crate::recovery::Source;
use crate::ui::desktop::FILE_MANAGER;
use crate::ui::drive_map;
use crate::ui::format::{format_count, format_remaining, plural};
use crate::ui::theme::{
    BODY, TITLE, colors, primary_button, regular, secondary_button, semibold, styled,
};
use crate::ui::{Phase, ReclaimerApp};

const BUTTON_HEIGHT: f32 = 36.0;
/// Room for both buttons beside the title.
const BUTTONS_WIDTH: f32 = 300.0;

impl ReclaimerApp {
    pub(super) fn overview(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width() - BUTTONS_WIDTH);
                let name = self.source.as_ref().map_or_default(Source::name);
                ui.add(egui::Label::new(styled(name, semibold(TITLE), palette.text)).truncate());
                ui.horizontal(|ui| {
                    ui.label(styled(self.status(), semibold(BODY), palette.text));
                    let detail = styled(self.detail(), regular(BODY), palette.text_secondary);
                    ui.add(egui::Label::new(detail).truncate());
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.scan_buttons(ui);
            });
        });
        for message in self.error.iter().chain(&self.warnings) {
            ui.add(egui::Label::new(styled(message, regular(BODY), palette.text)).wrap());
        }
        ui.add_space(10.0);
        if matches!(self.source, Some(Source::Drive(_) | Source::Image(_))) {
            // Leave a short window room for the files.
            let rows = if ui.ctx().content_rect().height() < 660.0 {
                5
            } else {
                9
            };
            self.map.show(
                ui,
                rows,
                self.scan_number,
                self.progress,
                &self.found,
                self.selected,
            );
            ui.add_space(10.0);
            drive_map::legend(ui);
        } else {
            self.progress_bar(ui);
        }
    }

    fn status(&self) -> &'static str {
        match (self.phase, self.stopped, self.error.is_some()) {
            (Phase::Scanning, ..) => "Scanning\u{2026}",
            (_, true, _) => "Scan stopped",
            (_, false, true) => "Scan not finished",
            (_, false, false) => "Scan complete",
        }
    }

    /// How far a scan is, from 0 to 1.
    fn fraction(&self) -> f64 {
        let (done, total) = self.progress;
        if total > 0 {
            done as f64 / total as f64
        } else {
            0.0
        }
    }

    fn detail(&self) -> String {
        let n = self.found.len();
        if self.phase != Phase::Scanning {
            return if n == 0 {
                "No files found".into()
            } else {
                plural(n, "file recovered", "files recovered")
            };
        }
        let found = format!("{} found", format_count(n));
        if self.progress.0 == 0 && !self.stage.is_empty() {
            // Reading the filesystem: there is no percentage yet.
            return format!("{}  \u{00B7}  {found}", self.stage);
        }
        let fraction = self.fraction();
        let mut parts = vec![format!("{:.0}%", fraction * 100.0), found];
        let elapsed = self.started.elapsed().as_secs_f64();
        if elapsed > 3.0 && fraction > 0.0 {
            parts.push(format_remaining(elapsed / fraction - elapsed));
        }
        parts.join("  \u{00B7}  ")
    }

    /// Stop while scanning; then the recovered files, and starting over.
    fn scan_buttons(&mut self, ui: &mut Ui) {
        if self.phase == Phase::Scanning {
            if secondary_button(ui, "Stop", vec2(96.0, BUTTON_HEIGHT)).clicked() {
                self.stop_scan();
            }
            return;
        }
        if let Some(folder) = self.scan_folder.clone().filter(|_| !self.found.is_empty()) {
            let label = format!("Show in {FILE_MANAGER}");
            if primary_button(ui, &label, vec2(156.0, BUTTON_HEIGHT), true).clicked() {
                let _ = open::that(folder);
            }
        }
        if secondary_button(ui, "New Scan", vec2(112.0, BUTTON_HEIGHT)).clicked() {
            self.new_scan();
        }
    }

    /// For phones and backups, which have no map.
    fn progress_bar(&self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let unfinished = self.phase == Phase::Scanning || self.stopped || self.error.is_some();
        let shown = if unfinished {
            self.fraction() as f32
        } else {
            1.0
        };
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        let radius = CornerRadius::same(3);
        ui.painter()
            .rect_filled(bar, radius, palette.square_nothing);
        let filled = vec2(bar.width() * shown.clamp(0.0, 1.0), bar.height());
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, filled),
            radius,
            palette.square_intact,
        );
    }
}
