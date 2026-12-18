//! An iced widget that draws a page (or the whole flow) of a laid-out chapter.

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{Shell, image, mouse};
use iced::{Color, Element, Event, Font, Length, Point, Rectangle, Size, Vector};

use crate::content::Link;
use crate::layout::{ChapterLayout, ItemKind};

/// Horizontal offset of a paragraph inside its item: iced shrinks paragraphs to
/// their widest line, so centered and right-aligned text is positioned here.
fn text_offset(paragraph: &Paragraph, width: f32) -> f32 {
    let slack = (width - paragraph.min_bounds().width).max(0.0);
    match paragraph.align_x() {
        text::Alignment::Center => slack / 2.0,
        text::Alignment::Right => slack,
        _ => 0.0,
    }
}

/// Draws the part `top..bottom` of a chapter's flow.
pub struct PageView<'a, Message> {
    layout: &'a ChapterLayout,
    top: f32,
    bottom: f32,
    color: Color,
    on_link: Option<Box<dyn Fn(Link) -> Message + 'a>>,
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
        on_link: None,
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
        on_link: None,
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

    /// Publishes a message when a link is clicked.
    #[must_use]
    pub fn on_link(mut self, f: impl Fn(Link) -> Message + 'a) -> Self {
        self.on_link = Some(Box::new(f));
        self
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
            let ItemKind::Text {
                paragraph, links, ..
            } = &item.kind
            else {
                return None;
            };
            if !item.bounds.contains(flow) {
                return None;
            }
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
                    ItemKind::Image(handle) => {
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
        _tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Some(on_link) = &self.on_link else {
            return;
        };
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(position) = cursor.position_in(layout.bounds())
            && let Some(link) = self.link_at(position)
        {
            shell.publish(on_link(link.clone()));
            shell.capture_event();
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
            Some(p) if self.on_link.is_some() && self.link_at(p).is_some() => {
                mouse::Interaction::Pointer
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
