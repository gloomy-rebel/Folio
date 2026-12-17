//! Building iced [`Theme`]s from the Aqua tokens and resolving tokens back from a theme.

use iced::theme::{Mode, Palette};
use iced::{Color, Font, Theme, font};

use crate::tokens::{DARK, LIGHT, Tokens};

/// Creates the Folio theme for the given system appearance.
///
/// [`Mode::None`] (appearance unknown) falls back to light, like macOS.
pub fn theme(mode: Mode) -> Theme {
    let (name, t) = match mode {
        Mode::Dark => ("Aqua Dark", DARK),
        Mode::Light | Mode::None => ("Aqua Light", LIGHT),
    };

    Theme::custom(
        name,
        Palette {
            background: t.content,
            text: t.label,
            primary: t.accent,
            success: t.traffic_zoom,
            warning: t.traffic_minimize,
            danger: t.traffic_close,
        },
    )
}

/// Returns the tokens matching a theme's appearance.
pub fn tokens(theme: &Theme) -> &'static Tokens {
    if theme.extended_palette().is_dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// The application background colour to pass to iced's `Application::style`.
///
/// With a translucent window the background must stay transparent so the
/// sidebar can show the blurred desktop behind it.
pub fn window_background(theme: &Theme, translucent: bool) -> Color {
    if translucent {
        Color::TRANSPARENT
    } else {
        tokens(theme).content
    }
}

/// The platform UI font: San Francisco on macOS, Segoe UI on Windows and the
/// desktop's default sans-serif elsewhere.
pub const fn ui_font() -> Font {
    if cfg!(target_os = "macos") {
        Font::with_name(".AppleSystemUIFont")
    } else if cfg!(target_os = "windows") {
        Font::with_name("Segoe UI")
    } else {
        Font::DEFAULT
    }
}

/// The UI font at a given weight.
pub const fn ui_font_weight(weight: font::Weight) -> Font {
    Font {
        weight,
        ..ui_font()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_round_trips_through_tokens() {
        assert!(!tokens(&theme(Mode::Light)).is_dark);
        assert!(tokens(&theme(Mode::Dark)).is_dark);
        assert!(!tokens(&theme(Mode::None)).is_dark);
    }

    #[test]
    fn translucent_window_background_is_transparent() {
        let t = theme(Mode::Light);
        assert!(window_background(&t, true).a.abs() < f32::EPSILON);
        assert!((window_background(&t, false).a - 1.0).abs() < f32::EPSILON);
    }
}
