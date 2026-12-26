//! The results as a list with sortable columns.

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};

use super::state;
use crate::ui::ReclaimerApp;
use crate::ui::format::{format_date, format_size};
use crate::ui::icons;
use crate::ui::theme::{BODY, MARGIN, SMALL, colors, regular, semibold, text_truncated};
use crate::ui::view::{Sort, SortKey};

const ROW_HEIGHT: f32 = 44.0;
const ROW_THUMBNAIL: u32 = 96;
/// The thumbnail and the space after it.
const THUMBNAIL_WIDTH: f32 = 56.0;

/// Sizes line up on the right, this far from the next column.
const SIZE_GAP: f32 = 18.0;

/// The list's columns. The name takes what the others leave.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Thumbnail,
    Name,
    Kind,
    Folder,
    Date,
    Size,
    State,
}

impl Column {
    fn title(self) -> &'static str {
        match self {
            Column::Thumbnail | Column::State => "",
            Column::Name => "Name",
            Column::Kind => "Kind",
            Column::Folder => "Was in",
            Column::Date => "Date Modified",
            Column::Size => "Size",
        }
    }

    fn sort_key(self) -> Option<SortKey> {
        match self {
            Column::Name => Some(SortKey::Name),
            Column::Kind => Some(SortKey::Kind),
            Column::Date => Some(SortKey::Date),
            Column::Size => Some(SortKey::Size),
            _ => None,
        }
    }

    /// Which columns fit in `width`, and how wide each is. Kind, then the
    /// folder, then the date give way first when the window is narrow. In the
    /// smallest window only the name fits; the details beside it show the rest.
    fn layout(width: f32) -> Vec<(Column, f32)> {
        let mut fixed = vec![
            (Column::Kind, 80.0),
            (Column::Folder, 160.0),
            (Column::Date, 176.0),
            (Column::Size, 84.0),
            (Column::State, 60.0),
        ];
        let used = |fixed: &[(Column, f32)]| {
            2.0 * MARGIN + THUMBNAIL_WIDTH + fixed.iter().map(|c| c.1).sum::<f32>()
        };
        for (optional, name_needs) in [
            (Column::Kind, 170.0),
            (Column::Folder, 170.0),
            (Column::Date, 170.0),
            (Column::State, 120.0),
            (Column::Size, 120.0),
        ] {
            if width - used(&fixed) >= name_needs {
                break;
            }
            fixed.retain(|c| c.0 != optional);
        }
        let name = (width - used(&fixed)).max(120.0);
        [
            vec![(Column::Thumbnail, THUMBNAIL_WIDTH), (Column::Name, name)],
            fixed,
        ]
        .concat()
    }
}

impl ReclaimerApp {
    pub(super) fn list(&mut self, ui: &mut Ui) {
        let visible = self.visible_files();
        if visible.is_empty() {
            self.empty_state(ui);
            return;
        }
        let width = ui.available_width();
        let columns = Column::layout(width);

        ui.spacing_mut().item_spacing.y = 0.0;
        let (header, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
        self.list_header(ui, header, &columns);

        let mut clicked = None;
        let mut opened = None;
        ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            ROW_HEIGHT,
            visible.len(),
            |ui, range| {
                for &index in &visible[range] {
                    let response = self.list_row(ui, index, &columns, width);
                    if response.double_clicked() {
                        opened = Some(index);
                    } else if response.clicked() {
                        clicked = Some(index);
                    }
                }
            },
        );
        self.after_click(clicked, opened);
    }

    /// Column titles; clicking one sorts by it, clicking again reverses.
    fn list_header(&mut self, ui: &mut Ui, rect: Rect, columns: &[(Column, f32)]) {
        let palette = colors(ui.ctx());
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(1.0_f32, palette.line),
        );
        let mut x = rect.left() + MARGIN;
        for &(column, w) in columns {
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
            x += w;
            let Some(key) = column.sort_key() else {
                let at = cell.left_center();
                let (font, color) = (semibold(SMALL), palette.text_secondary);
                text_truncated(ui, at, Align2::LEFT_CENTER, column.title(), font, color, w);
                continue;
            };
            let active = self.sort.key == key;
            let arrow = match (active, self.sort.descending) {
                (false, _) => "",
                (true, true) => icons::ARROW_DOWN,
                (true, false) => icons::ARROW_UP,
            };
            let response = ui.interact(
                cell,
                ui.id().with(("column", column.title())),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    format!("Sort by {}", column.title()),
                )
            });
            let color = if active || response.hovered() {
                palette.text
            } else {
                palette.text_secondary
            };
            let text = if arrow.is_empty() {
                column.title().to_string()
            } else {
                format!("{}  {arrow}", column.title())
            };
            let (at, align) = if column == Column::Size {
                let right = cell.right_center() - vec2(SIZE_GAP, 0.0);
                (right, Align2::RIGHT_CENTER)
            } else {
                (cell.left_center(), Align2::LEFT_CENTER)
            };
            text_truncated(ui, at, align, &text, semibold(SMALL), color, w - 8.0);
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                if active {
                    self.sort.descending = !self.sort.descending;
                } else {
                    self.sort = Sort::by(key);
                }
            }
        }
    }

    fn list_row(
        &mut self,
        ui: &mut Ui,
        index: usize,
        columns: &[(Column, f32)],
        width: f32,
    ) -> egui::Response {
        let palette = colors(ui.ctx());
        let file = self.found[index].clone();
        let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
        let selected = self.selected == Some(index);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                &file.filename,
            )
        });

        let fill = if selected {
            palette.accent_soft
        } else if response.hovered() {
            palette.hover
        } else {
            palette.bg
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
        ui.painter().hline(
            rect.x_range().shrink(MARGIN),
            rect.bottom(),
            Stroke::new(1.0_f32, palette.line),
        );
        let (text, sub) = (palette.text, palette.text_secondary);
        let name_font = if selected {
            semibold(BODY)
        } else {
            regular(BODY)
        };

        let mut x = rect.left() + MARGIN;
        for &(column, w) in columns {
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, ROW_HEIGHT));
            x += w;
            let at = cell.left_center();
            let room = w - 12.0;
            match column {
                Column::Thumbnail => {
                    let square = Rect::from_min_size(at - vec2(0.0, 16.0), vec2(43.0, 32.0));
                    self.thumbnail(ui, square, &file, ROW_THUMBNAIL, 3, 0.55);
                }
                Column::Name => {
                    text_truncated(
                        ui,
                        at,
                        Align2::LEFT_CENTER,
                        &file.filename,
                        name_font.clone(),
                        text,
                        room,
                    );
                }
                Column::Kind => {
                    text_truncated(
                        ui,
                        at,
                        Align2::LEFT_CENTER,
                        &file.kind,
                        regular(BODY),
                        sub,
                        room,
                    );
                }
                Column::Folder => {
                    let folder = file.folder.as_deref().unwrap_or("Found by content");
                    text_truncated(
                        ui,
                        at,
                        Align2::LEFT_CENTER,
                        folder,
                        regular(BODY),
                        sub,
                        room,
                    );
                }
                Column::Date => {
                    let date = file.modified.map_or_else(|| "\u{2014}".into(), format_date);
                    text_truncated(ui, at, Align2::LEFT_CENTER, &date, regular(BODY), sub, room);
                }
                Column::Size => {
                    text_truncated(
                        ui,
                        cell.right_center() - vec2(SIZE_GAP, 0.0),
                        Align2::RIGHT_CENTER,
                        &format_size(file.size),
                        regular(BODY),
                        sub,
                        room,
                    );
                }
                Column::State => {
                    let (label, color) = state(file.complete, palette);
                    let font = semibold(SMALL);
                    text_truncated(ui, at, Align2::LEFT_CENTER, label, font, color, w);
                }
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_never_run_past_the_edge() {
        for width in 240..1600_u16 {
            let width = f32::from(width);
            let columns = Column::layout(width);
            let total: f32 = columns.iter().map(|column| column.1).sum();
            assert!(total + 2.0 * MARGIN <= width + 0.01, "{width}: {total}");
        }
    }
}
