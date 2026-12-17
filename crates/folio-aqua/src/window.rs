//! Window chrome for platforms where Folio draws its own title bar:
//! traffic-light buttons and invisible resize edges.

use iced::mouse::Interaction;
use iced::widget::{button, column, container, mouse_area, row, space, stack};
use iced::window::Direction;
use iced::{Background, Border, Element, Length, Theme};

use crate::theme::tokens;
use crate::tokens::metrics;

/// Messages emitted by the traffic-light buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrafficLight {
    /// Close the window.
    Close,
    /// Minimise the window.
    Minimize,
    /// Toggle the zoomed (maximised) state.
    Zoom,
}

/// Whether the native title bar provides traffic lights on this platform.
pub const fn has_native_traffic_lights() -> bool {
    cfg!(target_os = "macos")
}

/// The three traffic-light buttons, close · minimise · zoom.
///
/// When `active` is `false` (window not focused) they are drawn grey, like macOS.
pub fn traffic_lights<'a, Message: Clone + 'a>(
    active: bool,
    on_press: impl Fn(TrafficLight) -> Message + 'a,
) -> Element<'a, Message> {
    let light = |kind: TrafficLight| {
        button(space())
            .width(metrics::TRAFFIC_LIGHT)
            .height(metrics::TRAFFIC_LIGHT)
            .padding(0)
            .on_press(on_press(kind))
            .style(move |theme: &Theme, status| {
                let t = tokens(theme);
                let base = if active {
                    match kind {
                        TrafficLight::Close => t.traffic_close,
                        TrafficLight::Minimize => t.traffic_minimize,
                        TrafficLight::Zoom => t.traffic_zoom,
                    }
                } else if t.is_dark {
                    iced::Color::from_rgb8(77, 77, 80)
                } else {
                    iced::Color::from_rgb8(208, 208, 210)
                };
                let shade = match status {
                    button::Status::Pressed => 0.75,
                    button::Status::Hovered => 0.9,
                    _ => 1.0,
                };
                button::Style {
                    background: Some(Background::Color(iced::Color {
                        r: base.r * shade,
                        g: base.g * shade,
                        b: base.b * shade,
                        a: 1.0,
                    })),
                    border: Border::default()
                        .rounded(metrics::TRAFFIC_LIGHT / 2.0)
                        .width(0.5)
                        .color(iced::Color::from_rgba8(0, 0, 0, 0.12)),
                    ..button::Style::default()
                }
            })
    };

    row![
        light(TrafficLight::Close),
        light(TrafficLight::Minimize),
        light(TrafficLight::Zoom)
    ]
    .spacing(metrics::TRAFFIC_GAP)
    .into()
}

/// Wraps `content` with invisible edges that start an OS window resize.
///
/// Only needed for undecorated windows (Windows and Linux).
pub fn resize_frame<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_resize: impl Fn(Direction) -> Message + 'a,
) -> Element<'a, Message> {
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 10.0;

    let grip = |direction: Direction, width: Length, height: Length, cursor: Interaction| {
        mouse_area(container(space()).width(width).height(height))
            .interaction(cursor)
            .on_press(on_resize(direction))
    };

    let top = row![
        grip(
            Direction::NorthWest,
            CORNER.into(),
            EDGE.into(),
            Interaction::ResizingDiagonallyDown
        ),
        grip(
            Direction::North,
            Length::Fill,
            EDGE.into(),
            Interaction::ResizingVertically
        ),
        grip(
            Direction::NorthEast,
            CORNER.into(),
            EDGE.into(),
            Interaction::ResizingDiagonallyUp
        ),
    ];
    let bottom = row![
        grip(
            Direction::SouthWest,
            CORNER.into(),
            EDGE.into(),
            Interaction::ResizingDiagonallyUp
        ),
        grip(
            Direction::South,
            Length::Fill,
            EDGE.into(),
            Interaction::ResizingVertically
        ),
        grip(
            Direction::SouthEast,
            CORNER.into(),
            EDGE.into(),
            Interaction::ResizingDiagonallyDown
        ),
    ];
    let sides = row![
        grip(
            Direction::West,
            EDGE.into(),
            Length::Fill,
            Interaction::ResizingHorizontally
        ),
        space().width(Length::Fill),
        grip(
            Direction::East,
            EDGE.into(),
            Length::Fill,
            Interaction::ResizingHorizontally
        ),
    ]
    .height(Length::Fill);

    stack![
        content.into(),
        column![top, sides, bottom]
            .width(Length::Fill)
            .height(Length::Fill)
    ]
    .into()
}
