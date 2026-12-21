//! The first screen: every drive, phone and backup in the sidebar, and
//! beside it either a welcome or the chosen source, what can come back from
//! it, and one blue Scan button.

use eframe::egui::{self, pos2, vec2, Align, CornerRadius, Frame, Layout, Margin, Rect, Sense, Ui, UiBuilder};

use super::icons::{self, Icon};
use super::sidebar::{section_label, sidebar_row, Lead, RowStyle, SIDEBAR_W};
use super::theme::*;
use super::types::*;
use crate::phone::{PhoneKind, PhoneStatus};
use super::ReclaimerApp;

/// The main pane's column.
const COLUMN_W: f32 = 440.0;

/// One row in the sidebar.
struct Entry {
    icon:     Icon,
    title:    String,
    selected: bool,
    enabled:  bool,
    /// Shown on hover: why a row is disabled, or what it will do.
    note:     Option<&'static str>,
    pick:     Pick,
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
const FULL_DISK_ACCESS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

impl ReclaimerApp {
    pub(super) fn choose_screen(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let mut picked = None;
        egui::Panel::left("sources")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(Frame::NONE.fill(c.sidebar).inner_margin(Margin { left: 10, right: 10, top: (TITLEBAR + 14.0) as i8, bottom: 12 }))
            .show_inside(ui, |ui| picked = self.source_list(ui));

        egui::Panel::bottom("save-to")
            .frame(Frame::NONE.fill(c.bg).inner_margin(Margin::symmetric(24, 18)))
            .show_separator_line(false)
            .show_inside(ui, |ui| self.save_to_line(ui));

        egui::CentralPanel::default().frame(Frame::NONE.fill(c.bg)).show_inside(ui, |ui| {
            if self.source.is_some() {
                centered(ui, "source", |ui| self.source_pane(ui));
            } else {
                centered(ui, "welcome", |ui| self.welcome(ui));
            }
        });

        match picked {
            Some(Pick::Drive(i)) => {
                if let Some(drive) = self.drives.get(i).cloned() {
                    self.set_source(Source::Drive(drive));
                }
            }
            Some(Pick::Phone(i)) => {
                if let Some(phone) = self.phones.get(i).cloned() {
                    self.set_source(Source::Phone(phone));
                }
            }
            Some(Pick::Backup(i)) => {
                if let Some(backup) = self.backups.get(i).cloned() {
                    self.set_source(Source::Backup(backup));
                }
            }
            Some(Pick::AllowBackups) => {
                let _ = open::that(FULL_DISK_ACCESS);
            }
            Some(Pick::Image) => self.choose_image(),
            None => {}
        }
    }

    // ── Sidebar ────────────────────────────────────────────────────────────

    fn drive_entries(&self) -> Vec<Entry> {
        self.drives.iter().enumerate().map(|(i, drive)| Entry {
            icon:     if drive.removable { Icon::Card } else { Icon::Drive },
            title:    drive.name.clone(),
            selected: matches!(&self.source, Some(Source::Drive(d)) if d.path == drive.path),
            enabled:  !drive.encrypted,
            note:     drive.encrypted.then_some("This drive is encrypted by the hardware, so deleted files on it can\u{2019}t be read back."),
            pick:     Pick::Drive(i),
        }).collect()
    }

    fn phone_entries(&self) -> Vec<Entry> {
        self.phones.iter().enumerate().map(|(i, phone)| Entry {
            icon:     Icon::Phone,
            title:    phone.name.clone(),
            selected: matches!(&self.source, Some(Source::Phone(p)) if p.id == phone.id),
            enabled:  true,
            note:     None,
            pick:     Pick::Phone(i),
        }).collect()
    }

    fn backup_entries(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = self.backups.iter().enumerate().map(|(i, backup)| Entry {
            icon:     Icon::Phone,
            title:    backup.device.clone(),
            selected: matches!(&self.source, Some(Source::Backup(b)) if b.path == backup.path),
            enabled:  !backup.encrypted,
            note:     backup.encrypted.then_some("Encrypted backups need their password, which Reclaimer can\u{2019}t ask for yet."),
            pick:     Pick::Backup(i),
        }).collect();
        if self.backups_locked {
            entries.push(Entry {
                icon:     Icon::Phone,
                title:    "Allow Access\u{2026}".into(),
                selected: false,
                enabled:  true,
                note:     Some("macOS keeps iPhone backups private. Turn on Reclaimer in Full Disk Access, then reopen Reclaimer."),
                pick:     Pick::AllowBackups,
            });
        }
        entries
    }

    fn image_entry(&self) -> Entry {
        let (title, selected) = match &self.source {
            Some(source @ Source::Image(_)) => (source.name(), true),
            _ => ("Disk Image\u{2026}".into(), false),
        };
        Entry { icon: Icon::DiskImage, title, selected, enabled: true, note: Some("A copy of a drive: .img, .dd, .raw, .iso or .dmg"), pick: Pick::Image }
    }

    /// The sources, by section. Returns the one clicked.
    fn source_list(&self, ui: &mut Ui) -> Option<Pick> {
        let mut picked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let sections = [
                ("Drives", self.drive_entries(), "None found"),
                ("Phones", self.phone_entries(), "None connected"),
                ("iPhone Backups", self.backup_entries(), ""),
                ("Other", vec![self.image_entry()], ""),
            ];
            for (i, (title, entries, none)) in sections.into_iter().enumerate() {
                // A section that can be empty for good is left out.
                if entries.is_empty() && none.is_empty() {
                    continue;
                }
                if i > 0 {
                    ui.add_space(14.0);
                }
                section_label(ui, title);
                if entries.is_empty() {
                    sidebar_row(ui, none, None, Lead::Icon(Icon::Phone), RowStyle::Disabled);
                }
                for entry in entries {
                    let style = match (entry.enabled, entry.selected) {
                        (false, _) => RowStyle::Disabled,
                        (true, true) => RowStyle::Active,
                        (true, false) => RowStyle::Plain,
                    };
                    let response = sidebar_row(ui, &entry.title, None, Lead::Icon(entry.icon), style);
                    let response = match entry.note {
                        Some(note) => response.on_hover_text(note),
                        None => response,
                    };
                    if response.clicked() && entry.enabled {
                        picked = Some(entry.pick);
                    }
                }
            }
        });
        picked
    }

    // ── Main pane ──────────────────────────────────────────────────────────

    /// Nothing chosen yet: what Reclaimer does, and three things worth
    /// knowing before starting.
    fn welcome(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let (mark, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        icons::logo(ui.painter(), mark);
        ui.add_space(22.0);
        ui.label(egui::RichText::new("Recover your files.").font(semibold(30.0)).color(c.text));
        ui.add_space(2.0);
        ui.label(egui::RichText::new("Choose where they were lost, on the left.").font(regular(16.0)).color(c.text_2));
        ui.add_space(36.0);

        let tips = [
            (Icon::Card, "Cards and USB sticks", "Photos and videos often survive being deleted, and even a quick format."),
            (Icon::Phone, "Phones", "Connect with a cable and unlock it, then tap Trust on an iPhone or choose File Transfer on Android."),
            (Icon::Shield, "Read only", "Reclaimer never writes to what it scans. You can also drop a disk image onto this window."),
        ];
        for (icon, title, body) in tips {
            tip(ui, icon, title, body);
            ui.add_space(14.0);
        }
        self.error_box(ui);
    }

    /// The chosen source: what it is, what can come back, and Scan.
    fn source_pane(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let Some(source) = &self.source else { return };
        let (icon, detail, about) = describe(source);
        let name = source.name();

        let (tile, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
        ui.painter().rect_filled(tile, CornerRadius::same(22), c.fill);
        icons::paint(ui.painter(), Rect::from_center_size(tile.center(), vec2(44.0, 44.0)), icon, c.accent);
        ui.add_space(18.0);
        ui.add(egui::Label::new(egui::RichText::new(name).font(semibold(26.0)).color(c.text)).truncate());
        ui.add_space(2.0);
        ui.label(egui::RichText::new(detail).font(regular(14.0)).color(c.text_2));
        ui.add_space(20.0);
        ui.add(egui::Label::new(egui::RichText::new(about).font(regular(14.0)).color(c.text)).wrap());
        ui.add_space(28.0);

        if primary_button(ui, "Scan", vec2(200.0, 44.0), true).clicked() {
            self.start_scan(ui.ctx().clone());
        }
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Reclaimer only reads it. Nothing on it is changed.").font(regular(12.0)).color(c.text_2));
        self.error_box(ui);
    }

    fn error_box(&self, ui: &mut Ui) {
        let Some(error) = &self.error else { return };
        let c = colors(ui.ctx());
        ui.add_space(20.0);
        Frame::NONE
            .fill(c.fill)
            .corner_radius(CornerRadius::same(RADIUS))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(error).font(regular(14.0)).color(c.text)).wrap());
            });
    }

    /// "Recovered files are saved to ~/Documents/Reclaimer.  Change…"
    fn save_to_line(&mut self, ui: &mut Ui) {
        let c = colors(ui.ctx());
        let text = format!("Recovered files are saved to {}.", pretty_path(&self.output_dir));
        let text_w = ui.painter().layout_no_wrap(text.clone(), regular(13.0), c.text_2).size().x;
        let link_w = ui.painter().layout_no_wrap("Change\u{2026}".into(), semibold(13.0), c.text).size().x;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(((ui.available_width() - text_w - link_w - 8.0) / 2.0).max(0.0));
            ui.label(egui::RichText::new(text).font(regular(13.0)).color(c.text_2));
            if link(ui, "Change\u{2026}", 13.0).clicked() {
                self.choose_output_folder();
            }
        });
    }
}

/// (icon, one-line detail, what can come back) for a source. Honest about
/// limits: deleted files on SSDs and inside phones are usually gone.
fn describe(source: &Source) -> (Icon, String, &'static str) {
    match source {
        Source::Drive(drive) => {
            let kind = if drive.removable { "External" } else { "Internal" };
            let mut parts = vec![kind.to_string(), fmt_size(drive.size)];
            if !drive.model.is_empty() && drive.model != drive.name {
                parts.insert(0, drive.model.clone());
            }
            let about = if drive.removable {
                "Deleted and formatted-away photos, videos and documents, often with their real names and folders."
            } else {
                "Deleted files with their names and folders where the file system still lists them, and others by searching every block. SSDs usually erase deleted files within minutes, so less may come back from one."
            };
            (if drive.removable { Icon::Card } else { Icon::Drive }, parts.join("  \u{00B7}  "), about)
        }
        Source::Phone(phone) => match (phone.kind, phone.status) {
            (PhoneKind::IPhone, status) => (
                Icon::Phone,
                if status == PhoneStatus::NeedsTrust { "iPhone  \u{00B7}  Unlock it and tap Trust".into() } else { "iPhone  \u{00B7}  Connected".into() },
                "The whole camera roll, including photos in Recently Deleted. Photos removed from there are encrypted and gone for good, but an older backup may still have them.",
            ),
            (PhoneKind::Android, _) => (
                Icon::Phone,
                "Android  \u{00B7}  Connected".into(),
                "Photos, videos, audio and documents, including the gallery\u{2019}s trash. Files deleted from the phone\u{2019}s own storage can\u{2019}t be read back.",
            ),
        },
        Source::Backup(backup) => (
            Icon::Phone,
            match backup.date {
                Some(date) => format!("iPhone backup  \u{00B7}  {}", fmt_day(date.local())),
                None => "iPhone backup".into(),
            },
            "The Camera Roll with Recently Deleted, Messages attachments and WhatsApp media, and deleted texts and iMessages still in the Messages database.",
        ),
        Source::Image(path) => (
            Icon::DiskImage,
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
    let c = colors(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (well, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
        ui.painter().rect_filled(well, CornerRadius::same(10), c.fill);
        icons::paint(ui.painter(), Rect::from_center_size(well.center(), vec2(20.0, 20.0)), icon, c.text_2);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(egui::RichText::new(title).font(semibold(14.0)).color(c.text));
            ui.add(egui::Label::new(egui::RichText::new(body).font(regular(13.0)).color(c.text_2)).wrap());
        });
    });
}

/// Draws `add_contents` in a column centred in the space left: across, and
/// down by the height it took last frame (egui lays out in one pass, so it
/// can't know a height before drawing).
fn centered(ui: &mut Ui, key: &str, add_contents: impl FnOnce(&mut Ui)) {
    let id = ui.id().with(key);
    let last = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let space = ui.available_rect_before_wrap();
    let top = (space.top() + (space.height() - last) / 2.0).max(space.top() + TITLEBAR + 24.0);
    let width = COLUMN_W.min(space.width() - 2.0 * MARGIN).max(0.0);
    let column = Rect::from_min_max(pos2(space.center().x - width / 2.0, top), pos2(space.center().x + width / 2.0, space.bottom().max(top)));
    let used = ui.scope_builder(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Center)), add_contents);
    let height = used.response.rect.height();
    if (height - last).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, height));
        ui.ctx().request_repaint();
    }
}
