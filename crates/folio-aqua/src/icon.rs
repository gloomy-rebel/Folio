//! Monochrome line icons drawn on a 24 × 24 grid.
//!
//! Icons are stroked in black and tinted at draw time, so one SVG serves every
//! appearance and state.

use std::sync::LazyLock;

use iced::widget::svg::{self, Svg};
use iced::{Color, Length};

/// The icons used by Folio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Icon {
    Home,
    Library,
    Bookmark,
    Finished,
    Book,
    Headphones,
    Document,
    OpenBook,
    List,
    Grid,
    Plus,
    Search,
    Sidebar,
    Sort,
    ChevronDown,
    Gear,
    Folder,
    ChevronLeft,
    ChevronRight,
    Close,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Previous,
    Next,
    Quiet,
    Loud,
    Moon,
    Pencil,
    Comic,
    Speaker,
    Stop,
}

impl Icon {
    /// Every icon, for galleries and tests.
    pub const ALL: [Icon; 33] = [
        Icon::Home,
        Icon::Library,
        Icon::Bookmark,
        Icon::Finished,
        Icon::Book,
        Icon::Headphones,
        Icon::Document,
        Icon::OpenBook,
        Icon::List,
        Icon::Grid,
        Icon::Plus,
        Icon::Search,
        Icon::Sidebar,
        Icon::Sort,
        Icon::ChevronDown,
        Icon::Gear,
        Icon::Folder,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::Close,
        Icon::Play,
        Icon::Pause,
        Icon::SkipBack,
        Icon::SkipForward,
        Icon::Previous,
        Icon::Next,
        Icon::Quiet,
        Icon::Loud,
        Icon::Moon,
        Icon::Pencil,
        Icon::Comic,
        Icon::Speaker,
        Icon::Stop,
    ];

    /// The SVG path data of the icon.
    fn body(self) -> &'static str {
        match self {
            Icon::Home => {
                r#"<path d="M3.5 10.5 12 3.5l8.5 7"/><path d="M5.5 9v10.5a1 1 0 0 0 1 1H10v-6h4v6h3.5a1 1 0 0 0 1-1V9"/>"#
            }
            Icon::Library => {
                r#"<rect x="3" y="4" width="4.5" height="16" rx="1"/><rect x="9.5" y="4" width="4.5" height="16" rx="1"/><path d="m15.8 5.6 3.6-.9 3.1 14.5-3.6.9z"/>"#
            }
            Icon::Bookmark => {
                r#"<path d="M7 3.5h10a1 1 0 0 1 1 1v16l-6-4-6 4v-16a1 1 0 0 1 1-1z"/>"#
            }
            Icon::Finished => {
                r#"<circle cx="12" cy="12" r="8.5"/><path d="m8.3 12.3 2.6 2.6 4.9-5.6"/>"#
            }
            Icon::Book => {
                r#"<path d="M5 18.5V5a2 2 0 0 1 2-2h12v14H7a2 2 0 0 0-2 2 2 2 0 0 0 2 2h12"/><path d="M9 7h6"/>"#
            }
            Icon::Headphones => {
                r#"<path d="M4 17v-5a8 8 0 0 1 16 0v5"/><rect x="3.5" y="13.5" width="4.5" height="7" rx="1.5"/><rect x="16" y="13.5" width="4.5" height="7" rx="1.5"/>"#
            }
            Icon::Document => {
                r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/><path d="M9 13h6M9 17h4"/>"#
            }
            Icon::OpenBook => {
                r#"<path d="M3 5.5h5.5A3.5 3.5 0 0 1 12 9v11a2.5 2.5 0 0 0-2.5-2.5H3z"/><path d="M21 5.5h-5.5A3.5 3.5 0 0 0 12 9v11a2.5 2.5 0 0 1 2.5-2.5H21z"/>"#
            }
            Icon::List => {
                r#"<path d="M9 6.5h11M9 12h11M9 17.5h11"/><circle cx="4.5" cy="6.5" r=".6"/><circle cx="4.5" cy="12" r=".6"/><circle cx="4.5" cy="17.5" r=".6"/>"#
            }
            Icon::Grid => {
                r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>"#
            }
            Icon::Close => r#"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>"#,
            Icon::Play => {
                r#"<path fill="black" d="M8 5.2v13.6a.8.8 0 0 0 1.2.7l11-6.8a.8.8 0 0 0 0-1.4l-11-6.8a.8.8 0 0 0-1.2.7z"/>"#
            }
            Icon::Pause => {
                r#"<rect fill="black" x="6.5" y="5" width="3.6" height="14" rx=".8"/><rect fill="black" x="13.9" y="5" width="3.6" height="14" rx=".8"/>"#
            }
            Icon::SkipBack => {
                r#"<path d="M5.2 7.8A8.6 8.6 0 1 1 3.4 13"/><path d="M8.6 3.2 4.8 7.6l5.4 1.6"/>"#
            }
            Icon::SkipForward => {
                r#"<path d="M18.8 7.8A8.6 8.6 0 1 0 20.6 13"/><path d="m15.4 3.2 3.8 4.4-5.4 1.6"/>"#
            }
            Icon::Previous => {
                r#"<path fill="black" d="M18.5 6.3v11.4a.6.6 0 0 1-1 .5l-8.2-5.7a.6.6 0 0 1 0-1l8.2-5.7a.6.6 0 0 1 1 .5z"/><path d="M6 6v12"/>"#
            }
            Icon::Next => {
                r#"<path fill="black" d="M5.5 6.3v11.4a.6.6 0 0 0 1 .5l8.2-5.7a.6.6 0 0 0 0-1L6.5 5.8a.6.6 0 0 0-1 .5z"/><path d="M18 6v12"/>"#
            }
            Icon::Quiet => r#"<path fill="black" d="M5 9.5h3l4-3.5v12l-4-3.5H5z"/>"#,
            Icon::Loud => {
                r#"<path fill="black" d="M3.5 9.5h3l4-3.5v12l-4-3.5h-3z"/><path d="M14 9.2a4 4 0 0 1 0 5.6M16.6 6.6a7.6 7.6 0 0 1 0 10.8"/>"#
            }
            Icon::Moon => r#"<path d="M19.5 14.2A8 8 0 0 1 9.8 4.5a8 8 0 1 0 9.7 9.7z"/>"#,
            Icon::Pencil => r#"<path d="m5 19 1-4L16.5 4.5l3 3L9 18z"/><path d="m14.5 6.5 3 3"/>"#,
            Icon::Comic => {
                r#"<rect x="3.5" y="4" width="17" height="16" rx="2"/><path d="M13 4v8M3.5 12h17M9 12v8"/>"#
            }
            Icon::Speaker => {
                r#"<path d="M4 9.5h3.5l4.5-4v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>"#
            }
            Icon::Stop => r#"<rect x="6.5" y="6.5" width="11" height="11" rx="1.5"/>"#,
            Icon::Plus => r#"<path d="M12 5v14M5 12h14"/>"#,
            Icon::Search => {
                r#"<circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 4.5 4.5"/>"#
            }
            Icon::Sidebar => {
                r#"<rect x="3" y="4.5" width="18" height="15" rx="2.5"/><path d="M9.5 4.5v15M5.5 8.5h1.5M5.5 11.5h1.5"/>"#
            }
            Icon::Sort => {
                r#"<path d="M7.5 4v16M4 7.5 7.5 4 11 7.5M16.5 20V4M13 16.5l3.5 3.5 3.5-3.5"/>"#
            }
            Icon::ChevronDown => r#"<path d="m6.5 9.5 5.5 5.5 5.5-5.5"/>"#,
            Icon::ChevronLeft => r#"<path d="m14.5 5.5-6.5 6.5 6.5 6.5"/>"#,
            Icon::ChevronRight => r#"<path d="m9.5 5.5 6.5 6.5-6.5 6.5"/>"#,
            Icon::Gear => {
                r#"<circle cx="12" cy="12" r="3"/><path d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6"/><circle cx="12" cy="12" r="6.5"/>"#
            }
            Icon::Folder => {
                r#"<path d="M3.5 7V6a1.5 1.5 0 0 1 1.5-1.5h4.2l2 2.2H19a1.5 1.5 0 0 1 1.5 1.5v9.3A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z"/><path d="M3.5 9.5h17"/>"#
            }
        }
    }

    /// The complete SVG document of the icon.
    pub fn svg_document(self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
            self.body()
        )
    }

    /// A cached SVG handle for the icon.
    pub fn handle(self) -> svg::Handle {
        static HANDLES: LazyLock<Vec<svg::Handle>> = LazyLock::new(|| {
            Icon::ALL
                .iter()
                .map(|i| svg::Handle::from_memory(i.svg_document().into_bytes()))
                .collect()
        });
        HANDLES[self as usize].clone()
    }
}

/// An icon widget of `size` logical pixels, tinted with `color`.
pub fn icon<'a>(icon: Icon, size: f32, color: Color) -> Svg<'a> {
    iced::widget::svg(icon.handle())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme, _status| svg::Style { color: Some(color) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_well_formed_svg() {
        for i in Icon::ALL {
            let doc = i.svg_document();
            assert!(doc.starts_with("<svg") && doc.ends_with("</svg>"), "{i:?}");
            assert_eq!(
                doc.matches('"').count() % 2,
                0,
                "{i:?} has unbalanced quotes"
            );
            assert_eq!(
                Icon::ALL[i as usize],
                i,
                "ALL must follow declaration order"
            );
        }
    }
}
