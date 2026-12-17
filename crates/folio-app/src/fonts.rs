//! Reading fonts offered in the reader, limited to those installed on this system.

use std::collections::HashSet;
use std::sync::LazyLock;

use iced::Font;
use iced::advanced::graphics::text::font_system;

/// Candidate reading fonts, serif first. Only installed ones are offered.
const CANDIDATES: [&str; 22] = [
    "Charter",
    "Georgia",
    "Iowan Old Style",
    "Palatino",
    "Palatino Linotype",
    "Baskerville",
    "Book Antiqua",
    "Cambria",
    "Constantia",
    "Literata",
    "Noto Serif",
    "DejaVu Serif",
    "Liberation Serif",
    "Times New Roman",
    "Avenir Next",
    "Helvetica Neue",
    "Segoe UI",
    "Verdana",
    "Noto Sans",
    "DejaVu Sans",
    "Ubuntu",
    "Arial",
];

/// Label of the generic fallback used when none of the candidates is installed.
pub const SYSTEM_SERIF: &str = "System Serif";

static INSTALLED: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let Ok(mut system) = font_system().write() else {
        return vec![SYSTEM_SERIF];
    };
    let families: HashSet<String> = system
        .raw()
        .db()
        .faces()
        .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .collect();
    let mut fonts: Vec<&'static str> = CANDIDATES
        .into_iter()
        .filter(|name| families.contains(*name))
        .collect();
    fonts.push(SYSTEM_SERIF);
    fonts
});

/// Installed reading fonts, in menu order.
pub fn available() -> &'static [&'static str] {
    &INSTALLED
}

/// The font for a saved family name, falling back to the first installed one.
pub fn resolve(name: &str) -> (&'static str, Font) {
    let fonts = available();
    let chosen = fonts
        .iter()
        .find(|f| **f == name)
        .or_else(|| fonts.first())
        .copied()
        .unwrap_or(SYSTEM_SERIF);
    let font = if chosen == SYSTEM_SERIF {
        Font {
            family: iced::font::Family::Serif,
            ..Font::DEFAULT
        }
    } else {
        Font::with_name(chosen)
    };
    (chosen, font)
}
