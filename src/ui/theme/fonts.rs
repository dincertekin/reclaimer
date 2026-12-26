//! The app's typeface and text sizes, the same on every system.
//!
//! Atkinson Hyperlegible Next was drawn by the Braille Institute for people
//! with low vision: letters that are easily confused, such as I, l and 1 or
//! O and 0, look clearly different. It's in `fonts/` with its licence.

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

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

const REGULAR: &str = "regular";
const SEMIBOLD: &str = "semibold";

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// The system's own font, only for letters ours lacks: it covers Latin
/// alphabets, but file names can be in Greek or Cyrillic too.
const SYSTEM_FONTS: &[&str] = if cfg!(target_os = "macos") {
    &["/System/Library/Fonts/SFNS.ttf"]
} else if cfg!(windows) {
    &[r"C:\Windows\Fonts\segoeui.ttf"]
} else {
    // Linux has no one system font: the common ones, where the big
    // distributions install them.
    &[
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    ]
};

/// Makes our font, and the icon font, available to egui.
pub(super) fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    icons::add_font(&mut fonts);
    // Behind ours: the system's font, then egui's built-in ones, for symbols.
    let mut fallbacks = fonts.families[&FontFamily::Proportional].clone();
    if let Some(bytes) = SYSTEM_FONTS
        .iter()
        .find_map(|path| std::fs::read(path).ok())
    {
        let system = FontData::from_owned(bytes);
        fonts.font_data.insert("system".into(), Arc::new(system));
        fallbacks.insert(0, "system".into());
    }
    let ours: [(&str, FontFamily, &'static [u8]); 2] = [
        (
            REGULAR,
            FontFamily::Proportional,
            include_bytes!("../../../fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
        ),
        (
            SEMIBOLD,
            FontFamily::Name(SEMIBOLD.into()),
            include_bytes!("../../../fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
        ),
    ];
    for (name, family, bytes) in ours {
        let font = FontData::from_static(bytes);
        fonts.font_data.insert(name.into(), Arc::new(font));
        let mut list = fallbacks.clone();
        list.insert(0, name.into());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_font_has_the_letters_of_latin_alphabets() {
        let ctx = egui::Context::default();
        // Without the fallbacks, which would hide a missing letter.
        let mut fonts = FontDefinitions::empty();
        let bytes = include_bytes!("../../../fonts/AtkinsonHyperlegibleNext-Regular.ttf");
        fonts
            .font_data
            .insert(REGULAR.into(), Arc::new(FontData::from_static(bytes)));
        fonts
            .families
            .insert(FontFamily::Proportional, vec![REGULAR.into()]);
        fonts
            .families
            .insert(FontFamily::Monospace, vec![REGULAR.into()]);
        ctx.set_fonts(fonts);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        for text in [
            "çğıöşü ÇĞİÖŞÜ",
            "äßéèñåøæ łżźć ěřů őű",
            "\u{2019}\u{2026}\u{2014}\u{00B7}",
        ] {
            for letter in text.chars().filter(|c| !c.is_whitespace()) {
                let known = ctx.fonts_mut(|fonts| fonts.has_glyph(&regular(BODY), letter));
                assert!(known, "no {letter:?}");
            }
        }
    }
}
