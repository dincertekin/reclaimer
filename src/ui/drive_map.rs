//! The drive drawn as a grid of squares, each an equal share of it. Squares
//! fill in as the scan passes over them, coloured where files were found.

use std::ops::Range;

use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, vec2};

use super::theme::{Palette, SMALL, colors, regular, styled};
use crate::recovery::FoundFile;

const SQUARE: f32 = 14.0;
const GAP: f32 = 3.0;

/// What was found in one square. A file kept whole outranks a partial one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Content {
    Nothing,
    Partial,
    Intact,
}

/// How one square looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Square {
    Unscanned,
    Holds(Content),
    Selected,
}

impl Square {
    fn color(self, palette: &Palette) -> Color32 {
        match self {
            Square::Unscanned => palette.square_unscanned,
            Square::Holds(Content::Nothing) => palette.square_nothing,
            Square::Holds(Content::Partial) => palette.square_partial,
            Square::Holds(Content::Intact) => palette.square_intact,
            Square::Selected => palette.text,
        }
    }

    fn paint(self, ui: &Ui, rect: Rect) {
        let color = self.color(colors(ui.ctx()));
        let radius = CornerRadius::same(3);
        if self == Square::Unscanned {
            let stroke = Stroke::new(1.0_f32, color);
            ui.painter()
                .rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        } else {
            ui.painter().rect_filled(rect, radius, color);
        }
    }
}

/// What each square holds, kept between frames: a scan can find a hundred
/// thousand files, so only the new ones are looked at.
#[derive(Default)]
pub struct DriveMap {
    scan: u64,
    total: u64,
    files: usize,
    contents: Vec<Content>,
}

impl DriveMap {
    /// Draws the map of a scan `done` bytes into `total`, `rows` squares high.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rows: usize,
        scan: u64,
        (done, total): (u64, u64),
        found: &[FoundFile],
        selected: Option<usize>,
    ) {
        let count = columns(ui.available_width()) * rows;
        self.update(scan, total, count, found);
        let scanned = share(done, total, count);
        let selected: Vec<Range<usize>> = selected
            .and_then(|index| found.get(index))
            .map(|file| squares_of(file, total, count).collect())
            .unwrap_or_default();
        let contents = &self.contents;
        paint(ui, rows, "Map of what was found where", |i| {
            if selected.iter().any(|range| range.contains(&i)) {
                return Square::Selected;
            }
            match contents.get(i) {
                // Files the file system still lists come before the scan
                // gets to them.
                Some(&content) if content != Content::Nothing || i < scanned => {
                    Square::Holds(content)
                }
                _ => Square::Unscanned,
            }
        });
    }

    fn update(&mut self, scan: u64, total: u64, count: usize, found: &[FoundFile]) {
        let same = self.scan == scan && self.total == total && self.contents.len() == count;
        if !same || found.len() < self.files {
            *self = Self {
                scan,
                total,
                files: 0,
                contents: vec![Content::Nothing; count],
            };
        }
        for file in found.iter().skip(self.files) {
            let content = if file.complete {
                Content::Intact
            } else {
                Content::Partial
            };
            for range in squares_of(file, total, count) {
                for square in self.contents.get_mut(range).into_iter().flatten() {
                    *square = content.max(*square);
                }
            }
        }
        self.files = found.len();
    }
}

/// The map of a drive that hasn't been scanned.
pub fn show_empty(ui: &mut Ui, rows: usize) {
    paint(ui, rows, "Map of the drive, not scanned yet", |_| {
        Square::Unscanned
    });
}

/// How many bytes each square stands for, when `total` fills the width here.
pub fn bytes_per_square(ui: &Ui, rows: usize, total: u64) -> u64 {
    total / (columns(ui.available_width()) * rows).max(1) as u64
}

/// What the colours mean.
pub fn legend(ui: &mut Ui) {
    let palette = colors(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        for (square, label) in [
            (Square::Selected, "Selected file"),
            (Square::Holds(Content::Intact), "Intact files"),
            (Square::Holds(Content::Partial), "Partial files"),
            (Square::Holds(Content::Nothing), "Nothing found"),
            (Square::Unscanned, "Not scanned yet"),
        ] {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            square.paint(ui, rect);
            ui.label(styled(label, regular(SMALL), palette.text_secondary));
            ui.add_space(12.0);
        }
    });
}

fn columns(width: f32) -> usize {
    (((width + GAP) / (SQUARE + GAP)) as usize).max(1)
}

fn paint(ui: &mut Ui, rows: usize, label: &str, square: impl Fn(usize) -> Square) {
    let width = ui.available_width();
    let columns = columns(width);
    // A little wider than SQUARE, to end exactly at the right edge.
    let step = (width + GAP) / columns as f32;
    let side = step - GAP;
    let height = step * rows as f32 - GAP;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, label));
    for i in 0..columns * rows {
        let place = vec2((i % columns) as f32, (i / columns) as f32) * step;
        let at = Rect::from_min_size(rect.min + place, vec2(side, side));
        square(i).paint(ui, at);
    }
}

/// `position` out of `total`, as a number of squares out of `count`.
fn share(position: u64, total: u64, count: usize) -> usize {
    if total == 0 {
        return 0;
    }
    // In 128 bits, as the product may not fit in 64.
    let squares = u128::from(position.min(total)) * count as u128 / u128::from(total);
    squares as usize
}

/// The squares a file's content is in. Where it is comes from the drive, so
/// it may be nonsense: anything past the end is left out.
fn squares_of(
    file: &FoundFile,
    total: u64,
    count: usize,
) -> impl Iterator<Item = Range<usize>> + '_ {
    file.places
        .iter()
        .filter(move |place| place.start < place.end && place.start < total)
        .map(move |place| {
            let last_byte = place.end.min(total) - 1;
            share(place.start, total, count)..share(last_byte, total, count) + 1
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Category;

    fn file(places: &[(u64, u64)], complete: bool) -> FoundFile {
        FoundFile {
            kind: "JPEG".into(),
            extension: "jpg".into(),
            places: places.iter().map(|&(start, end)| start..end).collect(),
            size: 1,
            filename: "a.jpg".into(),
            path: Default::default(),
            category: Category::Photos,
            complete,
            folder: None,
            modified: None,
            recently_deleted: false,
        }
    }

    fn squares(places: &[(u64, u64)], total: u64, count: usize) -> Vec<usize> {
        squares_of(&file(places, true), total, count)
            .flatten()
            .collect()
    }

    #[test]
    fn a_file_in_pieces_fills_only_its_own_squares() {
        assert_eq!(squares(&[(0, 100), (500, 700)], 1000, 10), [0, 5, 6]);
        assert_eq!(squares(&[(999, 1000)], 1000, 10), [9], "the last byte");
        assert_eq!(
            squares(&[(5, 6)], 10, 100),
            [50],
            "fewer bytes than squares"
        );
    }

    #[test]
    fn nonsense_places_are_ignored() {
        assert!(squares(&[(2000, 3000), (7, 7)], 1000, 10).is_empty());
        assert_eq!(squares(&[(900, u64::MAX)], 1000, 10), [9]);
        assert_eq!(squares(&[(0, u64::MAX)], u64::MAX, 3), [0, 1, 2]);
        assert!(squares(&[(0, 10)], 0, 10).is_empty());
    }

    #[test]
    fn whole_files_outrank_partial_ones_and_new_files_are_added() {
        let mut map = DriveMap::default();
        let mut found = vec![file(&[(0, 100)], true), file(&[(0, 200)], false)];
        map.update(1, 1000, 10, &found);
        assert_eq!(
            map.contents[..3],
            [Content::Intact, Content::Partial, Content::Nothing]
        );
        found.push(file(&[(200, 300)], true));
        map.update(1, 1000, 10, &found);
        assert_eq!(map.contents[2], Content::Intact);
        map.update(2, 1000, 10, &[]);
        assert!(
            map.contents.iter().all(|&c| c == Content::Nothing),
            "a new scan"
        );
    }
}
