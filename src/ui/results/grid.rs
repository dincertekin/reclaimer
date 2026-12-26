//! The results as a grid of thumbnails.

use eframe::egui::{self, Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, vec2};

use super::{PADDING, state_badge};
use crate::ui::ReclaimerApp;
use crate::ui::format::{format_day, format_size};
use crate::ui::theme::{BODY, RADIUS, SMALL, badge, colors, regular, ring, text_truncated};

const TILE_MIN_WIDTH: f32 = 150.0;
const TILE_GAP: f32 = 16.0;
const TILE_TEXT_HEIGHT: f32 = 46.0; // name + detail under each thumbnail
const GRID_THUMBNAIL: u32 = 320;

impl ReclaimerApp {
    pub(super) fn grid(&mut self, ui: &mut Ui) {
        let visible = self.visible_files();
        if visible.is_empty() {
            self.empty_state(ui);
            return;
        }

        ui.add_space(PADDING);
        let pad = PADDING + 4.0;
        let width = ui.available_width() - 2.0 * pad;
        let per_row = (((width + TILE_GAP) / (TILE_MIN_WIDTH + TILE_GAP)).floor() as usize).max(1);
        let tile_w = (width - TILE_GAP * (per_row - 1) as f32) / per_row as f32;
        let rows = visible.len().div_ceil(per_row);

        let mut clicked = None;
        let mut opened = None;
        ui.spacing_mut().item_spacing.y = TILE_GAP;
        ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            tile_w + TILE_TEXT_HEIGHT,
            rows,
            |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TILE_GAP;
                        ui.add_space(pad);
                        for &index in visible.iter().skip(row * per_row).take(per_row) {
                            let response = self.tile(ui, index, tile_w);
                            if response.double_clicked() {
                                opened = Some(index);
                            } else if response.clicked() {
                                clicked = Some(index);
                            }
                        }
                    });
                }
            },
        );
        self.after_click(clicked, opened);
    }

    fn tile(&mut self, ui: &mut Ui, index: usize, w: f32) -> egui::Response {
        let palette = colors(ui.ctx());
        let file = self.found[index].clone();
        let (rect, response) =
            ui.allocate_exact_size(vec2(w, w + TILE_TEXT_HEIGHT), Sense::click());
        let selected = self.selected == Some(index);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                &file.filename,
            )
        });
        let thumb_rect = Rect::from_min_size(rect.min, vec2(w, w));
        self.thumbnail(ui, thumb_rect, &file, GRID_THUMBNAIL, RADIUS, 0.28);

        if selected {
            ring(ui, thumb_rect, palette.accent, 3.0);
        } else if response.hovered() {
            ring(ui, thumb_rect, palette.text_tertiary, 1.0);
        }
        if !file.complete {
            let (label, bg, fg) = state_badge(false, palette);
            badge(
                ui,
                thumb_rect.left_top() + vec2(8.0, 8.0),
                Align2::LEFT_TOP,
                label,
                bg,
                fg,
            );
        }

        let text_top = thumb_rect.left_bottom() + vec2(2.0, 8.0);
        text_truncated(
            ui,
            text_top,
            Align2::LEFT_TOP,
            &file.filename,
            regular(BODY),
            palette.text,
            w - 4.0,
        );
        let detail = match file.modified {
            Some(date) => format!("{} \u{00B7} {}", format_day(date), format_size(file.size)),
            None => format_size(file.size),
        };
        text_truncated(
            ui,
            text_top + vec2(0.0, 19.0),
            Align2::LEFT_TOP,
            &detail,
            regular(SMALL),
            palette.text_secondary,
            w - 4.0,
        );

        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}
