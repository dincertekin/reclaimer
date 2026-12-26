//! The app's icons, from Phosphor (<https://phosphoricons.com>, MIT), which
//! `theme::install` loads as a font: each icon is one character in it.
//! Plus the Reclaimer mark, which is the logo rather than an icon.

use eframe::egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Rect,
    vec2,
};
use egui_phosphor::regular as phosphor;
use std::sync::Arc;

use crate::recovery::Source;
use crate::source::drives::Drive;

/// The font family holding only the icons, so no text font can stand in
/// for one of their characters.
const FAMILY: &str = "icons";

/// Sort direction arrows, to put inside a label: text fonts may lack "↓".
pub const ARROW_DOWN: &str = phosphor::ARROW_DOWN;
pub const ARROW_UP: &str = phosphor::ARROW_UP;

/// Adds the icon font: as its own family, and last in the text fonts, so
/// labels can hold an icon. Its icons sit in Unicode's private use area, so
/// they never replace a letter. `theme::install` calls this first.
pub fn add_font(fonts: &mut FontDefinitions) {
    let font: FontData = egui_phosphor::Variant::Regular.font_data();
    fonts.font_data.insert(FAMILY.into(), Arc::new(font));
    fonts
        .families
        .insert(FontFamily::Name(FAMILY.into()), vec![FAMILY.into()]);
    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.push(FAMILY.into());
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Drive,
    Card,
    Phone,
    DiskImage,
    Photo,
    Film,
    Document,
    Archive,
    Database,
    Grid,
    List,
    Check,
    Shield,
    Lock,
}

impl Icon {
    pub fn for_source(source: &Source) -> Self {
        match source {
            Source::Drive(drive) => Self::for_drive(drive),
            Source::Phone(_) | Source::Backup(_) => Icon::Phone,
            Source::Image(_) => Icon::DiskImage,
        }
    }

    pub fn for_drive(drive: &Drive) -> Self {
        if drive.removable {
            Icon::Card
        } else {
            Icon::Drive
        }
    }

    /// The icon for a recovered file's extension.
    pub fn for_extension(ext: &str) -> Self {
        use crate::media::Category;
        match (ext, Category::from_ext(ext)) {
            (_, Category::Photos) => Icon::Photo,
            (_, Category::Media) => Icon::Film,
            ("zip" | "rar" | "7z" | "tar" | "gz", _) => Icon::Archive,
            ("sqlite" | "sqlite3" | "db", _) => Icon::Database,
            _ => Icon::Document,
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Icon::Drive => phosphor::HARD_DRIVE,
            Icon::Card => phosphor::SIM_CARD,
            Icon::Phone => phosphor::DEVICE_MOBILE,
            Icon::DiskImage => phosphor::DISC,
            Icon::Photo => phosphor::IMAGE,
            Icon::Film => phosphor::FILM_STRIP,
            Icon::Document => phosphor::FILE_TEXT,
            Icon::Archive => phosphor::FILE_ZIP,
            Icon::Database => phosphor::DATABASE,
            Icon::Grid => phosphor::SQUARES_FOUR,
            Icon::List => phosphor::LIST,
            Icon::Check => phosphor::CHECK,
            Icon::Shield => phosphor::SHIELD_CHECK,
            Icon::Lock => phosphor::LOCK_SIMPLE,
        }
    }
}

/// Draws `icon` filling the square `rect`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon.glyph(),
        FontId::new(rect.height(), FontFamily::Name(FAMILY.into())),
        color,
    );
}

/// The Reclaimer mark, as in the app icon (icons/make-icon.swift): three
/// blocks in place and a fourth, in the accent colour, sliding back.
pub fn logo(painter: &Painter, rect: Rect) {
    let palette = super::theme::colors(painter.ctx());
    // The icon script's units: blocks 204, gaps 56, the last block 60 out.
    let u = rect.width() / 524.0;
    let (block, step, shift) = (204.0 * u, 260.0 * u, 60.0 * u);
    let radius = CornerRadius::same((52.0 * u).round() as u8);
    for (col, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
        painter.rect_filled(
            Rect::from_min_size(rect.min + vec2(col * step, row * step), vec2(block, block)),
            radius,
            palette.text,
        );
    }
    let last = Rect::from_min_size(
        rect.min + vec2(step + shift, step + shift),
        vec2(block, block),
    );
    painter.rect_filled(last, radius, palette.accent);
}
