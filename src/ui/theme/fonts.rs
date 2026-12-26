//! The operating system's own typeface, loaded from where it is installed,
//! in five sizes that are the same on every system.

use eframe::egui::{
    self, FontData, FontDefinitions, FontFamily, FontId, FontTweak, epaint::text::VariationCoords,
};
use std::sync::{Arc, OnceLock};

use crate::ui::icons;

/// Secondary text: details, counts, badges. Nothing is smaller.
pub const SMALL: f32 = 13.0;
/// Most text: names, buttons, explanations.
pub const BODY: f32 = 15.0;
/// What a panel or a message is about.
pub const HEADING: f32 = 17.0;
/// Over the whole window.
pub const TITLE: f32 = 20.0;
/// The one big line on the first screen.
pub const HERO: f32 = 28.0;

const SEMIBOLD: &str = "semibold";
/// Semibold for titles, where a variable font can draw at its display size.
const DISPLAY: &str = "display";
/// From this size up, text counts as a title.
const DISPLAY_SIZE: f32 = TITLE;

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    let family = if size >= DISPLAY_SIZE {
        DISPLAY
    } else {
        SEMIBOLD
    };
    FontId::new(size, FontFamily::Name(family.into()))
}

/// A typeface that may be installed with the operating system.
struct Typeface {
    regular: &'static str,
    semibold: &'static str,
    /// A variable font draws every weight from one file: how to set its
    /// axes for regular, semibold and display text.
    variable: Option<Axes>,
}

struct Axes {
    regular: f32,
    semibold: f32,
    /// Optical size for body text and for titles, if the font has that axis.
    opsz: Option<(f32, f32)>,
}

/// The system UI font, best first. Reading it from the system keeps the app
/// free of bundled font files and makes it look at home.
#[cfg(target_os = "macos")]
const TYPEFACES: &[Typeface] = &[Typeface {
    regular: "/System/Library/Fonts/SFNS.ttf",
    semibold: "/System/Library/Fonts/SFNS.ttf",
    variable: Some(Axes {
        regular: 400.0,
        semibold: 590.0,
        opsz: Some((17.0, 28.0)),
    }),
}];

#[cfg(windows)]
const TYPEFACES: &[Typeface] = &[Typeface {
    regular: r"C:\Windows\Fonts\segoeui.ttf",
    semibold: r"C:\Windows\Fonts\seguisb.ttf",
    variable: None,
}];

/// Linux has no one system font, so try the common ones, each where the
/// big distributions install it.
#[cfg(not(any(target_os = "macos", windows)))]
const TYPEFACES: &[Typeface] = &[
    // Ubuntu's desktop font since 23.10.
    Typeface {
        regular: "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf",
        semibold: "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf",
        variable: Some(Axes {
            regular: 400.0,
            semibold: 600.0,
            opsz: None,
        }),
    },
    Typeface {
        regular: "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        semibold: "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf",
        variable: None,
    },
    Typeface {
        regular: "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        semibold: "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
        variable: None,
    },
    Typeface {
        regular: "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        semibold: "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
        variable: None,
    },
    Typeface {
        regular: "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        semibold: "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
        variable: None,
    },
    Typeface {
        regular: "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        semibold: "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        variable: None,
    },
    Typeface {
        regular: "/usr/share/fonts/TTF/DejaVuSans.ttf",
        semibold: "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        variable: None,
    },
    Typeface {
        regular: "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        semibold: "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
        variable: None,
    },
];

/// The files of the first typeface found.
struct Loaded {
    face: &'static Typeface,
    regular: Vec<u8>,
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
                let semibold = (face.semibold != face.regular)
                    .then(|| std::fs::read(face.semibold).ok())
                    .flatten();
                Some(Loaded {
                    face,
                    regular,
                    semibold,
                })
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
        FontData::from_static(bytes).tweak(FontTweak {
            coords,
            ..Default::default()
        })
    };
    Some(match &loaded.face.variable {
        Some(axes) => {
            let (text, display) = (axes.opsz.map(|o| o.0), axes.opsz.map(|o| o.1));
            [
                at(regular, axes.regular, text),
                at(semibold, axes.semibold, text),
                at(semibold, axes.semibold, display),
            ]
        }
        None => [
            FontData::from_static(regular),
            FontData::from_static(semibold),
            FontData::from_static(semibold),
        ],
    })
}

/// Makes the system fonts, and the icon font, available to egui.
pub(super) fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    icons::add_font(&mut fonts);
    // egui's built-in fonts stay behind ours, for symbols ours may lack, and
    // as the whole font where no system font was found.
    let fallbacks = fonts.families[&FontFamily::Proportional].clone();
    let mut family = |name: &str, font: Option<FontData>| {
        let mut list = fallbacks.clone();
        if let Some(font) = font {
            fonts.font_data.insert(name.into(), Arc::new(font));
            list.insert(0, name.into());
        }
        fonts
            .families
            .insert(FontFamily::Name(name.into()), list.clone());
        list
    };
    let [regular, semibold, display] = match system_fonts() {
        Some([r, s, d]) => [Some(r), Some(s), Some(d)],
        None => [None, None, None],
    };
    let proportional = family("system", regular);
    family(SEMIBOLD, semibold);
    family(DISPLAY, display);
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    ctx.set_fonts(fonts);
}
