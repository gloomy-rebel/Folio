//! Design tokens: the colours, metrics and type scale of the Aqua look.
//!
//! Values follow the macOS Human Interface Guidelines' semantic colour roles
//! (label hierarchy, separators, materials) for light and dark appearance.

use iced::Color;

/// Builds a colour from 8-bit RGB components and an alpha in `0.0..=1.0`.
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

/// Semantic colours for one appearance (light or dark).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    /// `true` for the dark appearance.
    pub is_dark: bool,
    /// Main content area background.
    pub content: Color,
    /// Sidebar background when the window has a blurred, translucent backdrop.
    pub sidebar_translucent: Color,
    /// Sidebar background when no translucency is available.
    pub sidebar_opaque: Color,
    /// Primary text.
    pub label: Color,
    /// Secondary text (subtitles, authors).
    pub secondary_label: Color,
    /// Tertiary text (section headers, placeholders).
    pub tertiary_label: Color,
    /// Hairline separators.
    pub separator: Color,
    /// Accent / tint colour.
    pub accent: Color,
    /// Text drawn on top of the accent colour.
    pub on_accent: Color,
    /// Background of the selected sidebar row.
    pub selection: Color,
    /// Background of a hovered borderless control.
    pub hover: Color,
    /// Background of a pressed borderless control.
    pub pressed: Color,
    /// Background of bezeled controls (push buttons, selected segment).
    pub control: Color,
    /// Border of bezeled controls.
    pub control_border: Color,
    /// Background of recessed controls (search field, segmented track).
    pub recessed: Color,
    /// Drop shadow colour for raised elements and book covers.
    pub shadow: Color,
    /// Traffic light: close.
    pub traffic_close: Color,
    /// Traffic light: minimise.
    pub traffic_minimize: Color,
    /// Traffic light: zoom.
    pub traffic_zoom: Color,
}

impl Tokens {
    /// Flattens a translucent colour onto the content background.
    ///
    /// SVG tinting ignores alpha, so icon colours must be opaque.
    pub fn solid(&self, c: Color) -> Color {
        let bg = self.content;
        Color {
            r: c.r * c.a + bg.r * (1.0 - c.a),
            g: c.g * c.a + bg.g * (1.0 - c.a),
            b: c.b * c.a + bg.b * (1.0 - c.a),
            a: 1.0,
        }
    }
}

/// Light appearance.
pub const LIGHT: Tokens = Tokens {
    is_dark: false,
    content: rgba(255, 255, 255, 1.0),
    sidebar_translucent: rgba(232, 232, 236, 0.72),
    sidebar_opaque: rgba(240, 240, 243, 1.0),
    label: rgba(0, 0, 0, 0.85),
    secondary_label: rgba(0, 0, 0, 0.50),
    tertiary_label: rgba(0, 0, 0, 0.30),
    separator: rgba(0, 0, 0, 0.10),
    accent: rgba(0, 122, 255, 1.0),
    on_accent: rgba(255, 255, 255, 1.0),
    selection: rgba(0, 0, 0, 0.09),
    hover: rgba(0, 0, 0, 0.05),
    pressed: rgba(0, 0, 0, 0.10),
    control: rgba(255, 255, 255, 1.0),
    control_border: rgba(0, 0, 0, 0.12),
    recessed: rgba(0, 0, 0, 0.06),
    shadow: rgba(0, 0, 0, 0.18),
    traffic_close: rgba(255, 95, 87, 1.0),
    traffic_minimize: rgba(254, 188, 46, 1.0),
    traffic_zoom: rgba(40, 200, 64, 1.0),
};

/// Dark appearance.
pub const DARK: Tokens = Tokens {
    is_dark: true,
    content: rgba(30, 30, 32, 1.0),
    sidebar_translucent: rgba(44, 44, 48, 0.70),
    sidebar_opaque: rgba(40, 40, 43, 1.0),
    label: rgba(255, 255, 255, 0.88),
    secondary_label: rgba(255, 255, 255, 0.55),
    tertiary_label: rgba(255, 255, 255, 0.28),
    separator: rgba(255, 255, 255, 0.09),
    accent: rgba(10, 132, 255, 1.0),
    on_accent: rgba(255, 255, 255, 1.0),
    selection: rgba(255, 255, 255, 0.10),
    hover: rgba(255, 255, 255, 0.06),
    pressed: rgba(255, 255, 255, 0.12),
    control: rgba(255, 255, 255, 0.14),
    control_border: rgba(255, 255, 255, 0.06),
    recessed: rgba(255, 255, 255, 0.08),
    shadow: rgba(0, 0, 0, 0.45),
    traffic_close: rgba(255, 95, 87, 1.0),
    traffic_minimize: rgba(254, 188, 46, 1.0),
    traffic_zoom: rgba(40, 200, 64, 1.0),
};

/// Corner radii.
pub mod radius {
    /// Small controls: buttons, search fields, sidebar rows.
    pub const CONTROL: f32 = 6.0;
    /// Segmented control track.
    pub const SEGMENTED: f32 = 7.0;
    /// Book covers.
    pub const COVER: f32 = 4.0;
    /// Popovers and sheets.
    pub const PANEL: f32 = 10.0;
}

/// Layout metrics in logical pixels.
pub mod metrics {
    /// Height of the unified toolbar / title bar.
    pub const TOOLBAR_HEIGHT: f32 = 52.0;
    /// Default sidebar width.
    pub const SIDEBAR_WIDTH: f32 = 220.0;
    /// Height of a sidebar row.
    pub const SIDEBAR_ROW: f32 = 28.0;
    /// Diameter of a traffic-light button.
    pub const TRAFFIC_LIGHT: f32 = 12.0;
    /// Gap between traffic-light buttons.
    pub const TRAFFIC_GAP: f32 = 8.0;
    /// Width of a book cover in the library grid.
    pub const COVER_WIDTH: f32 = 140.0;
    /// Height of a book cover in the library grid.
    pub const COVER_HEIGHT: f32 = 210.0;
}

/// Type scale (points), modelled on the macOS text styles.
pub mod text_size {
    /// Large title (toolbar heading).
    pub const LARGE_TITLE: f32 = 22.0;
    /// Title 2 (empty-state heading).
    pub const TITLE: f32 = 17.0;
    /// Body text.
    pub const BODY: f32 = 13.0;
    /// Subheadline (authors, sidebar section headers).
    pub const CALLOUT: f32 = 12.0;
    /// Footnotes and badges.
    pub const FOOTNOTE: f32 = 10.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    #[test]
    fn rgba_converts_components() {
        let c = rgba(255, 0, 51, 0.5);
        assert!((c.r - 1.0).abs() < f32::EPSILON);
        assert!(c.g.abs() < f32::EPSILON);
        assert!((c.b - 0.2).abs() < 1e-6);
        assert!((c.a - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn appearances_have_expected_contrast() {
        assert!(luminance(LIGHT.content) > 0.9);
        assert!(luminance(DARK.content) < 0.2);
        const { assert!(!LIGHT.is_dark && DARK.is_dark) };
    }

    #[test]
    fn solid_blends_onto_content() {
        let c = LIGHT.solid(Color {
            a: 0.5,
            ..Color::BLACK
        });
        assert!((c.r - 0.5).abs() < 1e-6 && (c.a - 1.0).abs() < f32::EPSILON);
        assert_eq!(DARK.solid(DARK.accent), DARK.accent);
    }

    #[test]
    fn label_hierarchy_fades() {
        for t in [LIGHT, DARK] {
            assert!(t.label.a > t.secondary_label.a);
            assert!(t.secondary_label.a > t.tertiary_label.a);
        }
    }
}
