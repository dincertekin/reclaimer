//! The gray sidebar both screens share: small section headings and rows
//! with an icon or a coloured dot, a label and an optional count.

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};

use super::icons::{self, Icon};
use super::theme::*;
use super::types::fmt_count;

pub const SIDEBAR_W: f32 = 232.0;

/// "Drives", "Show": small gray headings.
pub fn section_label(ui: &mut Ui, text: &str) {
    let c = colors(ui.ctx());
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(text).font(semibold(11.0)).color(c.text_2));
    });
    ui.add_space(2.0);
}

/// What sits before a row's label.
pub enum Lead {
    Icon(Icon),
    Dot(Color32),
}

#[derive(PartialEq)]
pub enum RowStyle {
    Plain,
    /// The current choice, in the accent.
    Active,
    /// The scanned source: shown, not clicked.
    Source,
    /// Shown, but can't be picked; its tooltip says why.
    Disabled,
}

pub fn sidebar_row(ui: &mut Ui, label: &str, count: Option<usize>, lead: Lead, style: RowStyle) -> egui::Response {
    let c = colors(ui.ctx());
    let clickable = matches!(style, RowStyle::Plain | RowStyle::Active);
    let sense = if clickable { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), sense);
    let active = style == RowStyle::Active;
    let enabled = style != RowStyle::Disabled;
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, active, label));

    let fill = match style {
        RowStyle::Active => Some(c.accent),
        RowStyle::Source => Some(c.sidebar_row),
        RowStyle::Plain if response.hovered() => Some(c.sidebar_row),
        RowStyle::Plain | RowStyle::Disabled => None,
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    }
    let (text, sub, icon) = match style {
        RowStyle::Active => (c.on_accent, c.on_accent_2, c.on_accent),
        RowStyle::Source => (c.text, c.text_2, c.accent),
        RowStyle::Plain => (c.text, c.text_2, c.text_2),
        RowStyle::Disabled => (c.text_3, c.text_3, c.text_3),
    };

    let lead_rect = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    match lead {
        Lead::Icon(kind) => icons::paint(ui.painter(), lead_rect, kind, icon),
        Lead::Dot(color) => {
            let dot = Rect::from_center_size(lead_rect.center(), vec2(12.0, 12.0));
            ui.painter().rect_filled(dot, CornerRadius::same(4), color);
            if active {
                ui.painter().rect_stroke(dot, CornerRadius::same(4), Stroke::new(1.5_f32, c.on_accent), egui::StrokeKind::Outside);
            }
        }
    }
    let font = if style == RowStyle::Source { semibold(13.0) } else { regular(13.0) };
    let count_w = match count {
        Some(count) => {
            let r = ui.painter().text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, fmt_count(count), regular(12.0), sub);
            r.width() + 8.0
        }
        None => 0.0,
    };
    let left = lead_rect.right() + 10.0;
    text_truncated(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER, label, font, text, rect.right() - 10.0 - count_w - left);
    if clickable { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}
