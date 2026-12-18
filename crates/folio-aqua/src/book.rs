//! Book presentation: generated placeholder covers and library grid tiles.

use iced::widget::{button, column, container, progress_bar, text};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Shadow, Theme, Vector, font, gradient,
};

use crate::theme::{tokens, ui_font, ui_font_weight};
use crate::tokens::{metrics, radius, text_size};

/// Cover palettes for books without artwork: (top, bottom) gradient stops.
const COVER_PALETTES: [(Color, Color); 6] = [
    (
        Color::from_rgb8(0x6E, 0x5B, 0xFF),
        Color::from_rgb8(0x2A, 0x1F, 0x7A),
    ),
    (
        Color::from_rgb8(0xFF, 0xB1, 0x5C),
        Color::from_rgb8(0xD9, 0x48, 0x0F),
    ),
    (
        Color::from_rgb8(0x4C, 0xC9, 0xA6),
        Color::from_rgb8(0x13, 0x6F, 0x63),
    ),
    (
        Color::from_rgb8(0x5A, 0xB8, 0xFF),
        Color::from_rgb8(0x1C, 0x4E, 0xA8),
    ),
    (
        Color::from_rgb8(0xF7, 0x7F, 0x9B),
        Color::from_rgb8(0x9C, 0x26, 0x4E),
    ),
    (
        Color::from_rgb8(0x9A, 0xA3, 0xB5),
        Color::from_rgb8(0x3D, 0x45, 0x57),
    ),
];

/// Picks a stable cover palette for a title (FNV-1a hash).
pub fn cover_palette(title: &str) -> (Color, Color) {
    let hash = title.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    COVER_PALETTES[hash as usize % COVER_PALETTES.len()]
}

/// A generated cover showing the title and author on a gradient.
///
/// Text is omitted on covers narrower than 80 px (list rows).
pub fn placeholder_cover<'a, Message: 'a>(
    title: &'a str,
    author: String,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let (top, bottom) = cover_palette(title);

    let content: Element<'a, Message> = if width >= 80.0 {
        column![
            text(title)
                .size(15)
                .font(ui_font_weight(font::Weight::Semibold))
                .color(Color::WHITE),
            text(author)
                .size(text_size::FOOTNOTE + 1.0)
                .font(ui_font())
                .color(Color {
                    a: 0.8,
                    ..Color::WHITE
                }),
        ]
        .spacing(6)
        .into()
    } else {
        iced::widget::space().into()
    };

    container(content)
        .padding(if width >= 80.0 { 14 } else { 0 })
        .width(width)
        .height(height)
        .clip(true)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Gradient(
                gradient::Linear::new(std::f32::consts::PI)
                    .add_stop(0.0, top)
                    .add_stop(1.0, bottom)
                    .into(),
            )),
            border: Border::default().rounded(radius::COVER),
            ..container::Style::default()
        })
        .into()
}

/// The size at which a cover of `pixels` (width, height) fits a `width` × `height`
/// box without cropping. Unknown sizes fill the box.
pub fn fit_cover(width: f32, height: f32, pixels: Option<(u32, u32)>) -> (f32, f32) {
    let Some((w, h)) = pixels.filter(|&(w, h)| w > 0 && h > 0) else {
        return (width, height);
    };
    let aspect = w as f32 / h as f32;
    if aspect > width / height {
        (width, (width / aspect).round())
    } else {
        ((height * aspect).round(), height)
    }
}

/// A cover thumbnail loaded from disk, rounded and scaled to fit a `width` ×
/// `height` box at its own proportions, like the covers on a Books shelf.
/// `pixels` is the image's size, when known.
pub fn cover_image<'a, Message: 'a>(
    path: &std::path::Path,
    width: f32,
    height: f32,
    pixels: Option<(u32, u32)>,
) -> Element<'a, Message> {
    let (width, height) = fit_cover(width, height, pixels);
    iced::widget::image(path)
        .width(width)
        .height(height)
        .content_fit(iced::ContentFit::Fill)
        .border_radius(radius::COVER)
        .into()
}

/// A library list row: small cover, title and author, kind and status columns.
pub fn book_row<'a, Message: Clone + 'a>(
    cover: impl Into<Element<'a, Message>>,
    title: &'a str,
    author: String,
    kind: &'a str,
    status: String,
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let secondary = |content: String| {
        text(content)
            .size(text_size::CALLOUT)
            .font(ui_font())
            .wrapping(text::Wrapping::None)
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).secondary_label),
            })
    };

    button(
        iced::widget::row![
            container(cover).width(28).height(42),
            column![
                text(title)
                    .size(text_size::BODY)
                    .font(ui_font_weight(font::Weight::Medium))
                    .wrapping(text::Wrapping::None)
                    .style(|theme: &Theme| text::Style {
                        color: Some(tokens(theme).label),
                    }),
                secondary(author),
            ]
            .spacing(2)
            .width(Length::FillPortion(5))
            .clip(true),
            secondary(kind.to_owned()).width(Length::FillPortion(1)),
            secondary(status).width(Length::FillPortion(1)),
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([5, 12])
    .on_press(on_press)
    .style(move |theme: &Theme, status| {
        let t = tokens(theme);
        let background = if selected {
            Some(t.selection)
        } else if matches!(status, button::Status::Hovered) {
            Some(t.hover)
        } else {
            None
        };
        button::Style {
            background: background.map(Background::Color),
            border: Border::default().rounded(radius::CONTROL),
            ..button::Style::default()
        }
    })
    .into()
}

/// A library grid tile: cover with shadow, then title, author and reading progress.
///
/// `progress` is `None` for unopened books and `Some(0.0..=1.0)` otherwise.
pub fn book_tile<'a, Message: Clone + 'a>(
    cover: impl Into<Element<'a, Message>>,
    title: &'a str,
    author: String,
    progress: Option<f32>,
    on_press: Message,
) -> Element<'a, Message> {
    let framed_cover = container(cover).style(|theme: &Theme| container::Style {
        border: Border::default().rounded(radius::COVER),
        shadow: Shadow {
            color: tokens(theme).shadow,
            offset: Vector::new(0.0, 3.0),
            blur_radius: 10.0,
        },
        ..container::Style::default()
    });
    // Covers of any shape stand on the same shelf line.
    let framed_cover = container(framed_cover)
        .width(metrics::COVER_WIDTH)
        .height(metrics::COVER_HEIGHT)
        .align_x(Alignment::Start)
        .align_y(Alignment::End);

    let status: Element<'a, Message> = match progress {
        None => text("NEW")
            .size(text_size::FOOTNOTE)
            .font(ui_font_weight(font::Weight::Semibold))
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).accent),
            })
            .into(),
        Some(p) if p >= 1.0 => text("FINISHED")
            .size(text_size::FOOTNOTE)
            .font(ui_font_weight(font::Weight::Semibold))
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).secondary_label),
            })
            .into(),
        Some(p) => progress_bar(0.0..=1.0, p)
            .length(48)
            .girth(3)
            .style(|theme: &Theme| {
                let t = tokens(theme);
                progress_bar::Style {
                    background: Background::Color(t.recessed),
                    bar: Background::Color(t.secondary_label),
                    border: Border::default().rounded(1.5),
                }
            })
            .into(),
    };

    button(
        column![
            framed_cover,
            column![
                text(title)
                    .size(text_size::BODY)
                    .font(ui_font_weight(font::Weight::Medium))
                    .wrapping(text::Wrapping::None)
                    .style(|theme: &Theme| text::Style {
                        color: Some(tokens(theme).label),
                    }),
                text(author)
                    .size(text_size::CALLOUT)
                    .font(ui_font())
                    .wrapping(text::Wrapping::None)
                    .style(|theme: &Theme| text::Style {
                        color: Some(tokens(theme).secondary_label),
                    }),
                status,
            ]
            .spacing(3)
            .width(metrics::COVER_WIDTH)
            .clip(true),
        ]
        .spacing(10)
        .align_x(Alignment::Start),
    )
    .padding(0)
    .width(Length::Shrink)
    .on_press(on_press)
    .style(|_theme: &Theme, _status| button::Style::default())
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_fit_without_cropping() {
        // A 4:5 cover in a 2:3 box: full width, shorter.
        assert_eq!(fit_cover(140.0, 210.0, Some((640, 795))), (140.0, 174.0));
        // A tall, narrow cover: full height, narrower.
        assert_eq!(fit_cover(140.0, 210.0, Some((100, 200))), (105.0, 210.0));
        // An exact 2:3 cover fills the box.
        assert_eq!(fit_cover(140.0, 210.0, Some((280, 420))), (140.0, 210.0));
        // Unknown or broken sizes fill the box.
        assert_eq!(fit_cover(140.0, 210.0, None), (140.0, 210.0));
        assert_eq!(fit_cover(140.0, 210.0, Some((0, 10))), (140.0, 210.0));
    }

    #[test]
    fn cover_palette_is_stable() {
        assert_eq!(cover_palette("Moby-Dick"), cover_palette("Moby-Dick"));
    }

    #[test]
    fn cover_palette_varies_between_titles() {
        let titles = [
            "Emma",
            "Dracula",
            "Middlemarch",
            "Walden",
            "Ulysses",
            "Persuasion",
        ];
        let distinct: std::collections::HashSet<_> = titles
            .iter()
            .map(|t| format!("{:?}", cover_palette(t)))
            .collect();
        assert!(distinct.len() > 1);
    }
}
