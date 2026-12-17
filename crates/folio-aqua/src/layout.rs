//! Window-level building blocks: sidebar, toolbar, separators and empty states.

use iced::widget::{Column, button, column, container, row, space, text};
use iced::{Alignment, Background, Border, Element, Length, Theme, font};

use crate::icon::{Icon, icon};
use crate::theme::{tokens, ui_font, ui_font_weight};
use crate::tokens::{metrics, radius, text_size};

/// The sidebar column, with a translucent (vibrant) or opaque background.
pub fn sidebar<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    translucent: bool,
) -> Element<'a, Message> {
    container(content)
        .width(metrics::SIDEBAR_WIDTH)
        .height(Length::Fill)
        .style(move |theme: &Theme| {
            let t = tokens(theme);
            container::Style {
                background: Some(Background::Color(if translucent {
                    t.sidebar_translucent
                } else {
                    t.sidebar_opaque
                })),
                ..container::Style::default()
            }
        })
        .into()
}

/// A small, dimmed sidebar section heading such as "Library".
pub fn sidebar_section<'a, Message: 'a>(title: &'a str) -> Element<'a, Message> {
    container(
        text(title)
            .size(text_size::FOOTNOTE + 1.0)
            .font(ui_font_weight(font::Weight::Semibold))
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).tertiary_label),
            }),
    )
    .padding(iced::Padding {
        top: 14.0,
        right: 10.0,
        bottom: 4.0,
        left: 10.0,
    })
    .into()
}

/// A selectable sidebar row with an icon and a label.
pub fn sidebar_item<'a, Message: Clone + 'a>(
    glyph: Icon,
    label: &'a str,
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let tinted = icon(glyph, 16.0, iced::Color::BLACK).style(move |theme: &Theme, _| {
        let t = tokens(theme);
        iced::widget::svg::Style {
            color: Some(t.solid(if selected { t.label } else { t.accent })),
        }
    });

    button(
        container(
            row![
                tinted,
                text(label)
                    .size(text_size::BODY)
                    .font(ui_font())
                    .style(|theme: &Theme| text::Style {
                        color: Some(tokens(theme).label),
                    })
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .height(Length::Fill)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(metrics::SIDEBAR_ROW)
    .padding([0, 8])
    .on_press(on_press)
    .style(move |theme: &Theme, status| {
        let t = tokens(theme);
        let background = if selected {
            Some(t.selection)
        } else if status == button::Status::Pressed {
            Some(t.hover)
        } else {
            None
        };
        button::Style {
            background: background.map(Background::Color),
            text_color: t.label,
            border: Border::default().rounded(radius::CONTROL),
            ..button::Style::default()
        }
    })
    .into()
}

/// The unified toolbar: a large title on the left and controls on the right.
pub fn toolbar<'a, Message: 'a>(
    title: &'a str,
    trailing: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        row![
            text(title)
                .size(text_size::LARGE_TITLE)
                .font(ui_font_weight(font::Weight::Semibold))
                .style(|theme: &Theme| text::Style {
                    color: Some(tokens(theme).label),
                }),
            space().width(Length::Fill),
            trailing.into(),
        ]
        .align_y(Alignment::Center),
    )
    .height(metrics::TOOLBAR_HEIGHT)
    .padding([0, 24])
    .align_y(Alignment::Center)
    .into()
}

/// A one-pixel hairline separator. `vertical` selects its orientation.
pub fn separator<'a, Message: 'a>(vertical: bool) -> Element<'a, Message> {
    let line = container(space()).style(|theme: &Theme| container::Style {
        background: Some(Background::Color(tokens(theme).separator)),
        ..container::Style::default()
    });

    if vertical {
        line.width(1).height(Length::Fill).into()
    } else {
        line.height(1).width(Length::Fill).into()
    }
}

/// A centred empty-state placeholder: large glyph, title, message and optional action.
pub fn empty_state<'a, Message: 'a>(
    glyph: Icon,
    title: &'a str,
    message: &'a str,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut content: Column<'a, Message> = column![
        icon(glyph, 56.0, iced::Color::BLACK).style(|theme: &Theme, _| {
            iced::widget::svg::Style {
                color: Some(tokens(theme).solid(tokens(theme).tertiary_label)),
            }
        }),
        text(title)
            .size(text_size::TITLE)
            .font(ui_font_weight(font::Weight::Semibold))
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).label),
            }),
        text(message)
            .size(text_size::BODY)
            .font(ui_font())
            .align_x(Alignment::Center)
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).secondary_label),
            }),
    ]
    .spacing(8)
    .max_width(340)
    .align_x(Alignment::Center);

    if let Some(action) = action {
        content = content.push(space().height(6)).push(action);
    }

    container(content).center(Length::Fill).into()
}
