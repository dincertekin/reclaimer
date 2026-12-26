//! The results as photos: rows of one height, each picture as wide as it
//! needs, under the day it was taken.

use std::ops::Range;

use eframe::egui::{
    self, Align2, CursorIcon, Pos2, Rect, Response, ScrollArea, Sense, Ui, pos2, vec2,
};

use super::state;
use crate::recovery::FoundFile;
use crate::ui::ReclaimerApp;
use crate::ui::format::{format_count, format_day};
use crate::ui::theme::{
    BODY, HEADING, MARGIN, SMALL, colors, regular, ring, semibold, tag, text_truncated,
};
use crate::ui::thumbnails;
use crate::ui::view::SortKey;

const TILE_HEIGHT: f32 = 150.0;
const TILE_GAP: f32 = 8.0;
const DAY_HEIGHT: f32 = 44.0;
const TOP: f32 = 10.0;
const GRID_THUMBNAIL: u32 = 400;
/// Width / height until a picture is decoded, and for files without one.
const USUAL_ASPECT: f32 = 4.0 / 3.0;

/// One line of the grid. The ranges are places in the visible files.
#[derive(Debug, PartialEq)]
enum Line {
    Day(String, usize),
    Tiles(Range<usize>),
}

impl Line {
    fn height(&self) -> f32 {
        match self {
            Line::Day(..) => DAY_HEIGHT,
            Line::Tiles(_) => TILE_HEIGHT + TILE_GAP,
        }
    }
}

impl ReclaimerApp {
    pub(super) fn grid(&mut self, ui: &mut Ui) {
        let visible = self.visible_files();
        if visible.is_empty() {
            self.empty_state(ui);
            return;
        }
        let width = ui.available_width() - 2.0 * MARGIN;
        let per_line = ((width / (TILE_HEIGHT * USUAL_ASPECT)).round() as usize).max(1);
        let by_day = self.sort.key == SortKey::Date;
        let lines = lines(&self.found, &visible, per_line, by_day);
        let height = TOP + lines.iter().map(Line::height).sum::<f32>();

        let mut clicked = None;
        let mut opened = None;
        ScrollArea::vertical()
            .auto_shrink(false)
            .show_viewport(ui, |ui, viewport| {
                ui.set_height(height);
                let origin = ui.max_rect().min + vec2(MARGIN, 0.0);
                let mut y = TOP;
                for line in &lines {
                    let top = y;
                    y += line.height();
                    // Only what's on screen is drawn, or asks for thumbnails.
                    if y < viewport.top() || top > viewport.bottom() {
                        continue;
                    }
                    let at = origin + vec2(0.0, top);
                    match line {
                        Line::Day(day, count) => day_heading(ui, at, day, *count),
                        Line::Tiles(range) => {
                            let files = &visible[range.clone()];
                            for (index, rect) in self.place_tiles(files, at, width, per_line) {
                                let response = self.tile(ui, index, rect);
                                if response.double_clicked() {
                                    opened = Some(index);
                                } else if response.clicked() {
                                    clicked = Some(index);
                                }
                            }
                        }
                    }
                }
            });
        self.after_click(clicked, opened);
    }

    /// Where each file of one line goes. How many are in it doesn't depend on
    /// their shapes, so nothing jumps to another line as pictures load.
    fn place_tiles(
        &mut self,
        files: &[usize],
        at: Pos2,
        width: f32,
        per_line: usize,
    ) -> Vec<(usize, Rect)> {
        let aspects: Vec<f32> = files.iter().map(|&index| self.aspect(index)).collect();
        let room = width - TILE_GAP * (files.len() - 1) as f32;
        let mut scale = room / aspects.iter().sum::<f32>();
        if files.len() < per_line {
            scale = scale.min(TILE_HEIGHT); // the last line isn't stretched
        }
        let mut x = at.x;
        files
            .iter()
            .zip(aspects)
            .map(|(&index, aspect)| {
                let size = vec2(aspect * scale, TILE_HEIGHT);
                let rect = Rect::from_min_size(pos2(x, at.y), size);
                x = rect.right() + TILE_GAP;
                (index, rect)
            })
            .collect()
    }

    /// A picture's width / height, within reason: a panorama is cropped.
    fn aspect(&mut self, index: usize) -> f32 {
        let file = &self.found[index];
        if !thumbnails::has_picture(&file.extension) {
            return USUAL_ASPECT;
        }
        match self.thumbnails.get(&file.path, GRID_THUMBNAIL) {
            Some(texture) => texture.aspect_ratio().clamp(0.7, 1.8),
            None => USUAL_ASPECT,
        }
    }

    fn tile(&mut self, ui: &Ui, index: usize, rect: Rect) -> Response {
        let palette = colors(ui.ctx());
        let file = self.found[index].clone();
        let response = ui.interact(rect, ui.id().with(("tile", index)), Sense::click());
        let selected = self.selected == Some(index);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                &file.filename,
            )
        });
        self.thumbnail(ui, rect, &file, GRID_THUMBNAIL, 4, 0.3);
        if !thumbnails::has_picture(&file.extension) {
            text_truncated(
                ui,
                rect.center_bottom() - vec2(0.0, 8.0),
                Align2::CENTER_BOTTOM,
                &file.filename,
                regular(SMALL),
                palette.text,
                rect.width() - 16.0,
            );
        }
        if !file.complete {
            let (label, color) = state(false, palette);
            let at = rect.left_top() + vec2(8.0, 8.0);
            tag(ui, at, Align2::LEFT_TOP, label, color);
        }
        if selected {
            ring(ui, rect, palette.accent, 3.0);
        } else if response.hovered() {
            ring(ui, rect, palette.text_tertiary, 1.0);
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(&file.filename)
    }
}

/// The visible files in lines of `per_line`, each day starting a new one.
fn lines(found: &[FoundFile], visible: &[usize], per_line: usize, by_day: bool) -> Vec<Line> {
    let day = |index: usize| {
        let date = found[index].modified?;
        Some((date.year, date.month, date.day))
    };
    let mut lines = Vec::new();
    let mut start = 0;
    for group in visible.chunk_by(|&a, &b| !by_day || day(a) == day(b)) {
        // Files found by content have no date. If none has, say nothing.
        let undated = day(group[0]).is_none();
        if by_day && !(undated && group.len() == visible.len()) {
            let label = found[group[0]]
                .modified
                .map_or_else(|| "No date".into(), format_day);
            lines.push(Line::Day(label, group.len()));
        }
        let end = start + group.len();
        while start < end {
            let next = (start + per_line).min(end);
            lines.push(Line::Tiles(start..next));
            start = next;
        }
    }
    lines
}

/// "7 Nov 2026  11"
fn day_heading(ui: &Ui, at: Pos2, day: &str, count: usize) {
    let palette = colors(ui.ctx());
    let base = at + vec2(0.0, DAY_HEIGHT - 10.0);
    let name = ui.painter().text(
        base,
        Align2::LEFT_BOTTOM,
        day,
        semibold(HEADING),
        palette.text,
    );
    ui.painter().text(
        pos2(name.right() + 8.0, base.y - 1.0),
        Align2::LEFT_BOTTOM,
        format_count(count),
        regular(BODY),
        palette.text_secondary,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::Timestamp;
    use crate::media::Category;

    fn taken_on(day: Option<u8>) -> FoundFile {
        FoundFile {
            kind: "JPEG".into(),
            extension: "jpg".into(),
            places: Vec::new(),
            size: 1,
            filename: "a.jpg".into(),
            path: Default::default(),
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
        }
    }

    #[test]
    fn each_day_starts_a_new_line() {
        let found = [Some(7), Some(7), Some(7), Some(1), None].map(taken_on);
        let visible = [0, 1, 2, 3, 4];
        assert_eq!(
            lines(&found, &visible, 2, true),
            [
                Line::Day("7 Nov 2026".into(), 3),
                Line::Tiles(0..2),
                Line::Tiles(2..3),
                Line::Day("1 Nov 2026".into(), 1),
                Line::Tiles(3..4),
                Line::Day("No date".into(), 1),
                Line::Tiles(4..5),
            ]
        );
        assert_eq!(
            lines(&found, &visible, 3, false),
            [Line::Tiles(0..3), Line::Tiles(3..5)],
            "sorted by something else"
        );
    }

    #[test]
    fn files_without_any_date_get_no_heading() {
        let found = [None, None].map(taken_on);
        assert_eq!(lines(&found, &[0, 1], 5, true), [Line::Tiles(0..2)]);
    }
}
