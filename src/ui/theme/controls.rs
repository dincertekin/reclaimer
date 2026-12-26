//! Buttons, menu rows, links, badges: the controls every screen shares.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, vec2,
};

use super::{
    BODY, PLAY_FILL, PLAY_TRIANGLE, RADIUS, SMALL, TITLEBAR_HEIGHT, colors, regular, semibold,
};
use crate::ui::icons::{self, Icon};

/// The one blue button per screen.
pub fn primary_button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool) -> Response {
    let palette = colors(ui.ctx());
    let look = if enabled {
        ButtonLook {
            fill: palette.accent,
            hover: palette.accent_hover,
            outline: Color32::TRANSPARENT,
            text: palette.on_accent,
        }
    } else {
        ButtonLook {
            fill: palette.fill,
            hover: palette.fill,
            outline: Color32::TRANSPARENT,
            text: palette.text_tertiary,
        }
    };
    button(ui, label, size, enabled, look)
}

/// Everything else.
pub fn secondary_button(ui: &mut Ui, label: &str, size: Vec2) -> Response {
    let palette = colors(ui.ctx());
    let look = ButtonLook {
        fill: palette.bg,
        hover: palette.hover,
        outline: palette.outline,
        text: palette.text,
    };
    button(ui, label, size, true, look)
}

struct ButtonLook {
    fill: Color32,
    hover: Color32,
    outline: Color32,
    text: Color32,
}

fn button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool, look: ButtonLook) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let fill = if response.hovered() {
        look.hover
    } else {
        look.fill
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS),
        fill,
        Stroke::new(1.0_f32, look.outline),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        semibold(BODY),
        look.text,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// macOS draws its window buttons over our content, so the strip beside them
/// is ours to fill. Windows and Linux have a title bar of their own.
pub fn title_bar(ui: &mut Ui) {
    if TITLEBAR_HEIGHT == 0.0 {
        return;
    }
    const MARK: f32 = 13.0;
    const GAP: f32 = 7.0;
    let palette = colors(ui.ctx());
    egui::Panel::top("title-bar")
        .exact_size(TITLEBAR_HEIGHT)
        .frame(egui::Frame::NONE.fill(palette.bg))
        .show_inside(ui, |ui| {
            let bar = ui.max_rect();
            let name =
                ui.painter()
                    .layout_no_wrap("Reclaimer".to_owned(), semibold(SMALL), palette.text);
            let width = MARK + GAP + name.size().x;
            let mark = Rect::from_center_size(
                egui::pos2(bar.center().x - (width - MARK) / 2.0, bar.center().y),
                Vec2::splat(MARK),
            );
            icons::logo(ui.painter(), mark);
            let name_corner = mark.right_center() + vec2(GAP, -name.size().y / 2.0);
            ui.painter().galley(name_corner, name, palette.text);
        });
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
    let color = colors(ui.ctx()).intact_text;
    let text = egui::Label::new(styled(label, semibold(size), color));
    let response = ui.add(text.selectable(false).sense(Sense::click()));
    if response.hovered() {
        let rect = response.rect;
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

/// A few words on a small plate, to be readable on top of a picture.
pub fn tag(ui: &Ui, pos: Pos2, align: egui::Align2, text: &str, color: Color32) -> Rect {
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), semibold(SMALL), color);
    let rect = align.anchor_size(pos, galley.size() + Vec2::new(14.0, 6.0));
    let fill = colors(ui.ctx()).bg;
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter()
        .galley(rect.min + Vec2::new(7.0, 3.0), galley, color);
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
