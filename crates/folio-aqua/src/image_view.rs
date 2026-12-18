//! A full-window image viewer: zoom around the pointer, drag to move.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{Shell, image, mouse};
use iced::widget::{button, container, opaque, stack};
use iced::{
    Alignment, Background, Border, Color, Element, Event, Length, Point, Rectangle, Size, Theme,
    Vector, keyboard,
};

use crate::icon::{Icon, icon};
use crate::overlay::layered;

/// Largest zoom, relative to the image fitted to the window.
const MAX_ZOOM: f32 = 8.0;
/// Zoom of a double click.
const DOUBLE_CLICK_ZOOM: f32 = 2.5;
/// Zoom step of the + and − keys.
const KEY_STEP: f32 = 1.25;
/// Room between a fitted image and the window's edges.
const MARGIN: f32 = 48.0;
/// Small images are enlarged at most this much to fit the window.
const MAX_ENLARGE: f32 = 2.0;
/// Pointer travel that makes a press a drag.
const DRAG_DISTANCE: f32 = 3.0;

/// How far an image is zoomed in, and where its centre sits relative to the
/// centre of the view.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Zoom {
    scale: f32,
    offset: Vector,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: Vector::ZERO,
        }
    }
}

impl Zoom {
    /// Zooms by `factor`, keeping the spot under `at` (relative to the view's
    /// centre) in place. `fitted` is the image's size at zoom 1.
    fn by(self, factor: f32, at: Vector, fitted: Size, view: Size) -> Self {
        let scale = (self.scale * factor).clamp(1.0, MAX_ZOOM);
        let offset = at - (at - self.offset) * (scale / self.scale);
        Self { scale, offset }.within(fitted, view)
    }

    /// Keeps the image covering the view, or centred where it is smaller.
    fn within(self, fitted: Size, view: Size) -> Self {
        let room = |image: f32, view: f32| ((image * self.scale - view) / 2.0).max(0.0);
        let (x, y) = (
            room(fitted.width, view.width),
            room(fitted.height, view.height),
        );
        Self {
            offset: Vector::new(self.offset.x.clamp(-x, x), self.offset.y.clamp(-y, y)),
            ..self
        }
    }
}

/// The size of an image of `pixels` fitted into `view`.
fn fitted(pixels: Size, view: Size) -> Size {
    let room = |v: f32| (v - 2.0 * MARGIN).max(v * 0.5);
    let scale = (room(view.width) / pixels.width.max(1.0))
        .min(room(view.height) / pixels.height.max(1.0))
        .min(MAX_ENLARGE);
    Size::new(pixels.width * scale, pixels.height * scale)
}

#[derive(Debug, Clone, Copy)]
struct Grab {
    from: Point,
    offset: Vector,
    moved: bool,
}

#[derive(Debug, Default)]
struct State {
    zoom: Zoom,
    grab: Option<Grab>,
    last_click: Option<mouse::Click>,
}

struct ImageView<Message> {
    handle: image::Handle,
    pixels: Size,
    on_close: Message,
}

impl<Message> ImageView<Message> {
    fn image_bounds(&self, zoom: Zoom, view: Rectangle) -> Rectangle {
        let size = fitted(self.pixels, view.size());
        let size = Size::new(size.width * zoom.scale, size.height * zoom.scale);
        let center = view.center() + zoom.offset;
        Rectangle::new(
            Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
            size,
        )
    }
}

impl<Message: Clone, Renderer> Widget<Message, Theme, Renderer> for ImageView<Message>
where
    Renderer: image::Renderer<Handle = image::Handle>,
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let view = layout.bounds();
        let zoom = tree.state.downcast_ref::<State>().zoom;
        renderer.fill_quad(
            Quad {
                bounds: view,
                ..Quad::default()
            },
            Color::from_rgba(0.0, 0.0, 0.0, 0.82),
        );
        let bounds = self.image_bounds(zoom, view);
        renderer.with_layer(view, |renderer| {
            // Diagrams with a transparent background are drawn for white paper.
            renderer.fill_quad(
                Quad {
                    bounds,
                    ..Quad::default()
                },
                Color::WHITE,
            );
            renderer.draw_image(image::Image::new(self.handle.clone()), bounds, view);
        });
    }

    #[allow(clippy::too_many_lines)] // one arm per event
    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let view = layout.bounds();
        let fit = fitted(self.pixels, view.size());
        let from_center = |p: Point| p - view.center();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(position) = cursor.position() else {
                    return;
                };
                let factor = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => 1.15_f32.powf(*y),
                    mouse::ScrollDelta::Pixels { y, .. } => (y * 0.006).exp(),
                };
                state.zoom = state
                    .zoom
                    .by(factor, from_center(position), fit, view.size());
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(position) = cursor.position_over(view) else {
                    return;
                };
                shell.capture_event();
                if !self.image_bounds(state.zoom, view).contains(position) {
                    shell.publish(self.on_close.clone());
                    return;
                }
                let click = mouse::Click::new(position, mouse::Button::Left, state.last_click);
                state.last_click = Some(click);
                if click.kind() == mouse::click::Kind::Double {
                    state.grab = None;
                    state.zoom = if state.zoom.scale > 1.01 {
                        Zoom::default()
                    } else {
                        state
                            .zoom
                            .by(DOUBLE_CLICK_ZOOM, from_center(position), fit, view.size())
                    };
                    shell.request_redraw();
                } else {
                    state.grab = Some(Grab {
                        from: position,
                        offset: state.zoom.offset,
                        moved: false,
                    });
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(grab) = &mut state.grab {
                    grab.moved |= grab.from.distance(*position) >= DRAG_DISTANCE;
                    if grab.moved {
                        state.zoom.offset = grab.offset + (*position - grab.from);
                        state.zoom = state.zoom.within(fit, view.size());
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.grab = None;
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                use keyboard::key::Named;
                // Window shortcuts such as ⌘W keep working; all other keys belong
                // to the viewer, so the page underneath never moves.
                let factor = match key.as_ref() {
                    keyboard::Key::Named(Named::Escape) => {
                        shell.publish(self.on_close.clone());
                        shell.capture_event();
                        return;
                    }
                    keyboard::Key::Character("+" | "=") => KEY_STEP,
                    keyboard::Key::Character("-") => 1.0 / KEY_STEP,
                    keyboard::Key::Character("0") => 0.0,
                    keyboard::Key::Character("w" | "f") if modifiers.command() => return,
                    _ => {
                        shell.capture_event();
                        return;
                    }
                };
                state.zoom = state.zoom.by(factor, Vector::ZERO, fit, view.size());
                shell.request_redraw();
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let view = layout.bounds();
        match cursor.position_over(view) {
            Some(p) if self.image_bounds(state.zoom, view).contains(p) => {
                if state.zoom.scale <= 1.01 {
                    mouse::Interaction::ZoomIn
                } else if state.grab.is_some() {
                    mouse::Interaction::Grabbing
                } else {
                    mouse::Interaction::Grab
                }
            }
            _ => mouse::Interaction::Idle,
        }
    }
}

/// Shows an image, if any, over `base` on a dark backdrop. `picture` is the image
/// and its size in pixels. Scrolling, +, − and double-clicking zoom; dragging moves.
/// Escape, the close button and clicks outside the image emit `on_close`.
pub fn image_viewer<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    picture: Option<(image::Handle, Size)>,
    on_close: Message,
) -> Element<'a, Message> {
    let overlay = picture.map(|(handle, pixels)| {
        let close = button(icon(Icon::Close, 18.0, Color::WHITE))
            .padding(8)
            .on_press(on_close.clone())
            .style(|_theme, status| button::Style {
                background: Some(Background::Color(Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if status == button::Status::Hovered {
                        0.3
                    } else {
                        0.18
                    },
                ))),
                border: Border::default().rounded(17.0),
                ..button::Style::default()
            });
        opaque(stack![
            Element::new(ImageView {
                handle,
                pixels,
                on_close,
            }),
            container(close)
                .width(Length::Fill)
                .align_x(Alignment::End)
                .padding(12),
        ])
    });
    layered(base, overlay)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Size = Size::new(1000.0, 800.0);

    #[test]
    fn images_fit_the_window() {
        // Large images shrink, keeping their shape.
        let size = fitted(Size::new(4000.0, 2000.0), VIEW);
        assert!((size.width - 904.0).abs() < 0.01 && (size.height - 452.0).abs() < 0.01);
        // Small ones grow, but not into a blur.
        assert_eq!(fitted(Size::new(50.0, 40.0), VIEW), Size::new(100.0, 80.0));
    }

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer() {
        let fit = Size::new(900.0, 700.0);
        let at = Vector::new(120.0, -80.0);
        let zoom = Zoom::default().by(3.0, at, fit, VIEW);
        assert!((zoom.scale - 3.0).abs() < 1e-5);
        // The image point under the pointer: (at − offset) / scale.
        let spot = (at - zoom.offset) * (1.0 / zoom.scale);
        assert!((spot.x - at.x).abs() < 0.01 && (spot.y - at.y).abs() < 0.01);
    }

    #[test]
    fn zoom_and_movement_have_limits() {
        let fit = Size::new(900.0, 700.0);
        let far = Zoom::default().by(100.0, Vector::ZERO, fit, VIEW);
        assert!((far.scale - MAX_ZOOM).abs() < f32::EPSILON);
        // All the way out is fitted and centred again, wherever it was.
        let moved = Zoom {
            offset: Vector::new(9999.0, -9999.0),
            ..far
        }
        .within(fit, VIEW);
        assert!((moved.offset.x - (900.0 * 8.0 - 1000.0) / 2.0).abs() < 0.01);
        assert_eq!(moved.by(0.0, Vector::ZERO, fit, VIEW), Zoom::default());
    }
}
