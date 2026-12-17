//! Buttons, search field and segmented control.

use iced::widget::{button, container, row, text, text_input};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme, Vector, font};

use crate::icon::{Icon, icon};
use crate::theme::{tokens, ui_font, ui_font_weight};
use crate::tokens::{radius, text_size};

/// Style of a borderless toolbar button: invisible until hovered.
pub fn borderless_button_style(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let background = match status {
        button::Status::Hovered => Some(t.hover),
        button::Status::Pressed => Some(t.pressed),
        button::Status::Active | button::Status::Disabled => None,
    };

    button::Style {
        background: background.map(Background::Color),
        text_color: if status == button::Status::Disabled {
            t.tertiary_label
        } else {
            t.secondary_label
        },
        border: Border::default().rounded(radius::CONTROL),
        ..button::Style::default()
    }
}

/// Style of a bezeled push button.
pub fn push_button_style(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let background = match (status, t.is_dark) {
        (button::Status::Pressed, true) => t.pressed,
        (button::Status::Pressed, false) => darken(t.control, 0.08),
        _ => t.control,
    };

    button::Style {
        background: Some(Background::Color(background)),
        text_color: if status == button::Status::Disabled {
            t.tertiary_label
        } else {
            t.label
        },
        border: Border::default()
            .rounded(radius::CONTROL)
            .width(0.5)
            .color(t.control_border),
        shadow: Shadow {
            color: iced::Color {
                a: 0.08,
                ..t.shadow
            },
            offset: Vector::new(0.0, 0.5),
            blur_radius: 1.0,
        },
        snap: true,
    }
}

/// Style of the default (accent-coloured) push button.
pub fn accent_button_style(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let background = match status {
        button::Status::Pressed => darken(t.accent, 0.12),
        button::Status::Disabled => iced::Color { a: 0.4, ..t.accent },
        button::Status::Active | button::Status::Hovered => t.accent,
    };

    button::Style {
        background: Some(Background::Color(background)),
        text_color: t.on_accent,
        border: Border::default().rounded(radius::CONTROL),
        shadow: Shadow {
            color: iced::Color { a: 0.2, ..t.shadow },
            offset: Vector::new(0.0, 0.5),
            blur_radius: 1.5,
        },
        snap: true,
    }
}

fn darken(c: iced::Color, amount: f32) -> iced::Color {
    iced::Color {
        r: c.r * (1.0 - amount),
        g: c.g * (1.0 - amount),
        b: c.b * (1.0 - amount),
        a: c.a,
    }
}

/// A square, borderless icon button as used in toolbars.
///
/// `on_press` of `None` renders the button disabled.
pub fn toolbar_button<'a, Message: Clone + 'a>(
    glyph: Icon,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let enabled = on_press.is_some();
    button(
        container(
            iced::widget::svg(glyph.handle())
                .width(18)
                .height(18)
                .style(move |theme: &Theme, _| {
                    let t = tokens(theme);
                    iced::widget::svg::Style {
                        color: Some(t.solid(if enabled {
                            t.secondary_label
                        } else {
                            t.tertiary_label
                        })),
                    }
                }),
        )
        .center(Length::Fill),
    )
    .width(30)
    .height(28)
    .padding(0)
    .on_press_maybe(on_press)
    .style(borderless_button_style)
    .into()
}

/// A bezeled push button with a text label.
pub fn push_button<'a, Message: Clone + 'a>(
    label: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    button(text(label).size(text_size::BODY).font(ui_font()))
        .padding([4, 14])
        .on_press_maybe(on_press)
        .style(push_button_style)
        .into()
}

/// The default push button, filled with the accent colour.
pub fn accent_button<'a, Message: Clone + 'a>(
    label: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    button(
        text(label)
            .size(text_size::BODY)
            .font(ui_font_weight(font::Weight::Medium)),
    )
    .padding([4, 14])
    .on_press_maybe(on_press)
    .style(accent_button_style)
    .into()
}

/// A rounded, recessed search field with a magnifier glyph.
pub fn search_field<'a, Message: Clone + 'a>(
    id: impl Into<iced::widget::Id>,
    placeholder: &'a str,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let input = text_input(placeholder, value)
        .id(id)
        .on_input(on_input)
        .size(text_size::BODY)
        .font(ui_font())
        .padding([3, 0])
        .style(|theme: &Theme, status| {
            let t = tokens(theme);
            text_input::Style {
                background: Background::Color(iced::Color::TRANSPARENT),
                border: Border::default(),
                icon: t.secondary_label,
                placeholder: t.tertiary_label,
                value: t.label,
                selection: iced::Color {
                    a: if matches!(status, text_input::Status::Focused { .. }) {
                        0.35
                    } else {
                        0.2
                    },
                    ..t.accent
                },
            }
        });

    container(
        row![
            iced::widget::svg(Icon::Search.handle())
                .width(14)
                .height(14)
                .style(|theme: &Theme, _| iced::widget::svg::Style {
                    color: Some(tokens(theme).solid(tokens(theme).secondary_label)),
                }),
            input
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding([1, 7])
    .style(|theme: &Theme| {
        let t = tokens(theme);
        container::Style {
            background: Some(Background::Color(t.recessed)),
            border: Border::default().rounded(radius::CONTROL),
            ..container::Style::default()
        }
    })
    .into()
}

/// A macOS segmented control.
///
/// Each segment is an icon; the one equal to `selected` is drawn raised.
pub fn segmented<'a, T, Message>(
    segments: &[(T, Icon)],
    selected: T,
    on_select: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message>
where
    T: Copy + PartialEq + 'a,
    Message: Clone + 'a,
{
    let buttons = segments.iter().map(|&(value, glyph)| {
        let is_selected = value == selected;
        button(
            container(
                icon(glyph, 15.0, iced::Color::BLACK).style(move |theme: &Theme, _| {
                    let t = tokens(theme);
                    iced::widget::svg::Style {
                        color: Some(if is_selected {
                            t.label
                        } else {
                            t.secondary_label
                        }),
                    }
                }),
            )
            .center(Length::Fill),
        )
        .width(32)
        .height(22)
        .padding(0)
        .on_press(on_select(value))
        .style(move |theme: &Theme, status| {
            let t = tokens(theme);
            if is_selected {
                button::Style {
                    background: Some(Background::Color(t.control)),
                    border: Border::default().rounded(radius::SEGMENTED - 2.0),
                    shadow: Shadow {
                        color: iced::Color {
                            a: 0.15,
                            ..t.shadow
                        },
                        offset: Vector::new(0.0, 0.5),
                        blur_radius: 1.5,
                    },
                    ..button::Style::default()
                }
            } else {
                button::Style {
                    background: (status == button::Status::Pressed)
                        .then_some(Background::Color(t.hover)),
                    border: Border::default().rounded(radius::SEGMENTED - 2.0),
                    ..button::Style::default()
                }
            }
        })
        .into()
    });

    container(iced::widget::Row::with_children(buttons).spacing(2))
        .padding(2)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(tokens(theme).recessed)),
            border: Border::default().rounded(radius::SEGMENTED),
            ..container::Style::default()
        })
        .into()
}
