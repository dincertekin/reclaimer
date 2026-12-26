//! The whole visual language in one place: white or near-black surfaces, the
//! system font in five sizes, and two colours that mean the same everywhere.
//! Blue is what came back whole, and what to press; amber is what came back in
//! part. Light or dark follows the system.

mod controls;
mod fonts;

pub use controls::{
    link, menu_item, menu_separator, play_mark, primary_button, ring, secondary_button, styled,
    tag, text_truncated, title_bar,
};
pub use fonts::{BODY, HEADING, HERO, SMALL, TITLE, regular, semibold};

use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme, Vec2};

/// Every colour the interface uses, named by what it's for, so the same
/// code draws both appearances.
pub struct Palette {
    /// The content area.
    pub bg: Color32,
    /// The band behind the map.
    pub panel: Color32,
    pub text: Color32,
    /// Secondary text: details, counts, column titles.
    pub text_secondary: Color32,
    /// Tertiary text and disabled things.
    pub text_tertiary: Color32,
    /// Hairlines.
    pub line: Color32,
    /// Outlines of cards and secondary buttons.
    pub outline: Color32,
    /// Fills: thumbnails, fields.
    pub fill: Color32,
    /// Fills under the pointer.
    pub hover: Color32,
    /// A control raised above a fill: the active segment of a switch.
    pub raised: Color32,

    pub accent: Color32,
    pub accent_hover: Color32,
    /// The selected row.
    pub accent_soft: Color32,
    /// Text on the accent.
    pub on_accent: Color32,

    /// Squares of the map. Blue and amber differ in lightness too, for people
    /// who can't tell them apart by hue.
    pub square_intact: Color32,
    pub square_partial: Color32,
    pub square_nothing: Color32,
    /// The outline of a square that isn't scanned yet.
    pub square_unscanned: Color32,
    /// "Intact" and "Partial" in words, and links: the squares' colours, dark
    /// or light enough to read.
    pub intact_text: Color32,
    pub partial_text: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub static LIGHT: Palette = Palette {
    bg: Color32::WHITE,
    panel: rgb(0xEEF0F3),
    text: rgb(0x14161A),
    text_secondary: rgb(0x5A606B),
    text_tertiary: rgb(0x9AA0AB),
    line: rgb(0xDFE2E7),
    outline: rgb(0xB9BFC9),
    fill: rgb(0xEEF0F3),
    hover: rgb(0xF4F5F7),
    raised: Color32::WHITE,
    accent: rgb(0x1F56D8),
    accent_hover: rgb(0x1846B4),
    accent_soft: rgb(0xE6EDFC),
    on_accent: Color32::WHITE,
    square_intact: rgb(0x1F56D8),
    square_partial: rgb(0xE08A00),
    square_nothing: rgb(0xD3D8DF),
    square_unscanned: rgb(0xB9BFC9),
    intact_text: rgb(0x1A4CC2),
    partial_text: rgb(0x8F5600),
};

/// Not an inversion: surfaces get lighter as they come forward, and the blue
/// and amber brighten so they still stand out.
pub static DARK: Palette = Palette {
    bg: rgb(0x16181C),
    panel: rgb(0x1F2227),
    text: rgb(0xF1F3F6),
    text_secondary: rgb(0xA3A9B4),
    text_tertiary: rgb(0x6B717C),
    line: rgb(0x2E3239),
    outline: rgb(0x474D58),
    fill: rgb(0x282C33),
    hover: rgb(0x20242A),
    raised: rgb(0x454B56),
    accent: rgb(0x2B66E8),
    accent_hover: rgb(0x3D76F2),
    accent_soft: rgb(0x1D2C4F),
    on_accent: Color32::WHITE,
    square_intact: rgb(0x5A8BFF),
    square_partial: rgb(0xF0A434),
    square_nothing: rgb(0x383D46),
    square_unscanned: rgb(0x4A505B),
    intact_text: rgb(0x8FB1FF),
    partial_text: rgb(0xF2B866),
};

/// The palette for the appearance egui is drawing in right now.
pub fn colors(ctx: &egui::Context) -> &'static Palette {
    match ctx.theme() {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    }
}

/// The play mark on a video. It sits on a picture, not on the interface, so
/// it's the same in both appearances.
pub const PLAY_FILL: Color32 = Color32::from_black_alpha(150);
pub const PLAY_TRIANGLE: Color32 = Color32::WHITE;

/// Between the window's edge and its content.
pub const MARGIN: f32 = 28.0;
pub const RADIUS: u8 = 6;

/// macOS draws its window buttons over our content (seamless title bar).
pub const TITLEBAR_HEIGHT: f32 = if cfg!(target_os = "macos") { 28.0 } else { 0.0 };

/// Sets up the fonts and both appearances. Call once, before the first frame.
pub fn install(ctx: &egui::Context) {
    fonts::install(ctx);

    // Follow the system's appearance. Where it can't be told, use light.
    ctx.options_mut(|o| o.fallback_theme = Theme::Light);
    ctx.set_theme(egui::ThemePreference::System);
    ctx.set_style_of(Theme::Light, style(Theme::Light, &LIGHT));
    ctx.set_style_of(Theme::Dark, style(Theme::Dark, &DARK));
}

fn style(theme: Theme, palette: &Palette) -> egui::Style {
    let mut style = egui::Style {
        visuals: theme.default_visuals(),
        ..Default::default()
    };
    let v = &mut style.visuals;
    v.panel_fill = palette.bg;
    v.window_fill = palette.bg;
    v.extreme_bg_color = palette.fill; // text field background
    v.override_text_color = Some(palette.text);
    v.selection.bg_fill = palette.accent_soft;
    v.selection.stroke = Stroke::new(1.0_f32, palette.accent);
    v.text_cursor.stroke = Stroke::new(1.5_f32, palette.text);
    v.text_edit_bg_color = Some(palette.fill);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.line); // panel separators
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = CornerRadius::same(RADIUS);
        w.expansion = 0.0;
    }
    v.widgets.inactive.weak_bg_fill = palette.fill; // menu buttons match the search field
    v.widgets.hovered.weak_bg_fill = palette.hover;
    v.window_shadow = egui::Shadow::NONE;
    let shadow_alpha = if theme == Theme::Dark { 96 } else { 24 };
    v.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha),
    };
    v.window_stroke = Stroke::new(1.0_f32, palette.line);
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    // A debug check that outlines a widget in red when another one takes its
    // place. Scrolling by whole rows does exactly that, so lists would flash.
    #[cfg(debug_assertions)]
    {
        style.debug.warn_if_rect_changes_id = false;
    }
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style
}
