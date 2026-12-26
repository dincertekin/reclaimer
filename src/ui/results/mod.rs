//! The results screen, laid out like a desktop utility: a sidebar with the
//! scanned source, the filters and the scan's progress; a toolbar; the files
//! as a list with columns (or a grid of thumbnails); a status bar; and an
//! inspector that opens when a file is selected. Files appear while the scan
//! runs.

mod grid;
mod inspector;
mod list;
mod sidebar;
mod toolbar;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Rect, ScrollArea, TextureHandle, Ui,
    load::SizedTexture, pos2, vec2,
};

use crate::media;
use crate::recovery::FoundFile;
use crate::ui::icons::{self, Icon};
use crate::ui::sidebar::SIDEBAR_WIDTH;
use crate::ui::theme::{
    BODY, HEADING, Palette, SMALL, TITLEBAR_HEIGHT, colors, play_mark, regular, semibold, styled,
};
use crate::ui::thumbnails;
use crate::ui::view::ViewMode;
use crate::ui::{Phase, ReclaimerApp};
use inspector::INSPECTOR_WIDTH;

/// Space between the content area's edge and its text.
const PADDING: f32 = 16.0;

impl ReclaimerApp {
    pub(in crate::ui) fn results_screen(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        egui::Panel::left("sidebar")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(Frame::NONE.fill(palette.sidebar))
            .show_inside(ui, |ui| self.sidebar(ui));

        egui::Panel::top("toolbar")
            .frame(Frame::NONE.fill(palette.bg).inner_margin(Margin {
                left: 16,
                right: 16,
                top: (TITLEBAR_HEIGHT + 10.0) as i8,
                bottom: 10,
            }))
            .show_inside(ui, |ui| self.toolbar(ui));

        egui::Panel::bottom("status")
            .frame(
                Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(16, 7)),
            )
            .show_inside(ui, |ui| self.status_bar(ui));

        if let Some(index) = self.selected.filter(|&i| i < self.found.len()) {
            egui::Panel::right("inspector")
                .exact_size(INSPECTOR_WIDTH)
                .resizable(false)
                .frame(
                    Frame::NONE
                        .fill(palette.bg)
                        .inner_margin(Margin::symmetric(20, 0)),
                )
                .show_inside(ui, |ui| {
                    // Scrolls when the window is short, so the buttons stay reachable.
                    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        ui.add_space(16.0);
                        self.inspector(ui, index);
                        ui.add_space(20.0);
                    });
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(palette.bg))
            .show_inside(ui, |ui| match self.view_mode {
                ViewMode::List => self.list(ui),
                ViewMode::Grid => self.grid(ui),
            });
    }

    /// A photo or video's thumbnail filling `rect` (cropped to fit, like
    /// Photos), or the file's icon on a gray square.
    fn thumbnail(
        &mut self,
        ui: &Ui,
        rect: Rect,
        file: &FoundFile,
        size: u32,
        radius: u8,
        icon_scale: f32,
    ) {
        let palette = colors(ui.ctx());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius), palette.fill);
        let texture = thumbnails::has_picture(&file.extension)
            .then(|| self.thumbnails.get(&file.path, size))
            .flatten();
        match texture {
            Some(texture) => {
                egui::Image::from_texture(SizedTexture::from_handle(texture))
                    .uv(fill_uv(texture))
                    .corner_radius(CornerRadius::same(radius))
                    .paint_at(ui, rect);
                if media::is_video(&file.extension) {
                    play_mark(ui, rect);
                }
            }
            None if rect.width() < 40.0 => {
                let icon = Rect::from_center_size(rect.center(), rect.size() * icon_scale);
                icons::paint(
                    ui.painter(),
                    icon,
                    Icon::for_extension(&file.extension),
                    palette.text_secondary,
                );
            }
            None => file_glyph(ui, rect, file, icon_scale),
        }
    }

    fn after_click(&mut self, clicked: Option<usize>, opened: Option<usize>) {
        if let Some(index) = clicked {
            self.selected = if self.selected == Some(index) {
                None
            } else {
                Some(index)
            };
        }
        if let Some(index) = opened {
            self.open_file(index);
        }
    }

    fn empty_state(&self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let (title, hint) = match self.phase {
            Phase::Scanning => ("Files will appear here as they\u{2019}re found.", ""),
            _ if !self.found.is_empty() => ("No matches", "Try a different search or filter."),
            _ => (
                "Nothing to recover here.",
                "Deleted files may already have been overwritten, or the drive may be encrypted.",
            ),
        };
        ui.add_space((ui.available_height() / 2.0 - 60.0).max(40.0));
        ui.vertical_centered(|ui| {
            ui.label(styled(title, semibold(HEADING), palette.text));
            if !hint.is_empty() {
                ui.add_space(4.0);
                ui.label(styled(hint, regular(BODY), palette.text_secondary));
            }
        });
    }
}

/// ("Intact" or "Partial", fill, text colour).
fn state_badge(complete: bool, palette: &Palette) -> (&'static str, Color32, Color32) {
    if complete {
        ("Intact", palette.intact_bg, palette.intact_fg)
    } else {
        ("Partial", palette.partial_bg, palette.partial_fg)
    }
}

/// The part of a texture that fills a square, cropping the longer side.
fn fill_uv(texture: &TextureHandle) -> Rect {
    let [tw, th] = texture.size().map(|v| v as f32);
    if tw > th {
        let m = (1.0 - th / tw) / 2.0;
        Rect::from_min_max(pos2(m, 0.0), pos2(1.0 - m, 1.0))
    } else {
        let m = (1.0 - tw / th) / 2.0;
        Rect::from_min_max(pos2(0.0, m), pos2(1.0, 1.0 - m))
    }
}

/// Icon + extension label, for files without a thumbnail.
fn file_glyph(ui: &Ui, rect: Rect, file: &FoundFile, scale: f32) {
    let palette = colors(ui.ctx());
    let side = rect.width() * scale;
    let icon_rect = Rect::from_center_size(rect.center() - vec2(0.0, side * 0.2), vec2(side, side));
    icons::paint(
        ui.painter(),
        icon_rect,
        Icon::for_extension(&file.extension),
        palette.text_secondary,
    );
    ui.painter().text(
        icon_rect.center_bottom() + vec2(0.0, side * 0.25),
        Align2::CENTER_TOP,
        file.extension.to_uppercase(),
        semibold((side * 0.22).clamp(SMALL, BODY)),
        palette.text_secondary,
    );
}
