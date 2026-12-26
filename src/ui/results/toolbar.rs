//! The toolbar above the files (search, view, sort) and the status bar below.

use eframe::egui::{
    self, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui, vec2,
};

use crate::recovery::Source;
use crate::ui::desktop::FILE_MANAGER;
use crate::ui::format::{format_size, plural, pretty_path};
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    BODY, HEADING, SMALL, colors, menu_item, menu_separator, primary_button, regular, semibold,
    styled,
};
use crate::ui::view::{Sort, SortKey, ViewMode};
use crate::ui::{Phase, ReclaimerApp};

impl ReclaimerApp {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let n = self.found.len();
        let scanning = self.phase == Phase::Scanning;
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            let title = if n == 0 && scanning {
                format!(
                    "Scanning {}",
                    self.source.as_ref().map_or_default(Source::name)
                )
            } else {
                self.filter.label().to_string()
            };
            // The sidebar shows the filter too, so in a narrow window its name
            // here makes way for the controls.
            let room = ui.available_width();
            let (show_title, show_count) = (n == 0 || room >= 640.0, n > 0 && room >= 760.0);
            if show_title {
                ui.label(styled(title, semibold(HEADING), palette.text));
            }
            if show_count {
                let items = plural(self.visible_files().len(), "item", "items");
                ui.label(styled(items, regular(BODY), palette.text_secondary));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(folder) = self.scan_folder.clone().filter(|_| n > 0) {
                    let label = format!("Show in {FILE_MANAGER}");
                    let w = ui
                        .painter()
                        .layout_no_wrap(label.clone(), semibold(BODY), palette.on_accent)
                        .size()
                        .x
                        + 32.0;
                    if primary_button(ui, &label, vec2(w, 32.0), true).clicked() {
                        let _ = open::that(folder);
                    }
                }
                if n > 0 {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Search")
                            .font(regular(BODY))
                            .desired_width(if show_title { 180.0 } else { 110.0 })
                            .margin(Margin::symmetric(10, 6)),
                    );
                    self.view_switch(ui);
                    if self.view_mode == ViewMode::Grid {
                        self.sort_menu(ui);
                    }
                }
            });
        });
    }

    /// Grid | List, as a segmented control.
    fn view_switch(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(68.0, 28.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), palette.hover);
        for (i, (mode, icon, label)) in [
            (ViewMode::Grid, Icon::Grid, "Grid view"),
            (ViewMode::List, Icon::List, "List view"),
        ]
        .into_iter()
        .enumerate()
        {
            let segment = Rect::from_min_size(
                rect.min + vec2(2.0 + 32.0 * i as f32, 2.0),
                vec2(32.0, 24.0),
            );
            let response = ui.interact(segment, ui.id().with(label), Sense::click());
            let active = self.view_mode == mode;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label)
            });
            if active {
                ui.painter()
                    .rect_filled(segment, CornerRadius::same(6), palette.raised);
                ui.painter().rect_stroke(
                    segment,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, palette.line),
                    egui::StrokeKind::Inside,
                );
            }
            let color = if active || response.hovered() {
                palette.text
            } else {
                palette.text_secondary
            };
            icons::paint(
                ui.painter(),
                Rect::from_center_size(segment.center(), vec2(16.0, 16.0)),
                icon,
                color,
            );
            if response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(label)
                .clicked()
            {
                self.view_mode = mode;
            }
        }
    }

    /// "Date Modified ↓": a Finder-style menu, for the grid, which has no
    /// column headers to click.
    fn sort_menu(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let (ascending, descending) = self.sort.key.directions();
        let arrow = if self.sort.descending {
            icons::ARROW_DOWN
        } else {
            icons::ARROW_UP
        };
        let label = styled(
            format!("{}  {arrow}", self.sort.key.label()),
            semibold(BODY),
            palette.text_secondary,
        );
        let response = ui.menu_button(label, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for key in SortKey::ALL {
                if menu_item(ui, key.label(), self.sort.key == key).clicked() {
                    self.sort = Sort::by(key);
                    ui.close();
                }
            }
            menu_separator(ui);
            for (text, descending) in [(ascending, false), (descending, true)] {
                if menu_item(ui, text, self.sort.descending == descending).clicked() {
                    self.sort.descending = descending;
                    ui.close();
                }
            }
        });
        response.response.on_hover_text("Sort");
    }

    pub(super) fn status_bar(&self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let visible = self.visible_files();
        let size: u64 = visible.iter().map(|&i| self.found[i].size).sum();
        ui.horizontal(|ui| {
            let summary = format!(
                "{}  \u{00B7}  {}",
                plural(visible.len(), "item", "items"),
                format_size(size)
            );
            ui.label(styled(summary, regular(SMALL), palette.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(folder) = &self.scan_folder {
                    let saved = format!("Saved to {}", pretty_path(folder));
                    ui.label(styled(saved, regular(SMALL), palette.text_secondary));
                }
            });
        });
    }
}
