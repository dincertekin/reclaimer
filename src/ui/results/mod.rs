//! The results screen: the scan's progress and the map of the drive on top;
//! then the files, as a list with columns or as photos by day; and an
//! inspector that opens when a file is selected. Files appear while the scan
//! runs.

mod grid;
mod inspector;
mod list;
mod overview;
mod toolbar;

use eframe::egui::{
    self, Align2, CornerRadius, Frame, Margin, Rect, ScrollArea, TextureHandle, Ui,
    load::SizedTexture, pos2, vec2,
};

use crate::media;
use crate::recovery::FoundFile;
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    BODY, HEADING, MARGIN, Palette, SMALL, colors, play_mark, regular, semibold, styled, title_bar,
};
use crate::ui::thumbnails;
use crate::ui::view::ViewMode;
use crate::ui::{Phase, ReclaimerApp};
use inspector::INSPECTOR_WIDTH;

impl ReclaimerApp {
    pub(in crate::ui) fn results_screen(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let side = MARGIN as i8;
        title_bar(ui);
        // Second, as on the first screen: egui flashes a red outline in debug
        // builds when what is in one place gets another id.
        egui::Panel::bottom("status")
            .frame(
                Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(side, 7)),
            )
            .show_inside(ui, |ui| self.status_bar(ui));

        egui::Panel::top("overview")
            .frame(
                Frame::NONE
                    .fill(palette.panel)
                    .inner_margin(Margin::symmetric(side, 14)),
            )
            .show_separator_line(false)
            .show_inside(ui, |ui| self.overview(ui));

        egui::Panel::top("toolbar")
            .frame(Frame::NONE.fill(palette.bg).inner_margin(Margin {
                left: side,
                right: side,
                top: 8,
                bottom: 0,
            }))
            .show_inside(ui, |ui| self.toolbar(ui));

        if let Some(index) = self.selected.filter(|&i| i < self.found.len()) {
            egui::Panel::right("inspector")
                .exact_size(INSPECTOR_WIDTH)
                .resizable(false)
                .frame(Frame::NONE.fill(palette.bg).inner_margin(Margin {
                    left: 20,
                    right: side,
                    top: 0,
                    bottom: 0,
                }))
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

    /// A photo or video's thumbnail filling `rect`, cropped to fit, or the
    /// file's icon on gray.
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
                    .uv(fill_uv(texture, rect.aspect_ratio()))
                    .corner_radius(CornerRadius::same(radius))
                    .paint_at(ui, rect);
                if media::is_video(&file.extension) {
                    play_mark(ui, rect);
                }
            }
            None if rect.height() < 40.0 => {
                let side = rect.height() * icon_scale;
                let icon = Rect::from_center_size(rect.center(), vec2(side, side));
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

/// "Intact" or "Partial", in the colour of its squares on the map.
fn state(complete: bool, palette: &Palette) -> (&'static str, egui::Color32) {
    if complete {
        ("Intact", palette.intact_text)
    } else {
        ("Partial", palette.partial_text)
    }
}

/// The middle part of a texture that has `aspect` (width / height).
fn fill_uv(texture: &TextureHandle, aspect: f32) -> Rect {
    let [width, height] = texture.size().map(|v| v as f32);
    let ratio = width / height / aspect;
    let (across, down) = if ratio > 1.0 {
        (1.0 / ratio, 1.0)
    } else {
        (1.0, ratio)
    };
    Rect::from_center_size(pos2(0.5, 0.5), vec2(across, down))
}

/// Icon + extension label, for files without a thumbnail.
fn file_glyph(ui: &Ui, rect: Rect, file: &FoundFile, scale: f32) {
    let palette = colors(ui.ctx());
    let side = rect.width().min(rect.height()) * scale;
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
