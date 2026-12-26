//! macOS: the menu bar at the top of the screen. Other systems have none, so
//! everything in it can be done in the window too.
//!
//! macOS calls us when an item is chosen. Items that change the app are sent
//! over a channel, which the app reads every frame like any other news.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAboutPanelOptionApplicationIcon, NSAboutPanelOptionApplicationName,
    NSAboutPanelOptionApplicationVersion, NSAboutPanelOptionCredits, NSAboutPanelOptionVersion,
    NSApplication, NSColor, NSEventModifierFlags, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSImage, NSLinkAttributeName, NSMenu, NSMenuItem,
    NSMenuItemValidation, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment,
};
use objc2_foundation::{
    NSAttributedString, NSData, NSDictionary, NSInteger, NSMutableAttributedString, NSRange,
    NSString, ns_string,
};

use super::view::ViewMode;
use super::{Phase, ReclaimerApp};

const WEBSITE: &str = "https://github.com/dincertekin/reclaimer";

/// What an item of ours does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    About,
    NewScan,
    OpenImage,
    ChooseFolder,
    ShowFiles,
    List,
    Grid,
    BiggerText,
    SmallerText,
    NormalText,
    Help,
    ReportProblem,
}

impl Action {
    /// An item remembers its action as its place in this list.
    const ALL: [Self; 12] = [
        Self::About,
        Self::NewScan,
        Self::OpenImage,
        Self::ChooseFolder,
        Self::ShowFiles,
        Self::List,
        Self::Grid,
        Self::BiggerText,
        Self::SmallerText,
        Self::NormalText,
        Self::Help,
        Self::ReportProblem,
    ];

    fn from_tag(tag: NSInteger) -> Option<Self> {
        Self::ALL.get(usize::try_from(tag).ok()?).copied()
    }

    fn tag(self) -> NSInteger {
        let place = Self::ALL.iter().position(|&action| action == self);
        place.map_or(-1, |place| place as NSInteger)
    }

    /// Does it make sense now? If not, its item is gray.
    fn is_possible(self, now: Now) -> bool {
        match self {
            // Not during a scan: a slip of the finger would throw it away.
            Self::NewScan => now.phase == Phase::Done,
            Self::OpenImage | Self::ChooseFolder => now.phase == Phase::Choose,
            Self::ShowFiles => now.has_files,
            Self::List | Self::Grid => now.phase != Phase::Choose,
            _ => true,
        }
    }
}

/// What the app is doing, as far as the menus care.
#[derive(Clone, Copy)]
struct Now {
    phase: Phase,
    has_files: bool,
}

/// Keeps the menu bar working for as long as it lives.
pub struct Menu {
    actions: Receiver<Action>,
    now: Rc<Cell<Now>>,
    /// Menu items don't keep their target alive.
    _target: Retained<Target>,
}

struct Ivars {
    actions: Sender<Action>,
    now: Rc<Cell<Now>>,
    ctx: egui::Context,
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and we have no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Target;

    // SAFETY: NSObjectProtocol has no rules of its own.
    unsafe impl NSObjectProtocol for Target {}

    // SAFETY: the method has the signature AppKit documents.
    unsafe impl NSMenuItemValidation for Target {
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            let now = self.ivars().now.get();
            Action::from_tag(item.tag()).is_some_and(|action| action.is_possible(now))
        }
    }

    impl Target {
        // SAFETY: AppKit calls an action with the item that was chosen.
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            match Action::from_tag(item.tag()) {
                Some(Action::About) => show_about(self.mtm()),
                Some(action) => {
                    let _ = self.ivars().actions.send(action);
                    self.ivars().ctx.request_repaint();
                }
                None => {}
            }
        }
    }
);

/// Replaces the bare menu bar the window library makes. `None` off the main
/// thread, where macOS doesn't allow it.
pub fn install(ctx: &egui::Context) -> Option<Menu> {
    let mtm = MainThreadMarker::new()?;
    let (sender, actions) = mpsc::channel();
    let now = Rc::new(Cell::new(Now {
        phase: Phase::Choose,
        has_files: false,
    }));
    let target = Target::alloc(mtm).set_ivars(Ivars {
        actions: sender,
        now: Rc::clone(&now),
        ctx: ctx.clone(),
    });
    // SAFETY: NSObject's `init` takes nothing and returns the object.
    let target: Retained<Target> = unsafe { msg_send![super(target), init] };
    fill_menu_bar(mtm, &target);
    Some(Menu {
        actions,
        now,
        _target: target,
    })
}

fn fill_menu_bar(mtm: MainThreadMarker, target: &Target) {
    let app = NSApplication::sharedApplication(mtm);
    let command = NSEventModifierFlags::Command;
    let ours = |menu: &NSMenu, title: &str, action: Action, key: &str| {
        let item = add_item(mtm, menu, title, Some(sel!(choose:)), key);
        item.setTag(action.tag());
        // SAFETY: `Target` has the `choose:` method, and `Menu` keeps it alive.
        unsafe { item.setTarget(Some(target)) };
        item
    };
    // Without a target, the item goes to whatever window or app is in front.
    let standard = |menu: &NSMenu, title: &str, action: Sel, key: &str| {
        add_item(mtm, menu, title, Some(action), key)
    };
    let separator = |menu: &NSMenu| menu.addItem(&NSMenuItem::separatorItem(mtm));

    let bar = NSMenu::new(mtm);

    let reclaimer = add_menu(mtm, &bar, "Reclaimer");
    ours(&reclaimer, "About Reclaimer", Action::About, "");
    separator(&reclaimer);
    let services = add_menu(mtm, &reclaimer, "Services");
    app.setServicesMenu(Some(&services));
    separator(&reclaimer);
    standard(&reclaimer, "Hide Reclaimer", sel!(hide:), "h");
    standard(&reclaimer, "Hide Others", sel!(hideOtherApplications:), "h")
        .setKeyEquivalentModifierMask(command | NSEventModifierFlags::Option);
    standard(&reclaimer, "Show All", sel!(unhideAllApplications:), "");
    separator(&reclaimer);
    standard(&reclaimer, "Quit Reclaimer", sel!(terminate:), "q");

    let file = add_menu(mtm, &bar, "File");
    ours(&file, "New Scan", Action::NewScan, "n");
    ours(&file, "Open Disk Image\u{2026}", Action::OpenImage, "o");
    separator(&file);
    ours(
        &file,
        "Save Recovered Files To\u{2026}",
        Action::ChooseFolder,
        "",
    );
    ours(
        &file,
        "Show Recovered Files in Finder",
        Action::ShowFiles,
        "r",
    )
    .setKeyEquivalentModifierMask(command | NSEventModifierFlags::Shift);
    separator(&file);
    standard(&file, "Close Window", sel!(performClose:), "w");

    // macOS adds "Enter Full Screen" to this one.
    let view = add_menu(mtm, &bar, "View");
    ours(&view, "as List", Action::List, "1");
    ours(&view, "as Grid", Action::Grid, "2");
    separator(&view);
    // Some keyboard layouts would get another key than + here.
    ours(&view, "Bigger Text", Action::BiggerText, "+")
        .setAllowsAutomaticKeyEquivalentLocalization(false);
    ours(&view, "Smaller Text", Action::SmallerText, "-");
    ours(&view, "Normal Text Size", Action::NormalText, "0");

    let window = add_menu(mtm, &bar, "Window");
    standard(&window, "Minimize", sel!(performMiniaturize:), "m");
    standard(&window, "Zoom", sel!(performZoom:), "");
    app.setWindowsMenu(Some(&window));

    let help = add_menu(mtm, &bar, "Help");
    ours(&help, "Reclaimer Help", Action::Help, "");
    ours(&help, "Report a Problem\u{2026}", Action::ReportProblem, "");
    app.setHelpMenu(Some(&help));

    app.setMainMenu(Some(&bar));
}

fn add_menu(mtm: MainThreadMarker, parent: &NSMenu, title: &str) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(title));
    add_item(mtm, parent, title, None, "").setSubmenu(Some(&menu));
    menu
}

fn add_item(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: every action passed here is a method that takes its sender.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    };
    menu.addItem(&item);
    item
}

const ABOUT: &str = "Recovers deleted files.\n\
    Everything stays on your Mac.\n\n\
    Made by Din\u{e7}er Tekin\n\
    Source code on GitHub\n\n\
    Free and open source, MIT License";

/// The words in `ABOUT` that open a web page.
const ABOUT_LINKS: [(&str, &str); 2] = [
    ("Din\u{e7}er Tekin", "https://dincertekin.com"),
    ("Source code on GitHub", WEBSITE),
];

/// Where `words` are in `text`, counted the way macOS does, in UTF-16.
fn utf16_range(text: &str, words: &str) -> Option<NSRange> {
    let start = text.find(words)?;
    let before = text.get(..start)?.encode_utf16().count();
    Some(NSRange::new(before, words.encode_utf16().count()))
}

/// The About window: AppKit's own, with our icon and a few words.
fn show_about(mtm: MainThreadMarker) {
    let centered = NSMutableParagraphStyle::new();
    centered.setAlignment(NSTextAlignment::Center);
    let font = NSFont::systemFontOfSize(NSFont::systemFontSize());
    let color = NSColor::labelColor(); // light or dark, as the window is
    let values: [&AnyObject; 3] = [&centered, &font, &color];
    // SAFETY: the keys are constants, and each value has its key's type.
    let credits = unsafe {
        let keys = [
            NSParagraphStyleAttributeName,
            NSFontAttributeName,
            NSForegroundColorAttributeName,
        ];
        NSAttributedString::new_with_attributes(
            &NSString::from_str(ABOUT),
            &NSDictionary::from_slices(&keys, &values),
        )
    };
    let credits = NSMutableAttributedString::from_attributed_nsstring(&credits);
    for (words, address) in ABOUT_LINKS {
        if let Some(range) = utf16_range(ABOUT, words) {
            let address = NSString::from_str(address);
            // SAFETY: a link may be a string, and the range is inside the text.
            unsafe { credits.addAttribute_value_range(NSLinkAttributeName, &address, range) };
        }
    }
    let icon = NSData::with_bytes(include_bytes!("../../icons/icon.png"));
    let icon = NSImage::initWithData(NSImage::alloc(), &icon);
    let version = NSString::from_str(env!("CARGO_PKG_VERSION"));
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: each option has the type AppKit documents for its key.
    unsafe {
        let mut keys = vec![
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
            NSAboutPanelOptionVersion, // the build number, in brackets: none
            NSAboutPanelOptionCredits,
        ];
        let mut values: Vec<&AnyObject> =
            vec![ns_string!("Reclaimer"), &version, ns_string!(""), &credits];
        if let Some(icon) = &icon {
            keys.push(NSAboutPanelOptionApplicationIcon);
            values.push(icon);
        }
        app.orderFrontStandardAboutPanelWithOptions(&NSDictionary::from_slices(&keys, &values));
    }
}

impl ReclaimerApp {
    /// Does what was chosen in the menu bar, and tells it what's possible now.
    pub(super) fn poll_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.menu else { return };
        let actions: Vec<Action> = menu.actions.try_iter().collect();
        for action in actions {
            let now = self.now();
            if action.is_possible(now) {
                self.perform(action, ctx);
            }
        }
        if let Some(menu) = &self.menu {
            menu.now.set(self.now());
        }
    }

    fn now(&self) -> Now {
        Now {
            phase: self.phase,
            has_files: self.scan_folder.is_some() && !self.found.is_empty(),
        }
    }

    fn perform(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::About => {} // shown by the menu itself
            Action::NewScan => self.new_scan(),
            Action::OpenImage => self.choose_image(),
            Action::ChooseFolder => self.choose_output_folder(),
            Action::ShowFiles => {
                if let Some(folder) = &self.scan_folder {
                    let _ = open::that(folder);
                }
            }
            Action::List => self.view_mode = ViewMode::List,
            Action::Grid => self.view_mode = ViewMode::Grid,
            Action::BiggerText => egui::gui_zoom::zoom_in(ctx),
            Action::SmallerText => egui::gui_zoom::zoom_out(ctx),
            Action::NormalText => ctx.set_zoom_factor(1.0),
            Action::Help => {
                let _ = open::that(format!("{WEBSITE}#readme"));
            }
            Action::ReportProblem => {
                let _ = open::that(format!("{WEBSITE}/issues"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_links_cover_their_words() {
        let text: Vec<u16> = ABOUT.encode_utf16().collect();
        for (words, _) in ABOUT_LINKS {
            let range = utf16_range(ABOUT, words).expect("the words are in the text");
            let linked = &text[range.location..range.location + range.length];
            assert_eq!(String::from_utf16(linked).unwrap(), words);
        }
    }

    #[test]
    fn every_action_survives_the_trip_through_a_menu_item() {
        for action in Action::ALL {
            assert_eq!(Action::from_tag(action.tag()), Some(action));
        }
        assert_eq!(Action::from_tag(-1), None);
        assert_eq!(Action::from_tag(99), None);
    }

    #[test]
    fn a_running_scan_cannot_be_thrown_away() {
        let during = |phase| Now {
            phase,
            has_files: true,
        };
        assert!(!Action::NewScan.is_possible(during(Phase::Scanning)));
        assert!(!Action::OpenImage.is_possible(during(Phase::Scanning)));
        assert!(Action::NewScan.is_possible(during(Phase::Done)));
        assert!(Action::About.is_possible(during(Phase::Scanning)));
    }
}
