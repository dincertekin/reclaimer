//! The results sidebar: the scanned source, the filters, and a card with
//! the scan's progress.

use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, Rect, ScrollArea, Sense, Stroke, Ui, vec2,
};

use crate::media::Category;
use crate::ui::format::{format_count, format_remaining, plural};
use crate::ui::icons::Icon;
use crate::ui::sidebar::{Lead, RowStyle, section_label, sidebar_row};
use crate::ui::theme::{
    BODY, RADIUS, SMALL, TITLEBAR_HEIGHT, colors, regular, secondary_button, semibold, styled,
};
use crate::ui::view::Filter;
use crate::ui::{Phase, ReclaimerApp};

impl ReclaimerApp {
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("scan-card")
            .frame(Frame::NONE.inner_margin(Margin {
                left: 10,
                right: 10,
                top: 8,
                bottom: 12,
            }))
            .show_separator_line(false)
            .show_inside(ui, |ui| self.scan_card(ui));

        egui::CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin {
                left: 10,
                right: 10,
                top: (TITLEBAR_HEIGHT + 14.0) as i8,
                bottom: 0,
            }))
            .show_inside(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    section_label(ui, "Scanned");
                    if let Some(source) = &self.source {
                        let icon = Icon::for_source(source);
                        sidebar_row(ui, &source.name(), None, Lead::Icon(icon), RowStyle::Source);
                    }

                    ui.add_space(14.0);
                    section_label(ui, "Show");
                    let mut choice = None;
                    for filter in std::iter::once(Filter::All)
                        .chain(Category::ALL.map(Filter::Category))
                        .chain([Filter::RecentlyDeleted])
                    {
                        let count = self.count(filter);
                        let active = self.filter == filter;
                        // Hide empty ones: fewer, more meaningful choices.
                        if count == 0 && !active && filter != Filter::All {
                            continue;
                        }
                        let style = if active {
                            RowStyle::Active
                        } else {
                            RowStyle::Plain
                        };
                        if sidebar_row(
                            ui,
                            filter.label(),
                            Some(count),
                            Lead::Dot(filter_color(filter)),
                            style,
                        )
                        .clicked()
                        {
                            choice = Some(filter);
                        }
                    }
                    if let Some(filter) = choice {
                        self.filter = filter;
                        self.selected = None;
                    }
                });
            });
    }

    /// Progress while scanning, a summary when done, and what to do next.
    fn scan_card(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let scanning = self.phase == Phase::Scanning;
        let n = self.found.len();
        let (done, total) = self.progress;
        let fraction = if total > 0 {
            done as f64 / total as f64
        } else {
            0.0
        };

        Frame::NONE
            .fill(palette.bg)
            .stroke(Stroke::new(1.0_f32, palette.sidebar_line))
            .corner_radius(CornerRadius::same(RADIUS))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                let failed = self.error.is_some();
                let title = match (scanning, self.stopped, failed) {
                    (true, _, _) => "Scanning\u{2026}",
                    (false, true, _) => "Scan stopped",
                    (false, false, true) => "Scan not finished",
                    (false, false, false) => "Scan complete",
                };
                ui.label(styled(title, semibold(BODY), palette.text));

                let shown = if scanning || self.stopped || failed {
                    fraction as f32
                } else {
                    1.0
                };
                let (bar, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), palette.line);
                let filled = Rect::from_min_size(
                    bar.min,
                    vec2(bar.width() * shown.clamp(0.0, 1.0), bar.height()),
                );
                ui.painter()
                    .rect_filled(filled, CornerRadius::same(2), palette.accent);

                let detail = if scanning && done == 0 && !self.stage.is_empty() {
                    // Reading the filesystem: there is no percentage yet.
                    format!("{}  \u{00B7}  {} found", self.stage, format_count(n))
                } else if scanning {
                    let mut parts = vec![
                        format!("{} found", format_count(n)),
                        format!("{:.0}%", fraction * 100.0),
                    ];
                    let elapsed = self.started.elapsed().as_secs_f64();
                    if elapsed > 3.0 && fraction > 0.0 {
                        parts.push(format_remaining(elapsed / fraction - elapsed));
                    }
                    parts.join("  \u{00B7}  ")
                } else if n == 0 {
                    "No files found".into()
                } else {
                    plural(n, "file recovered", "files recovered")
                };
                ui.label(styled(detail, regular(SMALL), palette.text_secondary));
                for message in self.error.iter().chain(&self.warnings) {
                    ui.add(egui::Label::new(styled(message, regular(SMALL), palette.text)).wrap());
                }

                ui.add_space(2.0);
                let width = ui.available_width();
                if scanning {
                    if secondary_button(ui, "Stop", vec2(width, 30.0), true).clicked() {
                        self.stop_scan();
                    }
                } else if secondary_button(ui, "New Scan", vec2(width, 30.0), true).clicked() {
                    self.new_scan();
                }
            });
    }
}

/// Each filter's marker in the sidebar.
fn filter_color(filter: Filter) -> Color32 {
    match filter {
        Filter::All => Color32::from_rgb(0x8E, 0x8E, 0x93),
        Filter::Category(Category::Photos) => Color32::from_rgb(0xE0, 0xA3, 0x3A),
        Filter::Category(Category::Media) => Color32::from_rgb(0xC2, 0x5C, 0x8A),
        Filter::Category(Category::Documents) => Color32::from_rgb(0x4F, 0x8F, 0xD6),
        Filter::Category(Category::Other) => Color32::from_rgb(0xAE, 0xAE, 0xB2),
        Filter::RecentlyDeleted => Color32::from_rgb(0xD0, 0x57, 0x4A),
    }
}
