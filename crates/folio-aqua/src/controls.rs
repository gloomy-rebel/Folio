//! Buttons, search field and segmented control.

use iced::widget::{button, container, overlay, pick_list, row, text, text_input};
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

/// Style of a pop-up button that offers a list of choices.
pub fn pick_list_style(theme: &Theme, _status: pick_list::Status) -> pick_list::Style {
    let t = tokens(theme);
    pick_list::Style {
        text_color: t.label,
        placeholder_color: t.secondary_label,
        handle_color: t.secondary_label,
        background: Background::Color(t.control),
        border: Border::default()
            .rounded(radius::CONTROL)
            .width(0.5)
            .color(t.control_border),
    }
}

/// Style of the list of a pop-up button.
pub fn pick_list_menu_style(theme: &Theme) -> overlay::menu::Style {
    let t = tokens(theme);
    let panel = crate::overlay::panel_style(theme);
    overlay::menu::Style {
        background: panel.background.unwrap_or(Background::Color(t.control)),
        border: panel.border,
        text_color: t.label,
        selected_text_color: t.on_accent,
        selected_background: Background::Color(t.accent),
        shadow: panel.shadow,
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

/// Style of a destructive push button (red label).
pub fn destructive_button_style(theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        text_color: tokens(theme).traffic_close,
        ..push_button_style(theme, status)
    }
}

/// A push button whose action deletes or removes something.
pub fn destructive_button<'a, Message: Clone + 'a>(
    label: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    button(text(label).size(text_size::BODY).font(ui_font()))
        .padding([4, 14])
        .on_press_maybe(on_press)
        .style(destructive_button_style)
        .into()
}

/// A bezeled single-line text field with an accent focus ring.
pub fn text_field<'a, Message: Clone + 'a>(
    id: impl Into<iced::widget::Id>,
    placeholder: &'a str,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Message,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .id(id)
        .on_input(on_input)
        .on_submit(on_submit)
        .size(text_size::BODY)
        .font(ui_font())
        .padding([4, 7])
        .style(|theme: &Theme, status| {
            let t = tokens(theme);
            let focused = matches!(status, text_input::Status::Focused { .. });
            text_input::Style {
                background: Background::Color(t.control),
                border: Border::default()
                    .rounded(radius::CONTROL)
                    .width(if focused { 2.0 } else { 0.5 })
                    .color(if focused {
                        iced::Color { a: 0.6, ..t.accent }
                    } else {
                        t.control_border
                    }),
                icon: t.secondary_label,
                placeholder: t.tertiary_label,
                value: t.label,
                selection: iced::Color { a: 0.3, ..t.accent },
            }
        })
        .into()
}

/// A macOS slider from 0 to 1: a thin rail, filled up to a round knob.
pub fn slider<'a, Message: Clone + 'a>(
    value: f32,
    on_change: impl Fn(f32) -> Message + 'a,
    on_release: Option<Message>,
) -> Element<'a, Message> {
    use iced::widget::slider;

    let mut control = slider(0.0..=1.0, value, on_change)
        .step(0.0005_f32)
        .height(18)
        .style(|theme: &Theme, status| {
            let t = tokens(theme);
            let held = status == slider::Status::Dragged;
            slider::Style {
                rail: slider::Rail {
                    backgrounds: (
                        Background::Color(t.accent),
                        Background::Color(iced::Color { a: 0.14, ..t.label }),
                    ),
                    width: 4.0,
                    border: Border::default().rounded(2.0),
                },
                handle: slider::Handle {
                    shape: slider::HandleShape::Circle {
                        radius: if held { 7.5 } else { 6.5 },
                    },
                    background: Background::Color(iced::Color::WHITE),
                    border_width: 0.5,
                    border_color: iced::Color {
                        a: 0.3,
                        ..iced::Color::BLACK
                    },
                },
            }
        });
    if let Some(message) = on_release {
        control = control.on_release(message);
    }
    control.into()
}

/// A macOS switch with a leading label.
pub fn switch<'a, Message: Clone + 'a>(
    label: &'a str,
    is_on: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    use iced::widget::toggler;

    row![
        text(label)
            .size(text_size::BODY)
            .font(ui_font())
            .width(Length::Fill)
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).label),
            }),
        toggler(is_on)
            .on_toggle(on_toggle)
            .size(20)
            .style(|theme: &Theme, status| {
                let t = tokens(theme);
                let on = match status {
                    toggler::Status::Active { is_toggled }
                    | toggler::Status::Hovered { is_toggled }
                    | toggler::Status::Disabled { is_toggled } => is_toggled,
                };
                toggler::Style {
                    background: Background::Color(if on { t.accent } else { t.recessed }),
                    background_border_width: 0.5,
                    background_border_color: t.control_border,
                    foreground: Background::Color(iced::Color::WHITE),
                    foreground_border_width: 0.5,
                    foreground_border_color: iced::Color::from_rgba8(0, 0, 0, 0.1),
                    text_color: None,
                    border_radius: None,
                    padding_ratio: 0.08,
                }
            })
    ]
    .align_y(Alignment::Center)
    .into()
}

/// A macOS checkbox with a trailing label.
pub fn check<'a, Message: Clone + 'a>(
    label: &'a str,
    is_checked: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    use iced::widget::checkbox;

    checkbox(is_checked)
        .label(label)
        .on_toggle(on_toggle)
        .size(14)
        .spacing(8)
        .text_size(text_size::BODY)
        .font(ui_font())
        .style(|theme: &Theme, status| {
            let t = tokens(theme);
            let checked = match status {
                checkbox::Status::Active { is_checked }
                | checkbox::Status::Hovered { is_checked }
                | checkbox::Status::Disabled { is_checked } => is_checked,
            };
            checkbox::Style {
                background: Background::Color(if checked { t.accent } else { t.control }),
                icon_color: t.on_accent,
                border: Border::default()
                    .rounded(3.5)
                    .width(if checked { 0.0 } else { 0.5 })
                    .color(t.control_border),
                text_color: Some(t.label),
            }
        })
        .into()
}
