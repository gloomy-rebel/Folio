//! An iced widget that draws a page (or the whole flow) of a laid-out chapter.

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{Shell, image, mouse};
use iced::{Color, Element, Event, Font, Length, Point, Rectangle, Size, Vector, keyboard};

use crate::book::Locator;
use crate::content::Link;
use crate::layout::{ChapterLayout, ItemKind, text_offset};

/// What the pointer does on a page.
///
/// Positions in [`Press`] and [`Pointer::Menu`] are in the coordinates of the
/// surrounding layout, which inside a scroll view move with the content. `Drag`
/// positions are always in window coordinates, also when the pointer has left the
/// page: whoever handles them knows all the pages on screen.
#[derive(Debug, Clone)]
pub enum Pointer {
    /// The left button went down on the page.
    Press(Press),
    /// The pointer moved with the button down.
    Drag(Point),
    /// The button that was pressed on the page went up, wherever that happened.
    Release,
    /// The right button went down on the page.
    Menu(Press),
}

/// Where and how a page was pressed.
#[derive(Debug, Clone)]
pub struct Press {
    /// The nearest text position.
    pub at: Locator,
    /// The link under the pointer.
    pub link: Option<Link>,
    /// Whether the pointer is on the image at `at`.
    pub image: bool,
    /// 1 for a click, 2 for a double click, 3 for a triple click.
    pub clicks: u8,
    /// Whether Shift is held, to extend the selection.
    pub extend: bool,
    /// The pointer.
    pub position: Point,
    /// The page's top-left corner.
    pub origin: Point,
    /// The visible part of the surrounding layout.
    pub viewport: Rectangle,
    /// Index of the page in its chapter (0 for a whole flow).
    pub page: usize,
}

/// Text drawn with a highlight or a line under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// Start of the text.
    pub start: Locator,
    /// End of the text.
    pub end: Locator,
    /// Its colour.
    pub color: Color,
    /// How it is drawn.
    pub style: MarkStyle,
}

/// How a [`Mark`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkStyle {
    /// The whole height of the line, so selected lines join up.
    Selection,
    /// A band behind the text, like a marker pen.
    Highlight,
    /// A line under the text.
    Underline,
}

/// A sign in the margin next to a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flag {
    /// The line.
    pub at: Locator,
    /// Its colour.
    pub color: Color,
    /// A bookmark's ribbon in the right margin, rather than a note's square in
    /// the left one.
    pub ribbon: bool,
}

/// Room used by margin signs on either side of the text.
const FLAG_MARGIN: f32 = 30.0;

/// What the widget remembers between events.
#[derive(Debug, Default)]
struct State {
    pressed: bool,
    last_click: Option<mouse::Click>,
    modifiers: keyboard::Modifiers,
}

/// Draws the part `top..bottom` of a chapter's flow.
pub struct PageView<'a, Message> {
    layout: &'a ChapterLayout,
    top: f32,
    bottom: f32,
    color: Color,
    on_pointer: Option<Box<dyn Fn(Pointer) -> Message + 'a>>,
    marks: Vec<Mark>,
    flags: Vec<Flag>,
    page: usize,
    height: Length,
}

impl std::fmt::Debug for PageView<'_, ()> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageView")
            .field("top", &self.top)
            .field("bottom", &self.bottom)
            .finish_non_exhaustive()
    }
}

/// A single page of `layout`. Fills the space it is given.
pub fn page<Message>(layout: &ChapterLayout, index: usize) -> PageView<'_, Message> {
    let page = layout.pages.get(index).or(layout.pages.last());
    PageView {
        layout,
        top: page.map_or(0.0, |p| p.top),
        bottom: page.map_or(0.0, |p| p.bottom),
        color: Color::BLACK,
        on_pointer: None,
        marks: Vec::new(),
        flags: Vec::new(),
        page: index.min(layout.pages.len().saturating_sub(1)),
        height: Length::Fill,
    }
}

/// The whole flow of `layout`, as tall as its content (for scrolling).
pub fn flow<Message>(layout: &ChapterLayout) -> PageView<'_, Message> {
    PageView {
        layout,
        top: 0.0,
        bottom: layout.height,
        color: Color::BLACK,
        on_pointer: None,
        marks: Vec::new(),
        flags: Vec::new(),
        page: 0,
        height: Length::Fixed(layout.height.max(1.0)),
    }
}

impl<'a, Message> PageView<'a, Message> {
    /// Sets the text color.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Publishes a message when the pointer presses, drags or releases.
    #[must_use]
    pub fn on_pointer(mut self, f: impl Fn(Pointer) -> Message + 'a) -> Self {
        self.on_pointer = Some(Box::new(f));
        self
    }

    /// Draws marks behind the text, in order.
    #[must_use]
    pub fn marks(mut self, marks: Vec<Mark>) -> Self {
        self.marks = marks;
        self
    }

    /// Draws signs in the margins.
    #[must_use]
    pub fn flags(mut self, flags: Vec<Flag>) -> Self {
        self.flags = flags;
        self
    }

    fn draw_flags<Renderer: renderer::Renderer>(
        &self,
        renderer: &mut Renderer,
        offset: Vector,
        width: f32,
    ) {
        for flag in &self.flags {
            let y = self.layout.y_of(flag.at);
            if flag.at.chapter != self.layout.chapter || y + 1.0 < self.top || y >= self.bottom {
                continue;
            }
            let (x, size) = if flag.ribbon {
                (width + 12.0, Size::new(11.0, 20.0))
            } else {
                (-22.0, Size::new(10.0, 10.0))
            };
            let y = if flag.ribbon { y } else { y + 8.0 };
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(x, y), size) + offset,
                    border: iced::Border::default().rounded(2.5),
                    ..Quad::default()
                },
                flag.color,
            );
        }
    }

    /// Whether `point` (relative to the widget) is on an image.
    fn on_image(&self, point: Point) -> bool {
        let flow = Point::new(point.x, point.y + self.top);
        flow.y < self.bottom
            && self
                .layout
                .items
                .iter()
                .any(|i| matches!(i.kind, ItemKind::Image { .. }) && i.bounds.contains(flow))
    }

    fn press(
        &self,
        position: Point,
        bounds: Rectangle,
        viewport: &Rectangle,
        state: &State,
        clicks: u8,
    ) -> Option<Press> {
        let point = position - Vector::new(bounds.x, bounds.y);
        let last = (self.bottom - 0.5).max(self.top);
        let flow = Point::new(point.x, (point.y + self.top).min(last));
        Some(Press {
            at: self.layout.position_at(flow)?,
            link: self.link_at(point).cloned(),
            image: self.on_image(point),
            clicks,
            extend: state.modifiers.shift(),
            position,
            origin: bounds.position(),
            viewport: *viewport,
            page: self.page,
        })
    }

    /// The link under or right next to `point` (relative to the widget), if any.
    /// Footnote markers are tiny, so a few pixels either side still count.
    fn link_at(&self, point: Point) -> Option<&Link> {
        [0.0, -5.0, 5.0, -9.0, 9.0]
            .into_iter()
            .find_map(|dx| self.link_exactly_at(Point::new(point.x + dx, point.y)))
    }

    fn link_exactly_at(&self, point: Point) -> Option<&Link> {
        let flow = Point::new(point.x, point.y + self.top);
        if flow.y >= self.bottom {
            return None;
        }
        self.layout.items.iter().find_map(|item| {
            if !item.bounds.contains(flow) {
                return None;
            }
            let (paragraph, links) = match &item.kind {
                ItemKind::Text {
                    paragraph, links, ..
                } => (paragraph, links),
                ItemKind::Image { link, .. } => {
                    return link.as_ref().filter(|link| link.is_followable());
                }
                ItemKind::Rule => return None,
            };
            let x = item.bounds.x + text_offset(paragraph, item.bounds.width);
            let local = Point::new(flow.x - x, flow.y - item.bounds.y);
            let span = paragraph.hit_span(local)?;
            links
                .get(span)?
                .as_ref()
                .filter(|link| link.is_followable())
        })
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for PageView<'_, Message>
where
    Renderer: text::Renderer<Paragraph = Paragraph, Font = Font>
        + image::Renderer<Handle = image::Handle>,
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, self.height)
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, self.height, Size::ZERO))
    }

    fn draw(
        &self,
        _tree: &widget::Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let visible_height = (self.bottom - self.top).min(bounds.height);
        let page = Rectangle::new(
            bounds.position(),
            Size::new(bounds.width, visible_height.max(0.0)),
        );
        let Some(clip) = page.intersection(viewport) else {
            return;
        };
        // Visible window in flow coordinates.
        let from = self.top + (clip.y - bounds.y);
        let to = from + clip.height;
        let offset = Vector::new(bounds.x, bounds.y - self.top);
        let color = self.color;

        let margins = Rectangle {
            x: page.x - FLAG_MARGIN,
            width: page.width + 2.0 * FLAG_MARGIN,
            ..page
        };
        if !self.flags.is_empty()
            && let Some(clip) = margins.intersection(viewport)
        {
            renderer.with_layer(clip, |renderer| {
                self.draw_flags(renderer, offset, bounds.width);
            });
        }

        renderer.with_layer(clip, |renderer| {
            // Publisher backgrounds, as a quiet tint of the text colour so they
            // suit every reading theme.
            for backdrop in &self.layout.backdrops {
                if backdrop.y + backdrop.height < from || backdrop.y > to {
                    continue;
                }
                renderer.fill_quad(
                    Quad {
                        bounds: *backdrop + offset,
                        border: iced::Border::default().rounded(4.0),
                        ..Quad::default()
                    },
                    Color { a: 0.07, ..color },
                );
            }
            for mark in &self.marks {
                for rect in self.layout.highlights(mark.start, mark.end, from, to) {
                    let bounds = match mark.style {
                        MarkStyle::Selection => rect,
                        MarkStyle::Highlight => Rectangle {
                            y: rect.y + rect.height * 0.07,
                            height: rect.height * 0.86,
                            ..rect
                        },
                        MarkStyle::Underline => Rectangle {
                            y: rect.y + rect.height * 0.88,
                            height: 2.0,
                            ..rect
                        },
                    };
                    renderer.fill_quad(
                        Quad {
                            bounds: bounds + offset,
                            ..Quad::default()
                        },
                        mark.color,
                    );
                }
            }
            for item in &self.layout.items {
                if item.bounds.y + item.bounds.height < from || item.bounds.y > to {
                    continue;
                }
                let target = item.bounds + offset;
                match &item.kind {
                    ItemKind::Text {
                        paragraph, marker, ..
                    } => {
                        let x = target.x + text_offset(paragraph, target.width);
                        renderer.fill_paragraph(paragraph, Point::new(x, target.y), color, clip);
                        if let Some((marker, position)) = marker {
                            renderer.fill_paragraph(marker, *position + offset, color, clip);
                        }
                    }
                    ItemKind::Image { handle, .. } => {
                        renderer.draw_image(image::Image::new(handle.clone()), target, clip);
                    }
                    ItemKind::Rule => renderer.fill_quad(
                        Quad {
                            bounds: target,
                            ..Quad::default()
                        },
                        Color { a: 0.35, ..color },
                    ),
                }
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Some(on_pointer) = &self.on_pointer else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let Some(position) = cursor.position_over(bounds) else {
                    return;
                };
                match button {
                    mouse::Button::Left => {
                        let click =
                            mouse::Click::new(position, mouse::Button::Left, state.last_click);
                        state.last_click = Some(click);
                        let clicks = match click.kind() {
                            mouse::click::Kind::Single => 1,
                            mouse::click::Kind::Double => 2,
                            mouse::click::Kind::Triple => 3,
                        };
                        if let Some(press) = self.press(position, bounds, viewport, state, clicks) {
                            state.pressed = true;
                            shell.publish(on_pointer(Pointer::Press(press)));
                            shell.capture_event();
                        }
                    }
                    mouse::Button::Right => {
                        if let Some(press) = self.press(position, bounds, viewport, state, 1) {
                            shell.publish(on_pointer(Pointer::Menu(press)));
                            shell.capture_event();
                        }
                    }
                    _ => {}
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.pressed => {
                shell.publish(on_pointer(Pointer::Drag(*position)));
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                shell.publish(on_pointer(Pointer::Release));
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        match cursor.position_in(layout.bounds()) {
            Some(p) if self.on_pointer.is_some() => {
                if self.link_at(p).is_some() {
                    mouse::Interaction::Pointer
                } else if self.on_image(p) {
                    mouse::Interaction::ZoomIn
                } else {
                    mouse::Interaction::Text
                }
            }
            _ => mouse::Interaction::None,
        }
    }
}

impl<'a, Message, Theme, Renderer> From<PageView<'a, Message>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer<Paragraph = Paragraph, Font = Font>
        + image::Renderer<Handle = image::Handle>
        + 'a,
    Theme: 'a,
{
    fn from(view: PageView<'a, Message>) -> Self {
        Element::new(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{Book, Chapter};
    use crate::css::Stylesheet;
    use crate::layout::{Typography, layout};
    use crate::{content, dom};

    #[test]
    fn links_are_found_where_they_are_drawn() {
        let html = r#"<html><body><p style="text-indent: 2em">She wrote it down in the log<a href="notes.xhtml#n4"><sup>4</sup></a> and closed the book.</p><p style="text-align:center"><a href="x.xhtml">Centered link</a></p></body></html>"#;
        let root = dom::parse(html);
        let chapter = Chapter {
            path: "c.xhtml".into(),
            linear: true,
            content: content::build(&root, &Stylesheet::default(), &|h| {
                folio_formats::epub::resolve("c.xhtml", h)
            }),
            heading: None,
        };
        let book = Book::from_chapters(vec![chapter]);
        let laid = layout(&book, 0, &Typography::default(), Size::new(600.0, 800.0));
        let view: PageView<'_, ()> = page(&laid, 0);
        for (item_index, span) in [(0, 2), (1, 0)] {
            let item = &laid.items[item_index];
            let ItemKind::Text {
                paragraph, links, ..
            } = &item.kind
            else {
                panic!()
            };
            assert!(links[span].is_some(), "span {span} of item {item_index}");
            let bounds = paragraph.span_bounds(span);
            let b = bounds.first().expect("span has bounds");
            let x = item.bounds.x + text_offset(paragraph, item.bounds.width) + b.x + b.width / 2.0;
            let y = item.bounds.y + b.y + b.height / 2.0;
            assert!(
                view.link_at(Point::new(x, y)).is_some(),
                "no link at item {item_index}"
            );
        }
    }
}
