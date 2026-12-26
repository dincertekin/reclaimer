//! The whole visual language in one place, in the manner of a native
//! desktop utility: a gray sidebar beside the content area, one very legible
//! typeface in five sizes, and one blue accent kept for what matters: the main
//! action, the current filter and the selection. Everything else is text colour and
//! grays. Light or dark follows the system.

mod controls;
mod fonts;

pub use controls::{
    badge, link, menu_item, menu_separator, play_mark, primary_button, ring, secondary_button,
    styled, text_truncated,
};
pub use fonts::{BODY, HEADING, HERO, SMALL, TITLE, regular, semibold};

use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme, Vec2};

/// Every colour the interface uses, named by what it's for, so the same
/// code draws both appearances.
pub struct Palette {
    /// The content area.
    pub bg: Color32,
    pub text: Color32,
    /// Secondary text: details, counts, column titles.
    pub text_secondary: Color32,
    /// Tertiary text and disabled things.
    pub text_tertiary: Color32,
    /// Hairlines.
    pub line: Color32,
    /// Fills: thumbnails, fields, secondary buttons.
    pub fill: Color32,
    /// Fills under the pointer.
    pub hover: Color32,
    /// Every other list row.
    pub zebra: Color32,
    /// A control raised above a fill: the active segment of a switch.
    pub raised: Color32,

    pub accent: Color32,
    pub accent_hover: Color32,
    /// A selected card's fill.
    pub accent_soft: Color32,
    /// Text on the accent.
    pub on_accent: Color32,
    /// Secondary text on the accent.
    pub on_accent_secondary: Color32,

    pub sidebar: Color32,
    pub sidebar_line: Color32,
    /// Sidebar rows under the pointer, and the scanned source.
    pub sidebar_row: Color32,

    /// Intact and Partial: green and amber that differ in lightness too.
    pub intact_bg: Color32,
    pub intact_fg: Color32,
    pub partial_bg: Color32,
    pub partial_fg: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub static LIGHT: Palette = Palette {
    bg: Color32::WHITE,
    text: rgb(0x1D1D1F),
    text_secondary: rgb(0x6E6E73),
    text_tertiary: rgb(0xAEAEB2),
    line: rgb(0xE5E5EA),
    fill: rgb(0xF5F5F7),
    hover: rgb(0xEBEBF0),
    zebra: rgb(0xF7F7F9),
    raised: Color32::WHITE,
    accent: rgb(0x0B5FCC),
    accent_hover: rgb(0x0951B0),
    accent_soft: rgb(0xE6EFFC),
    on_accent: Color32::WHITE,
    on_accent_secondary: rgb(0xD6E4FA),
    sidebar: rgb(0xF2F2F5),
    sidebar_line: rgb(0xDCDCE1),
    sidebar_row: rgb(0xE3E3E8),
    intact_bg: rgb(0xE3F1E6),
    intact_fg: rgb(0x1F6B34),
    partial_bg: rgb(0xFDECD8),
    partial_fg: rgb(0x8A4B0F),
};

/// Not an inversion: surfaces get lighter as they come forward, the accent
/// brightens so it still stands out, and the badges keep their meaning.
pub static DARK: Palette = Palette {
    bg: rgb(0x1E1E20),
    text: rgb(0xF2F2F7),
    text_secondary: rgb(0x98989F),
    text_tertiary: rgb(0x5E5E63),
    line: rgb(0x38383C),
    fill: rgb(0x2C2C2F),
    hover: rgb(0x3A3A3D),
    zebra: rgb(0x242426),
    raised: rgb(0x5A5A5E),
    accent: rgb(0x2F7DF6),
    accent_hover: rgb(0x4A8FF8),
    accent_soft: rgb(0x1B2D4A),
    on_accent: Color32::WHITE,
    on_accent_secondary: rgb(0xD6E4FA),
    sidebar: rgb(0x28282B),
    sidebar_line: rgb(0x3A3A3E),
    sidebar_row: rgb(0x38383C),
    intact_bg: rgb(0x1C3A25),
    intact_fg: rgb(0x7FD49A),
    partial_bg: rgb(0x44300F),
    partial_fg: rgb(0xF2B866),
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

pub const MARGIN: f32 = 32.0;
pub const RADIUS: u8 = 10;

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
        w.corner_radius = CornerRadius::same(8);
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
