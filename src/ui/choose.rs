//! The first screen: every drive, phone and backup in the sidebar, and
//! beside it either a welcome or the chosen source, what can come back from
//! it, and one blue Scan button.

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, Rect, Sense, Ui, UiBuilder, pos2, vec2,
};

use super::ReclaimerApp;
use super::format::{format_day, format_size, pretty_path};
use super::icons::{self, Icon};
use super::sidebar::{Lead, RowStyle, SIDEBAR_WIDTH, section_label, sidebar_row};
use super::theme::{
    BODY, HEADING, HERO, MARGIN, RADIUS, SMALL, TITLEBAR_HEIGHT, colors, link, primary_button,
    regular, semibold, styled,
};
use crate::recovery::Source;

use crate::phone::{PhoneKind, PhoneStatus};

/// The main pane's column.
const COLUMN_WIDTH: f32 = 440.0;

/// One row in the sidebar.
struct Entry {
    icon: Icon,
    title: String,
    selected: bool,
    enabled: bool,
    /// Shown on hover: why a row is disabled, or what it will do.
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
        let mut picked = None;
        // The same id as on the results screen: it's the same place in the
        // window, and egui flashes a red outline in debug builds if ids differ.
        egui::Panel::left("sidebar")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(Frame::NONE.fill(palette.sidebar).inner_margin(Margin {
                left: 10,
                right: 10,
                top: (TITLEBAR_HEIGHT + 14.0) as i8,
                bottom: 12,
            }))
            .show_inside(ui, |ui| picked = self.source_list(ui));

        egui::Panel::bottom("save-to")
            .frame(
                Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(24, 18)),
            )
            .show_separator_line(false)
            .show_inside(ui, |ui| self.save_to_line(ui));

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(palette.bg))
            .show_inside(ui, |ui| {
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
        self.drives
            .iter()
            .enumerate()
            .map(|(i, drive)| Entry {
                icon: Icon::for_drive(drive),
                title: drive.name.clone(),
                selected: matches!(&self.source, Some(Source::Drive(d)) if d.path == drive.path),
                enabled: !drive.encrypted,
                note: drive.encrypted.then_some(
                    "This drive is encrypted by the hardware, so deleted files on it \
                     can\u{2019}t be read back.",
                ),
                pick: Pick::Drive(i),
            })
            .collect()
    }

    fn phone_entries(&self) -> Vec<Entry> {
        self.phones
            .iter()
            .enumerate()
            .map(|(i, phone)| Entry {
                icon: Icon::Phone,
                title: phone.name.clone(),
                selected: matches!(&self.source, Some(Source::Phone(p)) if p.id == phone.id),
                enabled: true,
                note: None,
                pick: Pick::Phone(i),
            })
            .collect()
    }

    fn backup_entries(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = self
            .backups
            .iter()
            .enumerate()
            .map(|(i, backup)| Entry {
                icon: Icon::Phone,
                title: backup.device.clone(),
                selected: matches!(&self.source, Some(Source::Backup(b)) if b.path == backup.path),
                enabled: true,
                note: None,
                pick: Pick::Backup(i),
            })
            .collect();
        if self.backups_locked {
            entries.push(Entry {
                icon: Icon::Phone,
                title: "Allow Access\u{2026}".into(),
                selected: false,
                enabled: true,
                note: Some(
                    "macOS keeps iPhone backups private. Turn on Reclaimer in Full \
                     Disk Access, then reopen Reclaimer.",
                ),
                pick: Pick::AllowBackups,
            });
        }
        entries
    }

    fn image_entry(&self) -> Entry {
        let (title, selected) = match &self.source {
            Some(source @ Source::Image(_)) => (source.name(), true),
            _ => ("Disk Image\u{2026}".into(), false),
        };
        Entry {
            icon: Icon::DiskImage,
            title,
            selected,
            enabled: true,
            note: Some("A copy of a drive: .img, .dd, .raw, .iso or .dmg"),
            pick: Pick::Image,
        }
    }

    /// The sources, by section. Returns the one clicked.
    fn source_list(&self, ui: &mut Ui) -> Option<Pick> {
        let mut picked = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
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
                        let response =
                            sidebar_row(ui, &entry.title, None, Lead::Icon(entry.icon), style);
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
        let palette = colors(ui.ctx());
        let (mark, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        icons::logo(ui.painter(), mark);
        ui.add_space(22.0);
        ui.label(styled("Recover your files.", semibold(HERO), palette.text));
        ui.add_space(2.0);
        ui.label(styled(
            "Choose where they were lost, on the left.",
            regular(HEADING),
            palette.text_secondary,
        ));
        ui.add_space(36.0);

        let tips = [
            (
                Icon::Card,
                "Cards and USB sticks",
                "Photos and videos often survive being deleted, and even a quick format.",
            ),
            (
                Icon::Phone,
                "Phones",
                "Connect with a cable and unlock it, then tap Trust on an iPhone \
                 or choose File Transfer on Android.",
            ),
            (
                Icon::Shield,
                "Read only",
                "Reclaimer never writes to what it scans. You can also drop a \
                 disk image onto this window.",
            ),
        ];
        for (icon, title, body) in tips {
            tip(ui, icon, title, body);
            ui.add_space(14.0);
        }
        self.error_box(ui);
    }

    /// The chosen source: what it is, what can come back, and Scan.
    fn source_pane(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let Some(source) = &self.source else { return };
        let icon = Icon::for_source(source);
        let (detail, about) = describe(source);
        let name = source.name();

        let (tile, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
        ui.painter()
            .rect_filled(tile, CornerRadius::same(22), palette.fill);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(tile.center(), vec2(44.0, 44.0)),
            icon,
            palette.accent,
        );
        ui.add_space(18.0);
        ui.add(egui::Label::new(styled(name, semibold(HERO), palette.text)).truncate());
        ui.add_space(2.0);
        ui.label(styled(detail, regular(BODY), palette.text_secondary));
        ui.add_space(20.0);
        ui.add(egui::Label::new(styled(about, regular(BODY), palette.text)).wrap());
        ui.add_space(28.0);

        let encrypted = matches!(source, Source::Backup(backup) if backup.encrypted);
        let entered = encrypted && self.password_field(ui);
        let ready = !encrypted || !self.password.is_empty();
        let scan = primary_button(ui, "Scan", vec2(200.0, 44.0), ready).clicked();
        if scan || (entered && ready) {
            self.start_scan(ui.ctx().clone());
        }
        ui.add_space(12.0);
        ui.label(styled(
            "Reclaimer only reads it. Nothing on it is changed.",
            regular(SMALL),
            palette.text_secondary,
        ));
        self.error_box(ui);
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

    /// "Recovered files are saved to ~/Documents/Reclaimer.  Change…"
    fn save_to_line(&mut self, ui: &mut Ui) {
        let palette = colors(ui.ctx());
        let text = format!(
            "Recovered files are saved to {}.",
            pretty_path(&self.output_dir)
        );
        let text_w = ui
            .painter()
            .layout_no_wrap(text.clone(), regular(BODY), palette.text_secondary)
            .size()
            .x;
        let link_w = ui
            .painter()
            .layout_no_wrap("Change\u{2026}".into(), semibold(BODY), palette.text)
            .size()
            .x;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(((ui.available_width() - text_w - link_w - 8.0) / 2.0).max(0.0));
            ui.label(styled(text, regular(BODY), palette.text_secondary));
            if link(ui, "Change\u{2026}", BODY).clicked() {
                self.choose_output_folder();
            }
        });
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
            .rect_filled(well, CornerRadius::same(10), palette.fill);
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

/// Draws `add_contents` in a column centred in the space left: across, and
/// down by the height it took last frame (egui lays out in one pass, so it
/// can't know a height before drawing).
fn centered(ui: &mut Ui, key: &str, add_contents: impl FnOnce(&mut Ui)) {
    let id = ui.id().with(key);
    let last = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let space = ui.available_rect_before_wrap();
    let top =
        (space.top() + (space.height() - last) / 2.0).max(space.top() + TITLEBAR_HEIGHT + 24.0);
    let width = COLUMN_WIDTH.min(space.width() - 2.0 * MARGIN).max(0.0);
    let column = Rect::from_min_max(
        pos2(space.center().x - width / 2.0, top),
        pos2(space.center().x + width / 2.0, space.bottom().max(top)),
    );
    let used = ui.scope_builder(
        UiBuilder::new()
            .max_rect(column)
            .layout(Layout::top_down(Align::Center)),
        add_contents,
    );
    let height = used.response.rect.height();
    if (height - last).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, height));
        ui.ctx().request_repaint();
    }
}
