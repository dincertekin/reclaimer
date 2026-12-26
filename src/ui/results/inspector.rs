//! The panel beside the results: a preview of the selected file, its details,
//! and what to do with it.

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui, WidgetInfo, WidgetType,
    load::SizedTexture, vec2,
};

use super::{file_glyph, state_badge};
use crate::media;
use crate::recovery::FoundFile;
use crate::ui::ReclaimerApp;
use crate::ui::desktop::{FILE_MANAGER, reveal};
use crate::ui::format::{format_count, format_date};
use crate::ui::theme::{
    BODY, HEADING, RADIUS, SMALL, badge, colors, play_mark, primary_button, regular,
    secondary_button, semibold, styled, text_truncated,
};
use crate::ui::thumbnails;

pub(super) const INSPECTOR_WIDTH: f32 = 300.0;
const PREVIEW: u32 = 720;

impl ReclaimerApp {
    pub(super) fn inspector(&mut self, ui: &mut Ui, index: usize) {
        let palette = colors(ui.ctx());
        let file = self.found[index].clone();
        let width = ui.available_width();

        self.preview(ui, &file);
        ui.add_space(14.0);
        ui.add(egui::Label::new(styled(&file.filename, semibold(HEADING), palette.text)).wrap());
        let (label, bg, fg) = state_badge(file.complete, palette);
        let (badge_rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        badge(
            ui,
            badge_rect.left_center(),
            Align2::LEFT_CENTER,
            label,
            bg,
            fg,
        );
        ui.add_space(10.0);

        details(ui, &file);
        if !file.complete {
            ui.add_space(8.0);
            let why = if file.folder.is_some() {
                "Some of this file\u{2019}s space has been reused since it was \
                 deleted. It may open with pieces missing."
            } else {
                "Only part of this file was found. It may open with pieces missing."
            };
            ui.label(styled(why, regular(SMALL), palette.text_secondary));
        }

        ui.add_space(18.0);
        if primary_button(ui, "Open", vec2(width, 34.0), true).clicked() {
            self.open_file(index);
        }
        ui.add_space(2.0);
        if secondary_button(
            ui,
            &format!("Show in {FILE_MANAGER}"),
            vec2(width, 34.0),
            true,
        )
        .clicked()
        {
            reveal(&file.path);
        }
    }

    /// The whole picture, letterboxed, or the file's icon. A video plays, in
    /// the system's player, when its picture is clicked.
    fn preview(&mut self, ui: &mut Ui, file: &FoundFile) {
        let palette = colors(ui.ctx());
        let width = ui.available_width();

        let (preview, _) = ui.allocate_exact_size(vec2(width, width * 0.66), Sense::hover());
        ui.painter()
            .rect_filled(preview, CornerRadius::same(RADIUS), palette.fill);
        let texture = thumbnails::has_picture(&file.extension)
            .then(|| self.thumbnails.get(&file.path, PREVIEW))
            .flatten();
        match texture {
            Some(texture) => {
                let [tw, th] = texture.size().map(|v| v as f32);
                let scale = (preview.width() / tw).min(preview.height() / th);
                let fit = Rect::from_center_size(preview.center(), vec2(tw, th) * scale);
                egui::Image::from_texture(SizedTexture::from_handle(texture))
                    .corner_radius(CornerRadius::same(RADIUS))
                    .paint_at(ui, fit);
                if media::is_video(&file.extension) {
                    play_mark(ui, fit);
                    let play = ui
                        .interact(fit, ui.id().with("play"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    play.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Play video")
                    });
                    if play.clicked() {
                        let _ = open::that(&file.path);
                    }
                }
            }
            None => file_glyph(ui, preview, file, 0.3),
        }
    }
}

/// What is known about the file, one labelled row each.
fn details(ui: &mut Ui, file: &FoundFile) {
    let palette = colors(ui.ctx());
    let width = ui.available_width();
    let mut rows = vec![("Kind", file.kind.clone())];
    if let Some(folder) = &file.folder {
        rows.push(("Was in", folder.clone()));
    }
    if file.recently_deleted {
        rows.push(("Album", "Recently Deleted".into()));
    }
    if let Some(modified) = file.modified {
        rows.push(("Modified", format_date(modified)));
    }
    rows.push((
        "Size",
        format!("{} bytes", format_count(file.size as usize)),
    ));
    if let Some(offset) = file.offset {
        rows.push(("Found at", format!("0x{offset:08X}")));
    }
    for (label, value) in rows {
        let (row, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        ui.painter()
            .hline(row.x_range(), row.top(), Stroke::new(1.0_f32, palette.line));
        let label_rect = ui.painter().text(
            row.left_center(),
            Align2::LEFT_CENTER,
            label,
            regular(BODY),
            palette.text_secondary,
        );
        let room = width - label_rect.width() - 16.0;
        text_truncated(
            ui,
            row.right_center(),
            Align2::RIGHT_CENTER,
            &value,
            regular(BODY),
            palette.text,
            room,
        );
    }
}
