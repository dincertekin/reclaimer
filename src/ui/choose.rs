//! The first screen: the chosen source, big, with what can come back from it,
//! a map waiting to be filled in and one blue Scan button; and a card for
//! every other drive, phone and backup.

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use super::ReclaimerApp;
use super::drive_map;
use super::format::{format_day, format_size, pretty_path};
use super::icons::{self, Icon};
use super::theme::{
    BODY, HERO, MARGIN, RADIUS, SMALL, TITLE, colors, link, primary_button, regular, semibold,
    styled, text_truncated, title_bar,
};
use crate::phone::{PhoneKind, PhoneStatus};
use crate::recovery::Source;

const CARD_MIN_WIDTH: f32 = 220.0;
const CARD_HEIGHT: f32 = 64.0;
const CARD_GAP: f32 = 12.0;
const MAP_ROWS: usize = 9;

/// A source that can be chosen.
struct Entry {
    icon: Icon,
    title: String,
    detail: String,
    enabled: bool,
    /// Shown on hover: why it can't be chosen, or what it will do.
    note: Option<&'static str>,
    pick: Pick,
}

#[derive(Clone, Copy)]
enum Pick {
    Drive(usize),
    Phone(usize),
    Backup(usize),
    AllowBackups,
    Image,
}

/// System Settings › Privacy & Security › Full Disk Access.
const FULL_DISK_ACCESS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

impl ReclaimerApp {
    pub(super) fn choose_screen(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        title_bar(ui);
        egui::Panel::bottom("status")
            .frame(
                Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(MARGIN as i8, 10)),
            )
            .show_inside(ui, |ui| self.save_to_line(ui));

        let mut picked = None;
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(palette.bg))
            .show_inside(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin::symmetric(MARGIN as i8, 24))
                        .show(ui, |ui| picked = self.sources(ui));
                });
            });
        if let Some(pick) = picked {
            self.pick(pick);
        }
    }

    fn sources(&mut self, ui: &mut Ui) -> Option<Pick> {
        let palette = colors(ui.ctx());
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(styled(
            "Where were your files?",
            semibold(HERO),
            palette.text,
        ));
        ui.add_space(16.0);
        let entries = self.entries();
        if self.source.is_some() {
            self.source_card(ui);
            ui.add_space(24.0);
            ui.label(styled("Or somewhere else", semibold(BODY), palette.text));
            ui.add_space(10.0);
            return cards(ui, &entries);
        }
        let picked = cards(ui, &entries);
        ui.add_space(28.0);
        tips(ui);
        self.error_box(ui);
        picked
    }

    fn pick(&mut self, pick: Pick) {
        let source = match pick {
            Pick::Drive(i) => self.drives.get(i).cloned().map(Source::Drive),
            Pick::Phone(i) => self.phones.get(i).cloned().map(Source::Phone),
            Pick::Backup(i) => self.backups.get(i).cloned().map(Source::Backup),
            Pick::AllowBackups => {
                let _ = open::that(FULL_DISK_ACCESS);
                None
            }
            Pick::Image => {
                self.choose_image();
                None
            }
        };
        if let Some(source) = source {
            self.set_source(source);
        }
    }

    /// Everything that can be scanned, except what's already chosen.
    fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        for (i, drive) in self.drives.iter().enumerate() {
            if matches!(&self.source, Some(Source::Drive(d)) if d.path == drive.path) {
                continue;
            }
            entries.push(Entry {
                icon: Icon::for_drive(drive),
                title: drive.name.clone(),
                detail: if drive.encrypted {
                    "Encrypted".into()
                } else {
                    format_size(drive.size)
                },
                enabled: !drive.encrypted,
                note: drive.encrypted.then_some(
                    "This drive is encrypted by the hardware, so deleted files on it \
                     can\u{2019}t be read back.",
                ),
                pick: Pick::Drive(i),
            });
        }
        for (i, phone) in self.phones.iter().enumerate() {
            if matches!(&self.source, Some(Source::Phone(p)) if p.id == phone.id) {
                continue;
            }
            entries.push(Entry {
                icon: Icon::Phone,
                title: phone.name.clone(),
                detail: match phone.status {
                    PhoneStatus::NeedsTrust => "Unlock it and tap Trust".into(),
                    PhoneStatus::Ready => "Connected by cable".into(),
                },
                enabled: true,
                note: None,
                pick: Pick::Phone(i),
            });
        }
        for (i, backup) in self.backups.iter().enumerate() {
            if matches!(&self.source, Some(Source::Backup(b)) if b.path == backup.path) {
                continue;
            }
            entries.push(Entry {
                icon: Icon::Phone,
                title: backup.device.clone(),
                detail: match backup.date {
                    Some(date) => format!("Backup from {}", format_day(date.local())),
                    None => "iPhone backup".into(),
                },
                enabled: true,
                note: None,
                pick: Pick::Backup(i),
            });
        }
        if self.backups_locked {
            entries.push(Entry {
                icon: Icon::Lock,
                title: "iPhone backups".into(),
                detail: "Allow access\u{2026}".into(),
                enabled: true,
                note: Some(
                    "macOS keeps iPhone backups private. Turn on Reclaimer in Full \
                     Disk Access, then reopen Reclaimer.",
                ),
                pick: Pick::AllowBackups,
            });
        }
        entries.push(Entry {
            icon: Icon::DiskImage,
            title: "Disk image\u{2026}".into(),
            detail: "Open a file".into(),
            enabled: true,
            note: Some("A copy of a drive: .img, .dd, .raw, .iso or .dmg"),
            pick: Pick::Image,
        });
        entries
    }

    /// The chosen source: what it is, what can come back, and Scan.
    fn source_card(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let Some(source) = self.source.clone() else {
            return;
        };
        let (detail, about) = describe(&source);
        let encrypted = matches!(&source, Source::Backup(backup) if backup.encrypted);
        let ready = !encrypted || !self.password.is_empty();
        let mut scan = false;
        Frame::NONE
            .stroke(Stroke::new(2.0_f32, palette.accent))
            .corner_radius(CornerRadius::same(RADIUS + 2))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                let width = ui.available_width();
                let (header, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
                let icon = Rect::from_center_size(
                    header.left_center() + vec2(17.0, 0.0),
                    vec2(34.0, 34.0),
                );
                icons::paint(
                    ui.painter(),
                    icon,
                    Icon::for_source(&source),
                    palette.accent,
                );
                let button =
                    Rect::from_min_max(pos2(header.right() - 140.0, header.top()), header.max);
                let text = Rect::from_min_max(
                    pos2(icon.right() + 14.0, header.top()),
                    pos2(button.left() - 16.0, header.bottom()),
                );
                ui.scope_builder(UiBuilder::new().max_rect(text), |ui| {
                    ui.add(
                        egui::Label::new(styled(source.name(), semibold(TITLE), palette.text))
                            .truncate(),
                    );
                    ui.add(
                        egui::Label::new(styled(detail, regular(BODY), palette.text_secondary))
                            .truncate(),
                    );
                });
                ui.scope_builder(UiBuilder::new().max_rect(button), |ui| {
                    scan = primary_button(ui, "Scan", button.size(), ready).clicked();
                });

                ui.add_space(14.0);
                ui.add(egui::Label::new(styled(about, regular(BODY), palette.text)).wrap());
                if encrypted {
                    ui.add_space(16.0);
                    scan |= self.password_field(ui) && ready;
                }
                if let Some(size) = size_of(&source) {
                    ui.add_space(16.0);
                    drive_map::show_empty(ui, MAP_ROWS);
                    ui.add_space(10.0);
                    let each = drive_map::bytes_per_square(ui, MAP_ROWS, size);
                    ui.label(styled(
                        format!("Each square is about {} of the drive.", format_size(each)),
                        regular(SMALL),
                        palette.text_secondary,
                    ));
                }
                self.error_box(ui);
            });
        if scan {
            self.start_scan(ui.ctx().clone());
        }
    }

    /// Asks for an encrypted backup's password. True when Return was pressed.
    fn password_field(&mut self, ui: &mut Ui) -> bool {
        let palette = colors(ui.ctx());
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.password)
                .password(true)
                .hint_text("Backup password")
                .font(regular(BODY))
                .desired_width(260.0)
                .margin(Margin::symmetric(12, 9)),
        );
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(6.0);
        ui.label(styled(
            "The one set in Finder or iTunes, not the iPhone\u{2019}s passcode.",
            regular(SMALL),
            palette.text_secondary,
        ));
        ui.add_space(20.0);
        entered
    }

    fn error_box(&self, ui: &mut Ui) {
        let Some(error) = &self.error else { return };
        let palette = colors(ui.ctx());
        ui.add_space(20.0);
        Frame::NONE
            .fill(palette.fill)
            .corner_radius(CornerRadius::same(RADIUS))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.add(egui::Label::new(styled(error, regular(BODY), palette.text)).wrap());
            });
    }

    /// That scanning is safe, and where files go.
    fn save_to_line(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if link(ui, "Change\u{2026}", BODY).clicked() {
                    self.choose_output_folder();
                }
                let folder = format!("Saves to {}", pretty_path(&self.output_dir));
                ui.add(
                    egui::Label::new(styled(folder, regular(BODY), palette.text_secondary))
                        .truncate(),
                );
                // The folder matters more when there isn't room for both.
                if ui.available_width() > 230.0 {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (icon, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        icons::paint(ui.painter(), icon, Icon::Lock, palette.text_secondary);
                        ui.label(styled(
                            "Read only: nothing is changed.",
                            regular(BODY),
                            palette.text_secondary,
                        ));
                    });
                }
            });
        });
    }
}

/// How much there is to map. Phones and backups give files, not a disk.
fn size_of(source: &Source) -> Option<u64> {
    match source {
        Source::Drive(drive) => Some(drive.size),
        Source::Image(path) => std::fs::metadata(path).ok().map(|file| file.len()),
        Source::Backup(_) | Source::Phone(_) => None,
    }
    .filter(|&size| size > 0)
}

/// The sources as a grid of cards. Returns the one clicked.
fn cards(ui: &mut Ui, entries: &[Entry]) -> Option<Pick> {
    let width = ui.available_width();
    let columns = (((width + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)) as usize).max(1);
    let card_width = (width - CARD_GAP * (columns - 1) as f32) / columns as f32;
    let mut picked = None;
    for row in entries.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for entry in row {
                if card(ui, entry, card_width) {
                    picked = Some(entry.pick);
                }
            }
        });
        ui.add_space(CARD_GAP);
    }
    picked
}

/// True when clicked.
fn card(ui: &mut Ui, entry: &Entry, width: f32) -> bool {
    let palette = colors(ui.ctx());
    let sense = if entry.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, CARD_HEIGHT), sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, entry.enabled, &entry.title)
    });
    let hovered = entry.enabled && response.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS),
        if hovered { palette.hover } else { palette.bg },
        Stroke::new(
            1.0_f32,
            if hovered {
                palette.outline
            } else {
                palette.line
            },
        ),
        StrokeKind::Inside,
    );
    let (title, detail) = if entry.enabled {
        (palette.text, palette.text_secondary)
    } else {
        (palette.text_tertiary, palette.text_tertiary)
    };
    let icon = Rect::from_center_size(rect.left_center() + vec2(28.0, 0.0), vec2(24.0, 24.0));
    icons::paint(ui.painter(), icon, entry.icon, detail);
    let left = icon.right() + 14.0;
    let room = rect.right() - 12.0 - left;
    let lines = [
        (-10.0, &entry.title, semibold(BODY), title),
        (10.0, &entry.detail, regular(SMALL), detail),
    ];
    for (y, text, font, color) in lines {
        let at = pos2(left, rect.center().y + y);
        text_truncated(ui, at, Align2::LEFT_CENTER, text, font, color, room);
    }
    let response = match entry.note {
        Some(note) => response.on_hover_text(note),
        None => response,
    };
    entry.enabled && response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Nothing chosen yet: three things worth knowing before starting.
fn tips(ui: &mut Ui) {
    let tips = [
        (
            Icon::Card,
            "Cards and USB sticks",
            "Plug one in and it shows up here. Photos and videos often survive being \
             deleted, and even a quick format.",
        ),
        (
            Icon::Phone,
            "Phones",
            "Connect with a cable and unlock it, then tap Trust on an iPhone or choose File \
             Transfer on Android.",
        ),
        (
            Icon::Shield,
            "Read only",
            "Reclaimer never writes to what it scans. You can also drop a disk image onto \
             this window.",
        ),
    ];
    for (icon, title, body) in tips {
        tip(ui, icon, title, body);
        ui.add_space(14.0);
    }
}

/// (one-line detail, what can come back) for a source. Honest about limits:
/// deleted files on SSDs and inside phones are usually gone.
fn describe(source: &Source) -> (String, &'static str) {
    match source {
        Source::Drive(drive) => {
            let (kind, about) = if drive.removable {
                (
                    "External",
                    "Deleted and formatted-away photos, videos and documents, often with their \
                     real names and folders.",
                )
            } else {
                (
                    "Internal",
                    "Deleted files with their names and folders where the file system still lists \
                     them, and others by searching every block. SSDs usually erase deleted files \
                     within minutes, so less may come back from one.",
                )
            };
            let mut parts = vec![kind.to_string(), format_size(drive.size)];
            if !drive.model.is_empty() && drive.model != drive.name {
                parts.insert(0, drive.model.clone());
            }
            (parts.join("  \u{00B7}  "), about)
        }
        Source::Phone(phone) => match (phone.kind, phone.status) {
            (PhoneKind::IPhone, status) => {
                let status = match status {
                    PhoneStatus::NeedsTrust => "Unlock it and tap Trust",
                    PhoneStatus::Ready => "Connected",
                };
                (
                    format!("iPhone  \u{00B7}  {status}"),
                    "The whole camera roll, including photos in Recently Deleted. Photos removed \
                     from there are encrypted and gone for good, but an older backup may still \
                     have them.",
                )
            }
            (PhoneKind::Android, _) => (
                "Android  \u{00B7}  Connected".into(),
                "Photos, videos, audio and documents, including the gallery\u{2019}s trash. Files \
                 deleted from the phone\u{2019}s own storage can\u{2019}t be read back.",
            ),
        },
        Source::Backup(backup) => (
            {
                let kind = if backup.encrypted {
                    "Encrypted iPhone backup"
                } else {
                    "iPhone backup"
                };
                match backup.date {
                    Some(date) => format!("{kind}  \u{00B7}  {}", format_day(date.local())),
                    None => kind.into(),
                }
            },
            "The Camera Roll with Recently Deleted, Messages attachments and WhatsApp media, and \
             deleted messages still in the Messages and WhatsApp databases.",
        ),
        Source::Image(path) => (
            match path.parent() {
                Some(folder) => format!("Disk image in {}", pretty_path(folder)),
                None => "Disk image".into(),
            },
            "Everything a drive scan finds, read from this copy of a drive.",
        ),
    }
}

/// An icon, a title and a sentence, for the welcome.
fn tip(ui: &mut Ui, icon: Icon, title: &str, body: &str) {
    let palette = colors(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (well, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
        ui.painter()
            .rect_filled(well, CornerRadius::same(RADIUS), palette.fill);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(well.center(), vec2(20.0, 20.0)),
            icon,
            palette.text_secondary,
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(styled(title, semibold(BODY), palette.text));
            ui.add(egui::Label::new(styled(body, regular(BODY), palette.text_secondary)).wrap());
        });
    });
}
