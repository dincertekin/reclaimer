//! The results screen, laid out like a desktop utility: a sidebar with the
//! scanned source, the filters and the scan's progress; a toolbar; the files
//! as a list with columns (or a grid of thumbnails); a status bar; and an
//! inspector that opens when a file is selected. Files appear while the scan
//! runs.

use eframe::egui::{
    self, load::SizedTexture, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout,
    Margin, Rect, ScrollArea, Sense, Stroke, TextureHandle, Ui,
};

use super::icons::{self, Icon};
use super::sidebar::{section_label, sidebar_row, Lead, RowStyle, SIDEBAR_W};
use super::theme::*;
use super::types::*;
use super::ReclaimerApp;

const INSPECTOR_W: f32 = 300.0;
/// Space between the content area's edge and its text.
const PAD: f32 = 16.0;

const ROW_H: f32 = 40.0;
const ROW_THUMB: u32 = 96;
const TILE_MIN: f32 = 150.0;
const TILE_GAP: f32 = 16.0;
const TILE_TEXT: f32 = 46.0; // name + detail under each thumbnail
const GRID_THUMB: u32 = 320;
const PREVIEW: u32 = 720;

/// The list's columns. The name takes what the others leave.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Thumb,
    Name,
    Kind,
    Folder,
    Date,
    Size,
    State,
}

impl Column {
    fn title(self) -> &'static str {
        match self {
            Column::Thumb | Column::State => "",
            Column::Name => "Name",
            Column::Kind => "Kind",
            Column::Folder => "Was in",
            Column::Date => "Date Modified",
            Column::Size => "Size",
        }
    }

    fn sort_key(self) -> Option<SortKey> {
        match self {
            Column::Name => Some(SortKey::Name),
            Column::Kind => Some(SortKey::Kind),
            Column::Date => Some(SortKey::Date),
            Column::Size => Some(SortKey::Size),
            _ => None,
        }
    }

    /// Which columns fit in `width`, and how wide each is. Kind, then the
    /// folder, then the date give way first when the window is narrow.
    fn layout(width: f32) -> Vec<(Column, f32)> {
        let mut fixed = vec![(Column::Kind, 80.0), (Column::Folder, 160.0), (Column::Date, 150.0), (Column::Size, 72.0), (Column::State, 76.0)];
        let used = |fixed: &[(Column, f32)]| 2.0 * PAD + 40.0 + fixed.iter().map(|c| c.1).sum::<f32>();
        for optional in [Column::Kind, Column::Folder, Column::Date] {
            if width - used(&fixed) >= 170.0 {
                break;
            }
            fixed.retain(|c| c.0 != optional);
        }
        let name = (width - used(&fixed)).max(120.0);
        [vec![(Column::Thumb, 40.0), (Column::Name, name)], fixed].concat()
    }
}

impl ReclaimerApp {
    pub(super) fn results_screen(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        egui::Panel::left("sidebar")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(Frame::NONE.fill(c.sidebar))
            .show_inside(ui, |ui| self.sidebar(ui));

        egui::Panel::top("toolbar")
            .frame(Frame::NONE.fill(c.bg).inner_margin(Margin { left: 16, right: 16, top: (TITLEBAR + 10.0) as i8, bottom: 10 }))
            .show_inside(ui, |ui| self.toolbar(ui));

        egui::Panel::bottom("status")
            .frame(Frame::NONE.fill(c.bg).inner_margin(Margin::symmetric(16, 7)))
            .show_inside(ui, |ui| self.status_bar(ui));

        if let Some(idx) = self.selected.filter(|&i| i < self.found.len()) {
            egui::Panel::right("inspector")
                .exact_size(INSPECTOR_W)
                .resizable(false)
                .frame(Frame::NONE.fill(c.bg).inner_margin(Margin::symmetric(20, 0)))
                .show_inside(ui, |ui| {
                    // Scrolls when the window is short, so the buttons stay reachable.
                    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        ui.add_space(16.0);
                        self.inspector(ui, idx);
                        ui.add_space(20.0);
                    });
                });
        }

        egui::CentralPanel::default().frame(Frame::NONE.fill(c.bg)).show_inside(ui, |ui| match self.view_mode {
            ViewMode::List => self.list(ui),
            ViewMode::Grid => self.grid(ui),
        });
    }

    // ── Sidebar ────────────────────────────────────────────────────────────

    fn sidebar(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("scan-card")
            .frame(Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 12 }))
            .show_separator_line(false)
            .show_inside(ui, |ui| self.scan_card(ui));

        egui::CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin { left: 10, right: 10, top: (TITLEBAR + 14.0) as i8, bottom: 0 }))
            .show_inside(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    section_label(ui, "Scanned");
                    if let Some(source) = &self.source {
                        let icon = match source {
                            Source::Drive(d) if d.removable => Icon::Card,
                            Source::Drive(_) => Icon::Drive,
                            Source::Phone(_) | Source::Backup(_) => Icon::Phone,
                            Source::Image(_) => Icon::DiskImage,
                        };
                        sidebar_row(ui, &source.name(), None, Lead::Icon(icon), RowStyle::Source);
                    }

                    ui.add_space(14.0);
                    section_label(ui, "Show");
                    let mut choice = None;
                    for filter in std::iter::once(Filter::All).chain(Category::ALL.map(Filter::Category)).chain([Filter::RecentlyDeleted]) {
                        let count = self.count(filter);
                        let active = self.filter == filter;
                        // Hide empty ones: fewer, more meaningful choices.
                        if count == 0 && !active && filter != Filter::All {
                            continue;
                        }
                        let style = if active { RowStyle::Active } else { RowStyle::Plain };
                        if sidebar_row(ui, filter_label(filter), Some(count), Lead::Dot(filter_color(filter)), style).clicked() {
                            choice = Some(filter);
                        }
                    }
                    if let Some(filter) = choice {
                        self.filter = filter;
                        self.selected = None;
                    }
                });
            });
    }

    /// Progress while scanning, a summary when done, and what to do next.
    fn scan_card(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let scanning = self.phase == Phase::Scanning;
        let n = self.found.len();
        let (done, total) = self.progress;
        let fraction = if total > 0 { done as f64 / total as f64 } else { 0.0 };

        Frame::NONE
            .fill(c.bg)
            .stroke(Stroke::new(1.0_f32, c.sidebar_line))
            .corner_radius(CornerRadius::same(RADIUS))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                let title = match (scanning, self.stopped) {
                    (true, _) => "Scanning\u{2026}",
                    (false, true) => "Scan stopped",
                    (false, false) => "Scan complete",
                };
                ui.label(egui::RichText::new(title).font(semibold(13.0)).color(c.text));

                let shown = if scanning || self.stopped { fraction as f32 } else { 1.0 };
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(2), c.line);
                let filled = Rect::from_min_size(bar.min, vec2(bar.width() * shown.clamp(0.0, 1.0), bar.height()));
                ui.painter().rect_filled(filled, CornerRadius::same(2), c.accent);

                let detail = if scanning && done == 0 && !self.stage.is_empty() {
                    // Reading the filesystem: there is no percentage yet.
                    format!("{}  \u{00B7}  {} found", self.stage, fmt_count(n))
                } else if scanning {
                    let mut parts = vec![format!("{} found", fmt_count(n)), format!("{:.0}%", fraction * 100.0)];
                    let elapsed = self.started.elapsed().as_secs_f64();
                    if elapsed > 3.0 && fraction > 0.0 {
                        parts.push(fmt_remaining(elapsed / fraction - elapsed));
                    }
                    parts.join("  \u{00B7}  ")
                } else if n == 0 {
                    "No files found".into()
                } else {
                    plural(n, "file recovered", "files recovered")
                };
                ui.label(egui::RichText::new(detail).font(regular(12.0)).color(c.text_2));
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(egui::RichText::new(error).font(regular(12.0)).color(c.text)).wrap());
                }

                ui.add_space(2.0);
                let width = ui.available_width();
                if scanning {
                    if secondary_button(ui, "Stop", vec2(width, 30.0), true).clicked() {
                        self.stop_scan();
                    }
                } else if secondary_button(ui, "New Scan", vec2(width, 30.0), true).clicked() {
                    self.new_scan();
                }
            });
    }

    // ── Toolbar and status bar ─────────────────────────────────────────────

    fn toolbar(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let n = self.found.len();
        let scanning = self.phase == Phase::Scanning;
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            let title = if n == 0 && scanning {
                format!("Scanning {}", self.source.as_ref().map(Source::name).unwrap_or_default())
            } else {
                filter_label(self.filter).to_string()
            };
            ui.label(egui::RichText::new(title).font(semibold(15.0)).color(c.text));
            if n > 0 {
                let items = plural(self.visible_files().len(), "item", "items");
                ui.label(egui::RichText::new(items).font(regular(13.0)).color(c.text_2));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(folder) = self.scan_folder.clone().filter(|_| n > 0) {
                    let label = format!("Show in {FILE_MANAGER}");
                    let w = ui.painter().layout_no_wrap(label.clone(), semibold(14.0), c.on_accent).size().x + 32.0;
                    if primary_button(ui, &label, vec2(w, 32.0), true).clicked() {
                        let _ = open::that(folder);
                    }
                }
                if n > 0 {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Search")
                            .font(regular(13.0))
                            .desired_width(180.0)
                            .margin(Margin::symmetric(10, 6)),
                    );
                    self.view_switch(ui);
                    if self.view_mode == ViewMode::Grid {
                        self.sort_menu(ui);
                    }
                }
            });
        });
    }

    /// Grid | List, as a segmented control.
    fn view_switch(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(68.0, 28.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(8), c.hover);
        for (i, (mode, icon, label)) in [(ViewMode::Grid, Icon::Grid, "Grid view"), (ViewMode::List, Icon::List, "List view")].into_iter().enumerate() {
            let segment = Rect::from_min_size(rect.min + vec2(2.0 + 32.0 * i as f32, 2.0), vec2(32.0, 24.0));
            let response = ui.interact(segment, ui.id().with(label), Sense::click());
            let active = self.view_mode == mode;
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label));
            if active {
                ui.painter().rect_filled(segment, CornerRadius::same(6), c.raised);
                ui.painter().rect_stroke(segment, CornerRadius::same(6), Stroke::new(1.0_f32, c.line), egui::StrokeKind::Inside);
            }
            let color = if active || response.hovered() { c.text } else { c.text_2 };
            icons::paint(ui.painter(), Rect::from_center_size(segment.center(), vec2(16.0, 16.0)), icon, color);
            if response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label).clicked() {
                self.view_mode = mode;
            }
        }
    }

    /// "Date Modified ↓": a Finder-style menu, for the grid, which has no
    /// column headers to click.
    fn sort_menu(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let (ascending, descending) = self.sort.key.directions();
        let arrow = if self.sort.descending { icons::ARROW_DOWN } else { icons::ARROW_UP };
        let label = egui::RichText::new(format!("{}  {arrow}", self.sort.key.label())).font(semibold(13.0)).color(c.text_2);
        let response = ui.menu_button(label, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for key in SortKey::ALL {
                if menu_item(ui, key.label(), self.sort.key == key).clicked() {
                    self.sort = Sort::by(key);
                    ui.close();
                }
            }
            menu_separator(ui);
            for (text, descending) in [(ascending, false), (descending, true)] {
                if menu_item(ui, text, self.sort.descending == descending).clicked() {
                    self.sort.descending = descending;
                    ui.close();
                }
            }
        });
        response.response.on_hover_text("Sort");
    }

    fn status_bar(&self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let visible = self.visible_files();
        let size: u64 = visible.iter().map(|&i| self.found[i].size).sum();
        ui.horizontal(|ui| {
            let summary = format!("{}  \u{00B7}  {}", plural(visible.len(), "item", "items"), fmt_size(size));
            ui.label(egui::RichText::new(summary).font(regular(12.0)).color(c.text_2));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(folder) = &self.scan_folder {
                    let saved = format!("Saved to {}", pretty_path(folder));
                    ui.label(egui::RichText::new(saved).font(regular(12.0)).color(c.text_2));
                }
            });
        });
    }

    // ── List ───────────────────────────────────────────────────────────────

    fn list(&mut self, ui: &mut Ui) {
        let visible = self.visible_files();
        if visible.is_empty() {
            self.empty_state(ui);
            return;
        }
        let width = ui.available_width();
        let columns = Column::layout(width);

        let (header, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        self.list_header(ui, header, &columns);

        let mut clicked = None;
        let mut opened = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW_H, visible.len(), |ui, range| {
            for i in range {
                let idx = visible[i];
                let response = self.list_row(ui, idx, i, &columns, width);
                if response.double_clicked() {
                    opened = Some(idx);
                } else if response.clicked() {
                    clicked = Some(idx);
                }
            }
        });
        self.after_click(clicked, opened);
    }

    /// Column titles; clicking one sorts by it, clicking again reverses.
    fn list_header(&mut self, ui: &mut Ui, rect: Rect, columns: &[(Column, f32)]) {
        let c = colors(ui.ctx());
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, c.line));
        let mut x = rect.left() + PAD;
        for &(column, w) in columns {
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
            x += w;
            let Some(key) = column.sort_key() else { continue };
            let active = self.sort.key == key;
            let arrow = match (active, self.sort.descending) {
                (false, _) => "",
                (true, true) => icons::ARROW_DOWN,
                (true, false) => icons::ARROW_UP,
            };
            let response = ui.interact(cell, ui.id().with(("column", column.title())), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Sort by {}", column.title())));
            let color = if active || response.hovered() { c.text } else { c.text_2 };
            let text = if arrow.is_empty() { column.title().to_string() } else { format!("{}  {arrow}", column.title()) };
            text_truncated(ui, cell.left_center(), Align2::LEFT_CENTER, &text, semibold(12.0), color, w - 8.0);
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                if active {
                    self.sort.descending = !self.sort.descending;
                } else {
                    self.sort = Sort::by(key);
                }
            }
        }
    }

    fn list_row(&mut self, ui: &mut Ui, idx: usize, position: usize, columns: &[(Column, f32)], width: f32) -> egui::Response {
        let c = colors(ui.ctx());
        let file = self.found[idx].clone();
        let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
        let selected = self.selected == Some(idx);
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &file.filename));

        let fill = if selected {
            c.accent
        } else if response.hovered() {
            c.hover
        } else if position % 2 == 1 {
            c.zebra
        } else {
            c.bg
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
        let (text, sub) = if selected { (c.on_accent, c.on_accent_2) } else { (c.text, c.text_2) };

        let mut x = rect.left() + PAD;
        for &(column, w) in columns {
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, ROW_H));
            x += w;
            let at = cell.left_center();
            let room = w - 12.0;
            match column {
                Column::Thumb => {
                    let square = Rect::from_min_size(at - vec2(0.0, 13.0), vec2(26.0, 26.0));
                    self.thumbnail(ui, square, &file, ROW_THUMB, 5, 0.6);
                }
                Column::Name => {
                    text_truncated(ui, at, Align2::LEFT_CENTER, &file.filename, regular(13.0), text, room);
                }
                Column::Kind => {
                    text_truncated(ui, at, Align2::LEFT_CENTER, &file.kind, regular(13.0), sub, room);
                }
                Column::Folder => {
                    let folder = file.folder.as_deref().unwrap_or("Found by content");
                    text_truncated(ui, at, Align2::LEFT_CENTER, folder, regular(13.0), sub, room);
                }
                Column::Date => {
                    let date = file.modified.map(fmt_date).unwrap_or_else(|| "\u{2014}".into());
                    text_truncated(ui, at, Align2::LEFT_CENTER, &date, regular(13.0), sub, room);
                }
                Column::Size => {
                    text_truncated(ui, at, Align2::LEFT_CENTER, &fmt_size(file.size), regular(13.0), sub, room);
                }
                Column::State => {
                    let (label, bg, fg) = state_badge(file.complete, c);
                    let (bg, fg) = if selected { (Color32::from_white_alpha(56), c.on_accent) } else { (bg, fg) };
                    badge(ui, at, Align2::LEFT_CENTER, label, bg, fg);
                }
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    // ── Grid ───────────────────────────────────────────────────────────────

    fn grid(&mut self, ui: &mut Ui) {
        let visible = self.visible_files();
        if visible.is_empty() {
            self.empty_state(ui);
            return;
        }

        ui.add_space(PAD);
        let pad = PAD + 4.0;
        let width = ui.available_width() - 2.0 * pad;
        let per_row = (((width + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor() as usize).max(1);
        let tile_w = (width - TILE_GAP * (per_row - 1) as f32) / per_row as f32;
        let rows = visible.len().div_ceil(per_row);

        let mut clicked = None;
        let mut opened = None;
        ui.spacing_mut().item_spacing.y = TILE_GAP;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, tile_w + TILE_TEXT, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = TILE_GAP;
                    ui.add_space(pad);
                    for &idx in visible.iter().skip(row * per_row).take(per_row) {
                        let response = self.tile(ui, idx, tile_w);
                        if response.double_clicked() {
                            opened = Some(idx);
                        } else if response.clicked() {
                            clicked = Some(idx);
                        }
                    }
                });
            }
        });
        self.after_click(clicked, opened);
    }

    fn tile(&mut self, ui: &mut Ui, idx: usize, w: f32) -> egui::Response {
        let c = colors(ui.ctx());
        let file = self.found[idx].clone();
        let (rect, response) = ui.allocate_exact_size(vec2(w, w + TILE_TEXT), Sense::click());
        let selected = self.selected == Some(idx);
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &file.filename));
        let thumb_rect = Rect::from_min_size(rect.min, vec2(w, w));
        self.thumbnail(ui, thumb_rect, &file, GRID_THUMB, RADIUS, 0.28);

        if selected {
            ring(ui, thumb_rect, c.accent, 3.0);
        } else if response.hovered() {
            ring(ui, thumb_rect, c.text_3, 1.0);
        }
        if !file.complete {
            let (label, bg, fg) = state_badge(false, c);
            badge(ui, thumb_rect.left_top() + vec2(8.0, 8.0), Align2::LEFT_TOP, label, bg, fg);
        }

        let text_top = thumb_rect.left_bottom() + vec2(2.0, 8.0);
        text_truncated(ui, text_top, Align2::LEFT_TOP, &file.filename, regular(13.0), c.text, w - 4.0);
        let detail = match file.modified {
            Some(date) => format!("{} \u{00B7} {}", fmt_day(date), fmt_size(file.size)),
            None => fmt_size(file.size),
        };
        text_truncated(ui, text_top + vec2(0.0, 19.0), Align2::LEFT_TOP, &detail, regular(12.0), c.text_2, w - 4.0);

        response.on_hover_cursor(CursorIcon::PointingHand)
    }

    /// A photo's thumbnail filling `rect` (cropped to fit, like Photos), or
    /// the file's icon on a gray square.
    fn thumbnail(&mut self, ui: &Ui, rect: Rect, file: &FoundFile, size: u32, radius: u8, icon_scale: f32) {
        let c = colors(ui.ctx());
        ui.painter().rect_filled(rect, CornerRadius::same(radius), c.fill);
        let texture = (file.category == Category::Photos).then(|| self.thumbs.get(&file.path, size)).flatten();
        match texture {
            Some(texture) => {
                egui::Image::from_texture(SizedTexture::from_handle(texture))
                    .uv(fill_uv(texture))
                    .corner_radius(CornerRadius::same(radius))
                    .paint_at(ui, rect);
            }
            None if rect.width() < 40.0 => {
                let icon = Rect::from_center_size(rect.center(), rect.size() * icon_scale);
                icons::paint(ui.painter(), icon, Icon::for_extension(&file.extension), c.text_2);
            }
            None => file_glyph(ui, rect, file, icon_scale),
        }
    }

    fn after_click(&mut self, clicked: Option<usize>, opened: Option<usize>) {
        if let Some(idx) = clicked {
            self.selected = if self.selected == Some(idx) { None } else { Some(idx) };
        }
        if let Some(idx) = opened {
            self.open_file(idx);
        }
    }

    fn empty_state(&self, ui: &mut Ui) {
        let c = colors(ui.ctx());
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
            ui.label(egui::RichText::new(title).font(semibold(17.0)).color(c.text));
            if !hint.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(hint).font(regular(14.0)).color(c.text_2));
            }
        });
    }

    // ── Inspector ──────────────────────────────────────────────────────────

    fn inspector(&mut self, ui: &mut Ui, idx: usize) {
        let c = colors(ui.ctx());
        let file = self.found[idx].clone();
        let width = ui.available_width();

        let (preview, _) = ui.allocate_exact_size(vec2(width, width * 0.66), Sense::hover());
        ui.painter().rect_filled(preview, CornerRadius::same(RADIUS), c.fill);
        let texture = (file.category == Category::Photos).then(|| self.thumbs.get(&file.path, PREVIEW)).flatten();
        match texture {
            Some(texture) => {
                // Show the whole picture, letterboxed.
                let [tw, th] = texture.size().map(|v| v as f32);
                let scale = (preview.width() / tw).min(preview.height() / th);
                let fit = Rect::from_center_size(preview.center(), vec2(tw, th) * scale);
                egui::Image::from_texture(SizedTexture::from_handle(texture))
                    .corner_radius(CornerRadius::same(RADIUS))
                    .paint_at(ui, fit);
            }
            None => file_glyph(ui, preview, &file, 0.3),
        }

        ui.add_space(14.0);
        ui.add(egui::Label::new(egui::RichText::new(&file.filename).font(semibold(16.0)).color(c.text)).wrap());
        let (label, bg, fg) = state_badge(file.complete, c);
        let (badge_rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        badge(ui, badge_rect.left_center(), Align2::LEFT_CENTER, label, bg, fg);
        ui.add_space(10.0);

        let mut rows = vec![("Kind", file.kind.clone())];
        if let Some(folder) = &file.folder {
            rows.push(("Was in", folder.clone()));
        }
        if file.recently_deleted {
            rows.push(("Album", "Recently Deleted".into()));
        }
        if let Some(modified) = file.modified {
            rows.push(("Modified", fmt_date(modified)));
        }
        rows.push(("Size", format!("{} bytes", fmt_count(file.size as usize))));
        if let Some(offset) = file.offset {
            rows.push(("Found at", format!("0x{offset:08X}")));
        }
        for (label, value) in rows {
            let (row, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
            ui.painter().hline(row.x_range(), row.top(), Stroke::new(1.0_f32, c.line));
            let label_rect = ui.painter().text(row.left_center(), Align2::LEFT_CENTER, label, regular(13.0), c.text_2);
            let room = width - label_rect.width() - 16.0;
            text_truncated(ui, row.right_center(), Align2::RIGHT_CENTER, &value, regular(13.0), c.text, room);
        }
        if !file.complete {
            ui.add_space(8.0);
            let why = if file.folder.is_some() {
                "Some of this file\u{2019}s space has been reused since it was deleted. It may open with pieces missing."
            } else {
                "Only part of this file was found. It may open with pieces missing."
            };
            ui.label(egui::RichText::new(why).font(regular(12.0)).color(c.text_2));
        }

        ui.add_space(18.0);
        if primary_button(ui, "Open", vec2(width, 34.0), true).clicked() {
            self.open_file(idx);
        }
        ui.add_space(2.0);
        if secondary_button(ui, &format!("Show in {FILE_MANAGER}"), vec2(width, 34.0), true).clicked() {
            reveal(&file.path);
        }
    }
}

fn filter_label(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "All Files",
        Filter::Category(c) => c.label(),
        Filter::RecentlyDeleted => "Recently Deleted",
    }
}

/// Each filter's marker in the sidebar.
fn filter_color(filter: Filter) -> Color32 {
    match filter {
        Filter::All => Color32::from_rgb(0x8E, 0x8E, 0x93),
        Filter::Category(Category::Photos) => Color32::from_rgb(0xE0, 0xA3, 0x3A),
        Filter::Category(Category::Media) => Color32::from_rgb(0xC2, 0x5C, 0x8A),
        Filter::Category(Category::Documents) => Color32::from_rgb(0x4F, 0x8F, 0xD6),
        Filter::Category(Category::Other) => Color32::from_rgb(0xAE, 0xAE, 0xB2),
        Filter::RecentlyDeleted => Color32::from_rgb(0xD0, 0x57, 0x4A),
    }
}

/// ("Intact" or "Partial", fill, text colour).
fn state_badge(complete: bool, c: &Palette) -> (&'static str, Color32, Color32) {
    if complete { ("Intact", c.intact_bg, c.intact_fg) } else { ("Partial", c.partial_bg, c.partial_fg) }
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
    let c = colors(ui.ctx());
    let side = rect.width() * scale;
    let icon_rect = Rect::from_center_size(rect.center() - vec2(0.0, side * 0.2), vec2(side, side));
    icons::paint(ui.painter(), icon_rect, Icon::for_extension(&file.extension), c.text_2);
    ui.painter().text(
        icon_rect.center_bottom() + vec2(0.0, side * 0.25),
        Align2::CENTER_TOP,
        file.extension.to_uppercase(),
        semibold((side * 0.22).clamp(10.0, 14.0)),
        c.text_2,
    );
}
