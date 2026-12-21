//! The whole visual language in one place, in the manner of a native
//! desktop utility: a gray sidebar beside the content area, the system's own
//! typeface, and one blue accent kept for what matters: the main action, the
//! current filter and the selection. Everything else is text colour and
//! grays. Light or dark follows the system.

use eframe::egui::{
    self, epaint::text::VariationCoords, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, FontTweak, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Theme, Ui, Vec2,
};
use std::sync::{Arc, OnceLock};

// ── Colour ─────────────────────────────────────────────────────────────────

/// Every colour the interface uses, named by what it's for, so the same
/// code draws both appearances.
pub struct Palette {
    /// The content area.
    pub bg:           Color32,
    pub text:         Color32,
    /// Secondary text: details, counts, column titles.
    pub text_2:       Color32,
    /// Tertiary text and disabled things.
    pub text_3:       Color32,
    /// Hairlines.
    pub line:         Color32,
    /// Fills: thumbnails, fields, secondary buttons.
    pub fill:         Color32,
    /// Fills under the pointer.
    pub hover:        Color32,
    /// Every other list row.
    pub zebra:        Color32,
    /// A control raised above a fill: the active segment of a switch.
    pub raised:       Color32,

    pub accent:       Color32,
    pub accent_hover: Color32,
    /// A selected card's fill.
    pub accent_soft:  Color32,
    /// Text on the accent.
    pub on_accent:    Color32,
    /// Secondary text on the accent.
    pub on_accent_2:  Color32,

    pub sidebar:      Color32,
    pub sidebar_line: Color32,
    /// Sidebar rows under the pointer, and the scanned source.
    pub sidebar_row:  Color32,

    /// Intact and Partial: green and amber that differ in lightness too.
    pub intact_bg:    Color32,
    pub intact_fg:    Color32,
    pub partial_bg:   Color32,
    pub partial_fg:   Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub static LIGHT: Palette = Palette {
    bg:           Color32::WHITE,
    text:         rgb(0x1D1D1F),
    text_2:       rgb(0x6E6E73),
    text_3:       rgb(0xAEAEB2),
    line:         rgb(0xE5E5EA),
    fill:         rgb(0xF5F5F7),
    hover:        rgb(0xEBEBF0),
    zebra:        rgb(0xF7F7F9),
    raised:       Color32::WHITE,
    accent:       rgb(0x0B5FCC),
    accent_hover: rgb(0x0951B0),
    accent_soft:  rgb(0xE6EFFC),
    on_accent:    Color32::WHITE,
    on_accent_2:  rgb(0xD6E4FA),
    sidebar:      rgb(0xF2F2F5),
    sidebar_line: rgb(0xDCDCE1),
    sidebar_row:  rgb(0xE3E3E8),
    intact_bg:    rgb(0xE3F1E6),
    intact_fg:    rgb(0x1F6B34),
    partial_bg:   rgb(0xFDECD8),
    partial_fg:   rgb(0x8A4B0F),
};

/// Not an inversion: surfaces get lighter as they come forward, the accent
/// brightens so it still stands out, and the badges keep their meaning.
pub static DARK: Palette = Palette {
    bg:           rgb(0x1E1E20),
    text:         rgb(0xF2F2F7),
    text_2:       rgb(0x98989F),
    text_3:       rgb(0x5E5E63),
    line:         rgb(0x38383C),
    fill:         rgb(0x2C2C2F),
    hover:        rgb(0x3A3A3D),
    zebra:        rgb(0x242426),
    raised:       rgb(0x5A5A5E),
    accent:       rgb(0x2F7DF6),
    accent_hover: rgb(0x4A8FF8),
    accent_soft:  rgb(0x1B2D4A),
    on_accent:    Color32::WHITE,
    on_accent_2:  rgb(0xD6E4FA),
    sidebar:      rgb(0x28282B),
    sidebar_line: rgb(0x3A3A3E),
    sidebar_row:  rgb(0x38383C),
    intact_bg:    rgb(0x1C3A25),
    intact_fg:    rgb(0x7FD49A),
    partial_bg:   rgb(0x44300F),
    partial_fg:   rgb(0xF2B866),
};

/// The palette for the appearance egui is drawing in right now.
pub fn colors(ctx: &egui::Context) -> &'static Palette {
    match ctx.theme() {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    }
}

// ── Space and shape ────────────────────────────────────────────────────────
pub const MARGIN: f32 = 32.0;
pub const RADIUS: u8 = 10;

/// macOS draws its window buttons over our content (seamless title bar).
pub const TITLEBAR: f32 = if cfg!(target_os = "macos") { 28.0 } else { 0.0 };

// ── Type ───────────────────────────────────────────────────────────────────
const SEMIBOLD: &str = "semibold";
/// Semibold for titles, where a variable font can draw at its display size.
const DISPLAY: &str = "display";
/// From this size up, text counts as a title.
const DISPLAY_SIZE: f32 = 20.0;

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    let family = if size >= DISPLAY_SIZE { DISPLAY } else { SEMIBOLD };
    FontId::new(size, FontFamily::Name(family.into()))
}

/// A typeface that may be installed with the operating system.
struct Typeface {
    regular:  &'static str,
    semibold: &'static str,
    /// A variable font draws every weight from one file: how to set its
    /// axes for regular, semibold and display text.
    variable: Option<Axes>,
}

struct Axes {
    regular:  f32,
    semibold: f32,
    /// Optical size for body text and for titles, if the font has that axis.
    opsz: Option<(f32, f32)>,
}

/// The system UI font, best first. Reading it from the system keeps the app
/// free of bundled font files and makes it look at home.
#[cfg(target_os = "macos")]
const TYPEFACES: &[Typeface] = &[Typeface {
    regular:  "/System/Library/Fonts/SFNS.ttf",
    semibold: "/System/Library/Fonts/SFNS.ttf",
    variable: Some(Axes { regular: 400.0, semibold: 590.0, opsz: Some((17.0, 28.0)) }),
}];

#[cfg(windows)]
const TYPEFACES: &[Typeface] = &[Typeface {
    regular:  r"C:\Windows\Fonts\segoeui.ttf",
    semibold: r"C:\Windows\Fonts\seguisb.ttf",
    variable: None,
}];

/// Linux has no one system font, so try the common ones, each where the
/// big distributions install it.
#[cfg(not(any(target_os = "macos", windows)))]
const TYPEFACES: &[Typeface] = &[
    // Ubuntu's desktop font since 23.10.
    Typeface {
        regular:  "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf",
        semibold: "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf",
        variable: Some(Axes { regular: 400.0, semibold: 600.0, opsz: None }),
    },
    Typeface { regular: "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf", semibold: "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf", variable: None },
    Typeface { regular: "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", semibold: "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf", variable: None },
    Typeface { regular: "/usr/share/fonts/noto/NotoSans-Regular.ttf", semibold: "/usr/share/fonts/noto/NotoSans-SemiBold.ttf", variable: None },
    Typeface { regular: "/usr/share/fonts/google-noto/NotoSans-Regular.ttf", semibold: "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf", variable: None },
    Typeface { regular: "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", semibold: "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", variable: None },
    Typeface { regular: "/usr/share/fonts/TTF/DejaVuSans.ttf", semibold: "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf", variable: None },
    Typeface { regular: "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf", semibold: "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf", variable: None },
];

/// The files of the first typeface found.
struct Loaded {
    face:     &'static Typeface,
    regular:  Vec<u8>,
    /// `None` when semibold comes from the regular file, or isn't installed.
    semibold: Option<Vec<u8>>,
}

/// The system fonts as (regular, semibold, display), or `None` to keep
/// egui's built-in font.
fn system_fonts() -> Option<[FontData; 3]> {
    // Read once and kept for the life of the program, so every FontData can
    // borrow the bytes instead of copying them: a reference into a `static`
    // is itself `'static`. (`install` runs again for every test window.)
    static LOADED: OnceLock<Option<Loaded>> = OnceLock::new();
    let loaded: &'static Loaded = LOADED
        .get_or_init(|| {
            TYPEFACES.iter().find_map(|face| {
                let regular = std::fs::read(face.regular).ok()?;
                let semibold = (face.semibold != face.regular).then(|| std::fs::read(face.semibold).ok()).flatten();
                Some(Loaded { face, regular, semibold })
            })
        })
        .as_ref()?;

    let regular: &'static [u8] = &loaded.regular;
    let semibold: &'static [u8] = loaded.semibold.as_deref().unwrap_or(regular);
    let at = |bytes: &'static [u8], wght: f32, opsz: Option<f32>| {
        let mut coords = VariationCoords::new([(b"wght", wght)]);
        if let Some(opsz) = opsz {
            coords.push(b"opsz", opsz);
        }
        FontData::from_static(bytes).tweak(FontTweak { coords, ..Default::default() })
    };
    Some(match &loaded.face.variable {
        Some(axes) => {
            let (text, display) = (axes.opsz.map(|o| o.0), axes.opsz.map(|o| o.1));
            [at(regular, axes.regular, text), at(semibold, axes.semibold, text), at(semibold, axes.semibold, display)]
        }
        None => [FontData::from_static(regular), FontData::from_static(semibold), FontData::from_static(semibold)],
    })
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    super::icons::add_font(&mut fonts);
    // egui's built-in fonts stay behind ours, for symbols ours may lack, and
    // as the whole font where no system font was found.
    let fallbacks = fonts.families[&FontFamily::Proportional].clone();
    let mut family = |name: &str, font: Option<FontData>| {
        let mut list = fallbacks.clone();
        if let Some(font) = font {
            fonts.font_data.insert(name.into(), Arc::new(font));
            list.insert(0, name.into());
        }
        fonts.families.insert(FontFamily::Name(name.into()), list.clone());
        list
    };
    let [regular, semi, display] = match system_fonts() {
        Some([r, s, d]) => [Some(r), Some(s), Some(d)],
        None => [None, None, None],
    };
    let proportional = family("system", regular);
    family(SEMIBOLD, semi);
    family(DISPLAY, display);
    fonts.families.insert(FontFamily::Proportional, proportional);
    ctx.set_fonts(fonts);

    // Follow the system's appearance. Where it can't be told, use light.
    ctx.options_mut(|o| o.fallback_theme = Theme::Light);
    ctx.set_theme(egui::ThemePreference::System);
    ctx.set_style_of(Theme::Light, style(Theme::Light, &LIGHT));
    ctx.set_style_of(Theme::Dark, style(Theme::Dark, &DARK));
}

fn style(theme: Theme, c: &Palette) -> egui::Style {
    let mut style = egui::Style { visuals: theme.default_visuals(), ..Default::default() };
    let v = &mut style.visuals;
    v.panel_fill = c.bg;
    v.window_fill = c.bg;
    v.extreme_bg_color = c.fill; // text field background
    v.override_text_color = Some(c.text);
    v.selection.bg_fill = c.accent_soft;
    v.selection.stroke = Stroke::new(1.0_f32, c.accent);
    v.text_cursor.stroke = Stroke::new(1.5_f32, c.text);
    v.text_edit_bg_color = Some(c.fill);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, c.line); // panel separators
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = CornerRadius::same(8);
        w.expansion = 0.0;
    }
    v.widgets.inactive.weak_bg_fill = c.fill; // menu buttons match the search field
    v.widgets.hovered.weak_bg_fill = c.hover;
    v.window_shadow = egui::Shadow::NONE;
    let shadow_alpha = if theme == Theme::Dark { 96 } else { 24 };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(shadow_alpha) };
    v.window_stroke = Stroke::new(1.0_f32, c.line);
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style
}

// ── Controls ───────────────────────────────────────────────────────────────

/// The one blue button per screen.
pub fn primary_button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool) -> Response {
    let c = colors(ui.ctx());
    let (fill, hover_fill, text) = if enabled { (c.accent, c.accent_hover, c.on_accent) } else { (c.line, c.line, c.text_3) };
    button(ui, label, size, enabled, fill, hover_fill, text)
}

/// Everything else.
pub fn secondary_button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool) -> Response {
    let c = colors(ui.ctx());
    button(ui, label, size, enabled, c.fill, c.hover, if enabled { c.text } else { c.text_3 })
}

fn button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool, fill: Color32, hover_fill: Color32, text: Color32) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let fill = if response.hovered() { hover_fill } else { fill };
    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), fill);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, semibold(14.0), text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}

const MENU_WIDTH: f32 = 196.0;

/// A row in a dropdown menu, macOS-style: a checkmark beside the current
/// choice, a soft highlight only under the pointer, room around the text.
pub fn menu_item(ui: &mut Ui, label: &str, checked: bool) -> Response {
    let c = colors(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(MENU_WIDTH, 30.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), c.hover);
    }
    if checked {
        let mark = Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(15.0));
        super::icons::paint(ui.painter(), mark, super::icons::Icon::Check, c.text);
    }
    ui.painter().text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, label, regular(14.0), c.text);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, checked, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A hairline between groups in a dropdown menu.
pub fn menu_separator(ui: &mut Ui) {
    let line = colors(ui.ctx()).line;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(MENU_WIDTH, 11.0), Sense::hover());
    ui.painter().hline(rect.shrink2(Vec2::new(8.0, 0.0)).x_range(), rect.center().y, Stroke::new(1.0_f32, line));
}

/// Inline text that acts like a link.
pub fn link(ui: &mut Ui, label: &str, size: f32) -> Response {
    let color = colors(ui.ctx()).text;
    let galley = ui.painter().layout_no_wrap(label.into(), semibold(size), color);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    ui.painter().galley(rect.min, galley, color);
    if response.hovered() {
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, color));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Single-line text cut off with "…" at `max_width`.
pub fn text_truncated(ui: &Ui, pos: Pos2, align: egui::Align2, text: &str, font: FontId, color: Color32, max_width: f32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    let galley = ui.painter().layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

/// A small rounded label: "Intact", "Partial".
pub fn badge(ui: &Ui, pos: Pos2, align: egui::Align2, text: &str, fill: Color32, color: Color32) -> Rect {
    let galley = ui.painter().layout_no_wrap(text.into(), semibold(11.0), color);
    let rect = align.anchor_size(pos, galley.size() + Vec2::new(16.0, 6.0));
    ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    ui.painter().galley(rect.min + Vec2::new(8.0, 3.0), galley, color);
    rect
}

/// A hairline outline, used for selection (accent) and hover (gray).
pub fn ring(ui: &Ui, rect: Rect, color: Color32, width: f32) {
    ui.painter().rect_stroke(rect, CornerRadius::same(RADIUS), Stroke::new(width, color), StrokeKind::Outside);
}
