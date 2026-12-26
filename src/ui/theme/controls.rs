//! Buttons, menu rows, links, badges: the controls every screen shares.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, vec2,
};

use super::{BODY, PLAY_FILL, PLAY_TRIANGLE, RADIUS, SMALL, colors, regular, semibold};
use crate::ui::icons::{self, Icon};

/// The one blue button per screen.
pub fn primary_button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool) -> Response {
    let palette = colors(ui.ctx());
    let (fill, hover_fill, text) = if enabled {
        (palette.accent, palette.accent_hover, palette.on_accent)
    } else {
        (palette.line, palette.line, palette.text_tertiary)
    };
    button(ui, label, size, enabled, fill, hover_fill, text)
}

/// Everything else.
pub fn secondary_button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool) -> Response {
    let palette = colors(ui.ctx());
    button(
        ui,
        label,
        size,
        enabled,
        palette.fill,
        palette.hover,
        if enabled {
            palette.text
        } else {
            palette.text_tertiary
        },
    )
}

fn button(
    ui: &mut Ui,
    label: &str,
    size: Vec2,
    enabled: bool,
    fill: Color32,
    hover_fill: Color32,
    text: Color32,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let fill = if response.hovered() { hover_fill } else { fill };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        semibold(BODY),
        text,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

const MENU_WIDTH: f32 = 196.0;

/// A row in a dropdown menu, macOS-style: a checkmark beside the current
/// choice, a soft highlight only under the pointer, room around the text.
pub fn menu_item(ui: &mut Ui, label: &str, checked: bool) -> Response {
    let palette = colors(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(MENU_WIDTH, 30.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), palette.hover);
    }
    if checked {
        let mark = Rect::from_center_size(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            Vec2::splat(15.0),
        );
        icons::paint(ui.painter(), mark, Icon::Check, palette.text);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        regular(BODY),
        palette.text,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, checked, label)
    });
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A hairline between groups in a dropdown menu.
pub fn menu_separator(ui: &mut Ui) {
    let line = colors(ui.ctx()).line;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(MENU_WIDTH, 11.0), Sense::hover());
    ui.painter().hline(
        rect.shrink2(Vec2::new(8.0, 0.0)).x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, line),
    );
}

/// Inline text that acts like a link.
pub fn link(ui: &mut Ui, label: &str, size: f32) -> Response {
    let color = colors(ui.ctx()).text;
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), semibold(size), color);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    ui.painter().galley(rect.min, galley, color);
    if response.hovered() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, color));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Text in one font and colour, for a label.
pub fn styled(text: impl Into<String>, font: FontId, color: Color32) -> egui::RichText {
    egui::RichText::new(text).font(font).color(color)
}

/// Single-line text cut off with "…" at `max_width`.
pub fn text_truncated(
    ui: &Ui,
    pos: Pos2,
    align: egui::Align2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    let galley = ui.painter().layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

/// A small rounded label: "Intact", "Partial".
pub fn badge(
    ui: &Ui,
    pos: Pos2,
    align: egui::Align2,
    text: &str,
    fill: Color32,
    color: Color32,
) -> Rect {
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), semibold(SMALL), color);
    let rect = align.anchor_size(pos, galley.size() + Vec2::new(16.0, 6.0));
    ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    ui.painter()
        .galley(rect.min + Vec2::new(8.0, 3.0), galley, color);
    rect
}

/// A hairline outline, used for selection (accent) and hover (gray).
pub fn ring(ui: &Ui, rect: Rect, color: Color32, width: f32) {
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS),
        Stroke::new(width, color),
        StrokeKind::Outside,
    );
}

/// Marks the picture in `rect` as a video: a triangle in a dark circle, that
/// stands out on light and dark pictures alike.
pub fn play_mark(ui: &Ui, rect: Rect) {
    let radius = (rect.width().min(rect.height()) * 0.15).clamp(8.0, 26.0);
    let center = rect.center();
    ui.painter().circle_filled(center, radius, PLAY_FILL);
    // Its corners are equally far from the centre, so it looks centred.
    let reach = radius * 0.55;
    let corners = vec![
        center + vec2(reach, 0.0),
        center + vec2(-reach * 0.5, reach * 0.87),
        center + vec2(-reach * 0.5, -reach * 0.87),
    ];
    ui.painter()
        .add(Shape::convex_polygon(corners, PLAY_TRIANGLE, Stroke::NONE));
}
