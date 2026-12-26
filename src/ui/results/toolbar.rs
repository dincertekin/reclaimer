//! The row above the files (filters, search, view, sort) and the status bar
//! below them.

use eframe::egui::{
    self, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui, vec2,
};

use crate::media::Category;
use crate::ui::ReclaimerApp;
use crate::ui::format::{format_count, format_size, plural, pretty_path};
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{BODY, SMALL, colors, menu_item, menu_separator, regular, semibold, styled};
use crate::ui::view::{Filter, Sort, SortKey, ViewMode};

const ROW_HEIGHT: f32 = 38.0;
const TAB_GAP: f32 = 22.0;

/// A filter and its place above the files.
struct Tab {
    filter: Filter,
    label: String,
    width: f32,
}

impl ReclaimerApp {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let tabs = self.tabs(ui);
        if self.found.is_empty() {
            self.filter_tabs(ui, &tabs);
            return;
        }
        // One row when both fit, two in a narrow window.
        let tabs_width: f32 = tabs.iter().map(|tab| tab.width + TAB_GAP).sum();
        let controls_width = if self.view_mode == ViewMode::Grid {
            430.0
        } else {
            270.0
        };
        if ui.available_width() >= tabs_width + controls_width {
            ui.horizontal(|ui| {
                self.filter_tabs(ui, &tabs);
                self.controls(ui);
            });
        } else {
            ui.horizontal(|ui| self.controls(ui));
            self.filter_tabs(ui, &tabs);
        }
    }

    /// The filters that would show something, with their counts.
    fn tabs(&self, ui: &Ui) -> Vec<Tab> {
        let color = colors(ui.ctx()).text;
        std::iter::once(Filter::All)
            .chain(Category::ALL.map(Filter::Category))
            .chain([Filter::RecentlyDeleted])
            .filter_map(|filter| {
                let count = self.count(filter);
                if count == 0 && self.filter != filter && filter != Filter::All {
                    return None;
                }
                let label = format!("{} {}", filter.label(), format_count(count));
                // As wide as in bold, so choosing one doesn't move the others.
                let text = ui
                    .painter()
                    .layout_no_wrap(label.clone(), semibold(BODY), color);
                Some(Tab {
                    filter,
                    label,
                    width: text.size().x,
                })
            })
            .collect()
    }

    fn filter_tabs(&mut self, ui: &mut Ui, tabs: &[Tab]) {
        let palette = colors(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = TAB_GAP;
            for tab in tabs {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(tab.width, ROW_HEIGHT), Sense::click());
                let active = self.filter == tab.filter;
                response.widget_info(|| {
                    let kind = egui::WidgetType::SelectableLabel;
                    egui::WidgetInfo::selected(kind, true, active, &tab.label)
                });
                let (font, color) = if active {
                    (semibold(BODY), palette.text)
                } else if response.hovered() {
                    (regular(BODY), palette.text)
                } else {
                    (regular(BODY), palette.text_secondary)
                };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &tab.label,
                    font,
                    color,
                );
                if active {
                    let line = Rect::from_min_max(rect.left_bottom() - vec2(0.0, 3.0), rect.max);
                    ui.painter()
                        .rect_filled(line, CornerRadius::ZERO, palette.accent);
                }
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.filter = tab.filter;
                    self.selected = None;
                }
            }
        });
    }

    fn controls(&mut self, ui: &mut Ui) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.view_switch(ui);
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search")
                    .font(regular(BODY))
                    .desired_width(160.0)
                    .margin(Margin::symmetric(10, 6)),
            );
            if self.view_mode == ViewMode::Grid {
                self.sort_menu(ui);
            }
        });
    }

    /// Grid | List, as a segmented control.
    fn view_switch(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(68.0, 28.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), palette.fill);
        for (i, (mode, icon, label)) in [
            (ViewMode::Grid, Icon::Grid, "Photo grid"),
            (ViewMode::List, Icon::List, "List"),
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
                    .rect_filled(segment, CornerRadius::same(4), palette.raised);
                ui.painter().rect_stroke(
                    segment,
                    CornerRadius::same(4),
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
