//! Floating surfaces: modal sheets, pull-down menus and toasts.

use iced::widget::{
    button, column, container, mouse_area, opaque, row, scrollable, space, stack, text,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Theme, Vector};

use crate::icon::{Icon, icon};
use crate::theme::{tokens, ui_font};
use crate::tokens::{radius, text_size};

/// The style of floating panels: menus, popovers and sheets.
pub fn panel_style(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(if t.is_dark {
            Color::from_rgb8(44, 44, 47)
        } else {
            Color::from_rgb8(250, 250, 251)
        })),
        border: Border::default()
            .rounded(radius::PANEL)
            .width(0.5)
            .color(if t.is_dark {
                Color::from_rgba8(255, 255, 255, 0.12)
            } else {
                Color::from_rgba8(0, 0, 0, 0.12)
            }),
        shadow: Shadow {
            color: Color { a: 0.3, ..t.shadow },
            offset: Vector::new(0.0, 10.0),
            blur_radius: 30.0,
        },
        ..container::Style::default()
    }
}

/// Puts `overlay` above `base`.
///
/// The result is a two-layer stack whether or not there is an overlay, so the
/// widget tree keeps its shape as overlays come and go. iced keeps widget state
/// (such as a scroll offset) by position in that tree: wrapping `base` only while
/// an overlay shows would reset everything inside it.
pub(crate) fn layered<'a, Message: 'a>(
    base: impl Into<Element<'a, Message>>,
    overlay: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    stack![base.into(), overlay.unwrap_or_else(|| space().into())].into()
}

/// Shows `sheet`, if any, centred above `base` on a dimmed backdrop.
/// Clicking the backdrop emits `on_dismiss`.
pub fn modal<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    sheet: Option<Element<'a, Message>>,
    on_dismiss: Message,
) -> Element<'a, Message> {
    let overlay = sheet.map(|sheet| {
        let panel = container(fitting(sheet, 20.0)).style(panel_style);
        opaque(
            mouse_area(
                container(opaque(panel))
                    .center(Length::Fill)
                    .padding(16)
                    .style(|theme: &Theme| container::Style {
                        background: Some(Background::Color(Color {
                            a: if tokens(theme).is_dark { 0.45 } else { 0.25 },
                            ..Color::BLACK
                        })),
                        ..container::Style::default()
                    }),
            )
            .on_press(on_dismiss),
        )
    });
    layered(base, overlay)
}

/// `content` with `padding` around it, scrolling when the window is too low for it.
/// The scroll bar runs in the padding.
fn fitting<'a, Message: 'a>(content: Element<'a, Message>, padding: f32) -> Element<'a, Message> {
    let bar = scrollable::Scrollbar::new()
        .width(4)
        .margin(3)
        .scroller_width(4);
    scrollable(container(content).padding(padding))
        .direction(scrollable::Direction::Vertical(bar))
        .into()
}

/// Shows a pull-down `menu`, if any, near the top-right corner of `base`, `offset`
/// pixels from the top and right edges. Clicking elsewhere emits `on_dismiss`.
pub fn pull_down<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    menu: Option<Element<'a, Message>>,
    offset: Padding,
    on_dismiss: Message,
) -> Element<'a, Message> {
    let overlay = menu.map(|menu| {
        let panel = container(menu)
            .padding(5)
            .width(Length::Shrink)
            .style(panel_style);
        opaque(
            mouse_area(
                container(opaque(panel))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::End)
                    .align_y(Alignment::Start)
                    .padding(offset),
            )
            .on_press(on_dismiss),
        )
    });
    layered(base, overlay)
}

/// Shows a popover `panel`, if any, above `base`, aligned to the left
/// (`Alignment::Start`) or right (`Alignment::End`) edge with `offset` padding.
/// Clicking elsewhere emits `on_dismiss`.
pub fn popover<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    panel: Option<Element<'a, Message>>,
    align: Alignment,
    offset: Padding,
    on_dismiss: Message,
) -> Element<'a, Message> {
    let overlay = panel.map(|panel| {
        let panel = container(fitting(panel, 12.0)).style(panel_style);
        opaque(
            mouse_area(
                container(opaque(panel))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(align)
                    .align_y(Alignment::Start)
                    .padding(offset),
            )
            .on_press(on_dismiss),
        )
    });
    layered(base, overlay)
}

/// Shows a small `panel`, if any, above `base`, at the top or bottom left of the area
/// that `offset` leaves. Everything around it stays usable.
pub fn floating<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    panel: Option<Element<'a, Message>>,
    offset: Padding,
    align: Alignment,
) -> Element<'a, Message> {
    let overlay = panel.map(|panel| {
        container(opaque(container(panel).padding(5).style(panel_style)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(align)
            .padding(offset)
            .into()
    });
    layered(base, overlay)
}

/// A menu entry with an optional check mark. `on_press` of `None` disables it.
pub fn menu_item<'a, Message: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
    checked: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if checked {
        text("✓").size(text_size::BODY).font(ui_font()).into()
    } else {
        space().width(10).into()
    };

    button(
        row![mark, text(label).size(text_size::BODY).font(ui_font())]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([3, 10])
    .on_press_maybe(on_press)
    .style(|theme: &Theme, status| {
        let t = tokens(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then_some(Background::Color(t.accent)),
            text_color: match status {
                button::Status::Disabled => t.tertiary_label,
                _ if hovered => t.on_accent,
                _ => t.label,
            },
            border: Border::default().rounded(radius::CONTROL - 2.0),
            ..button::Style::default()
        }
    })
    .into()
}

/// A dimmed, non-interactive menu heading.
pub fn menu_heading<'a, Message: 'a>(label: &'a str) -> Element<'a, Message> {
    container(
        text(label)
            .size(text_size::CALLOUT)
            .font(ui_font())
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).secondary_label),
            }),
    )
    .padding([3, 10])
    .into()
}

/// A floating, rounded notification, if any, at the bottom of `base`.
pub fn toast<'a, Message: 'a>(
    base: impl Into<Element<'a, Message>>,
    message: Option<&'a str>,
) -> Element<'a, Message> {
    let overlay = message.map(|message| {
        let pill = container(text(message).size(text_size::BODY).font(ui_font()).style(
            |theme: &Theme| text::Style {
                color: Some(tokens(theme).label),
            },
        ))
        .padding([8, 16])
        .style(|theme: &Theme| container::Style {
            border: Border::default().rounded(18).width(0.5).color(Color {
                a: 0.12,
                ..tokens(theme).label
            }),
            ..panel_style(theme)
        });

        container(pill)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::End)
            .padding(24)
            .into()
    });
    layered(base, overlay)
}

/// The highlight shown above `base` while files are dragged over the window.
pub fn drop_target<'a, Message: 'a>(
    base: impl Into<Element<'a, Message>>,
    active: bool,
) -> Element<'a, Message> {
    if !active {
        return layered(base, None);
    }
    let badge = column![
        icon(Icon::Plus, 40.0, Color::BLACK).style(|theme: &Theme, _| {
            iced::widget::svg::Style {
                color: Some(tokens(theme).accent),
            }
        }),
        text("Drop to Add to Library")
            .size(text_size::TITLE)
            .font(ui_font())
            .style(|theme: &Theme| text::Style {
                color: Some(tokens(theme).accent),
            }),
    ]
    .spacing(10)
    .align_x(Alignment::Center);

    let overlay = container(badge)
        .center(Length::Fill)
        .style(|theme: &Theme| {
            let t = tokens(theme);
            container::Style {
                background: Some(Background::Color(Color {
                    a: 0.08,
                    ..t.accent
                })),
                border: Border::default()
                    .rounded(radius::PANEL)
                    .width(3.0)
                    .color(t.accent),
                ..container::Style::default()
            }
        })
        .into();
    layered(base, Some(overlay))
}
