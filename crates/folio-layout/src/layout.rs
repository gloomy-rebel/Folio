//! Measures a chapter with iced's text engine and splits it into pages.
//!
//! A chapter is laid out once as one tall column ("flow"). Pages are windows onto
//! that column that always start and end on line boundaries, so drawing a page is
//! just drawing the flow shifted up and clipped — the text is never re-wrapped.

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::image;
use iced::advanced::text::{self, Paragraph as _, Span};
use iced::font::{Style, Weight};
use iced::{Color, Font, Pixels, Rectangle, Size, alignment};

use crate::book::{Book, Locator};
use crate::content::{Align, BlockKind, Link, Script};

/// Reader typography.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    /// Body font.
    pub font: Font,
    /// Base font size in logical pixels.
    pub size: f32,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// Whether body text is justified (publisher alignment otherwise).
    pub justify: bool,
    /// Link color.
    pub link: Color,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            font: Font::with_name("Georgia"),
            size: 19.0,
            line_height: 1.45,
            justify: true,
            link: Color::from_rgb8(0x2F, 0x7B, 0xF5),
        }
    }
}

/// A line of text (or a whole image) in flow coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Top edge.
    pub top: f32,
    /// Bottom edge.
    pub bottom: f32,
    /// Byte offset of the line's first character in its block.
    pub offset: usize,
}

/// What an item draws.
#[derive(Debug, Clone)]
pub enum ItemKind {
    /// A shaped paragraph; `links` holds each span's link target.
    Text {
        /// The shaped text.
        paragraph: Paragraph,
        /// Link target of each span, by span index.
        links: Vec<Option<Link>>,
        /// A list marker hanging in the margin, and its top-left corner in flow
        /// coordinates.
        marker: Option<(Paragraph, iced::Point)>,
        /// Bytes of indentation before the block's own text in the paragraph.
        prefix: usize,
    },
    /// An image.
    Image {
        /// Pixels.
        handle: image::Handle,
        /// Where a click leads, for an image inside a link.
        link: Option<Link>,
    },
    /// A horizontal rule.
    Rule,
}

/// A positioned block.
#[derive(Debug, Clone)]
pub struct Item {
    /// Bounds in flow coordinates.
    pub bounds: Rectangle,
    /// Index of the block in the chapter.
    pub block: usize,
    /// Lines, in flow coordinates.
    pub lines: Vec<Line>,
    /// Content.
    pub kind: ItemKind,
}

/// A page: a vertical window onto the flow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    /// Top of the window in flow coordinates.
    pub top: f32,
    /// Bottom of the window (exclusive).
    pub bottom: f32,
    /// The position of the page's first line.
    pub start: Locator,
}

/// A chapter laid out for one column size and typography.
#[derive(Debug, Clone)]
pub struct ChapterLayout {
    /// Chapter index.
    pub chapter: usize,
    /// Column size the layout was made for.
    pub column: Size,
    /// Positioned blocks.
    pub items: Vec<Item>,
    /// Pages in order. Never empty.
    pub pages: Vec<Page>,
    /// Total height of the flow.
    pub height: f32,
    /// Publisher backgrounds (code listings, sidebars) in flow coordinates.
    /// Consecutive blocks with a background share one rectangle.
    pub backdrops: Vec<Rectangle>,
}

impl ChapterLayout {
    /// Index of the page that shows `locator` (which must be in this chapter).
    pub fn page_of(&self, locator: Locator) -> usize {
        self.pages
            .iter()
            .rposition(|p| (p.start.block, p.start.offset) <= (locator.block, locator.offset))
            .unwrap_or(0)
    }

    /// The flow position (top of the line) that shows `locator`.
    pub fn y_of(&self, locator: Locator) -> f32 {
        self.items
            .iter()
            .filter(|i| i.block <= locator.block)
            .flat_map(|i| i.lines.iter().map(move |l| (i.block, l)))
            .filter(|(block, l)| (*block, l.offset) <= (locator.block, locator.offset))
            .last()
            .map_or(0.0, |(_, l)| l.top)
    }

    /// The position of the first line at or below flow position `y`, or of the last
    /// line when `y` is past the end.
    pub fn locator_at(&self, y: f32) -> Locator {
        let mut lines = self
            .items
            .iter()
            .flat_map(|i| i.lines.iter().map(move |l| (i.block, l)));
        let last = lines.clone().next_back();
        lines.find(|(_, l)| l.bottom > y + 1.0).or(last).map_or(
            Locator::chapter(self.chapter),
            |(block, l)| Locator {
                chapter: self.chapter,
                block,
                offset: l.offset,
            },
        )
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(clippy::struct_excessive_bools)]
struct Atom {
    line: Line,
    block: usize,
    keep_with_next: bool,
    break_before: bool,
    first_of_block: bool,
    last_of_block: bool,
}

fn font_for(base: Font, italic: bool, bold: bool, monospace: bool) -> Font {
    let mut font = if monospace { Font::MONOSPACE } else { base };
    if bold {
        font.weight = Weight::Bold;
    }
    if italic {
        font.style = Style::Italic;
    }
    font
}

/// Byte offset of each paragraph line (text between line breaks) in the text.
pub(crate) fn line_starts(paragraph: &Paragraph) -> Vec<usize> {
    let mut next = 0;
    paragraph
        .buffer()
        .lines
        .iter()
        .map(|line| {
            let start = next;
            next += line.text().len() + 1;
            start
        })
        .collect()
}

/// Horizontal offset of a paragraph inside its item: iced shrinks paragraphs to
/// their widest line, so centered and right-aligned text is positioned here.
pub(crate) fn text_offset(paragraph: &Paragraph, width: f32) -> f32 {
    let slack = (width - paragraph.min_bounds().width).max(0.0);
    match paragraph.align_x() {
        text::Alignment::Center => slack / 2.0,
        text::Alignment::Right => slack,
        _ => 0.0,
    }
}

/// Lays out chapter `index` of `book` into pages of `column` size.
/// Use `column.height = f32::INFINITY` for one continuous page (scrolling).
#[allow(clippy::too_many_lines)]
pub fn layout(book: &Book, index: usize, typography: &Typography, column: Size) -> ChapterLayout {
    let base = typography.size;
    let mut items = Vec::new();
    let mut atoms: Vec<Atom> = Vec::new();
    let mut y = 0.0f32;
    let mut previous_margin = 0.0f32;
    let mut backdrops: Vec<Rectangle> = Vec::new();
    let mut previous_background = false;
    let blocks = book
        .chapters
        .get(index)
        .map(|c| c.content.blocks.as_slice())
        .unwrap_or_default();

    for (block_index, block) in blocks.iter().enumerate() {
        let gap = if block.page_break_before {
            0.0
        } else {
            previous_margin.max(block.margin_top) * base
        };
        let top = if items.is_empty() {
            block.margin_top * base
        } else {
            y + gap
        };
        let mut left = (block.margin_left * base).min(column.width * 0.3);
        let right = (block.margin_right * base).min(column.width * 0.3);
        // A hanging marker needs room in the margin; indent the block if there is none.
        let marker = block.marker.as_ref().map(|run| {
            let size = base * run.style.size;
            let paragraph = Paragraph::with_spans(text::Text {
                content: &[Span::<'_, (), Font>::new(run.text.as_str())
                    .size(Pixels(size))
                    .font(font_for(
                        typography.font,
                        run.style.italic,
                        run.style.bold,
                        run.style.monospace,
                    ))],
                bounds: Size::INFINITE,
                size: Pixels(size),
                line_height: text::LineHeight::Relative(typography.line_height),
                font: typography.font,
                align_x: text::Alignment::Left,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
            });
            let room = paragraph.min_width() + size * 0.5;
            left = left.max(room.min(column.width * 0.3));
            (paragraph, room)
        });
        let width = (column.width - left - right).max(column.width * 0.4);

        let (item, keep) = match &block.kind {
            BlockKind::Text {
                runs,
                align,
                indent,
                size,
                heading,
                ..
            } => {
                let mut spans: Vec<Span<'_, (), Font>> = Vec::with_capacity(runs.len() + 1);
                let mut links = Vec::with_capacity(runs.len() + 1);
                let mut prefix_len = 0;
                if *indent > 0.05 {
                    let halves = (indent * 2.0).round().max(1.0);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let halves = halves as usize;
                    // The word joiner glues the indent to the first word, so
                    // justification never stretches it.
                    let prefix = format!(
                        "{}{}\u{2060}",
                        "\u{2003}".repeat(halves / 2),
                        if halves % 2 == 1 { "\u{2002}" } else { "" }
                    );
                    prefix_len = prefix.len();
                    spans.push(Span::new(prefix).size(base).font(typography.font));
                    links.push(None);
                }
                for run in runs {
                    let style = &run.style;
                    let mut span = Span::new(run.text.as_str())
                        .size(Pixels(base * style.size))
                        .font(font_for(
                            typography.font,
                            style.italic,
                            style.bold,
                            style.monospace,
                        ));
                    if style.link.is_some() {
                        span = span.color(typography.link);
                    }
                    if style.script != Script::Normal {
                        span = span.line_height(text::LineHeight::Relative(1.0));
                    }
                    spans.push(span);
                    links.push(style.link.clone());
                }
                let align_x = match align {
                    Align::Center => text::Alignment::Center,
                    Align::End => text::Alignment::Right,
                    Align::Justify if typography.justify => text::Alignment::Justified,
                    Align::Start if typography.justify && !heading => text::Alignment::Justified,
                    Align::Start | Align::Justify => text::Alignment::Left,
                };
                let line_height = if *heading {
                    typography.line_height.min(1.25)
                } else {
                    typography.line_height
                };
                let marker =
                    marker.map(|(paragraph, room)| (paragraph, iced::Point::new(left - room, top)));
                let paragraph = Paragraph::with_spans(text::Text {
                    content: spans.as_slice(),
                    bounds: Size::new(width, f32::INFINITY),
                    size: Pixels(base * size),
                    line_height: text::LineHeight::Relative(line_height),
                    font: typography.font,
                    align_x,
                    align_y: alignment::Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::WordOrGlyph,
                });
                let buffer = paragraph.buffer();
                let starts = line_starts(&paragraph);
                let mut flow_lines: Vec<Line> = buffer
                    .layout_runs()
                    .map(|run| {
                        let first = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                        Line {
                            top: top + run.line_top,
                            bottom: top + run.line_top + run.line_height,
                            offset: (starts.get(run.line_i).copied().unwrap_or(0) + first)
                                .saturating_sub(prefix_len),
                        }
                    })
                    .collect();
                if flow_lines.is_empty() {
                    flow_lines.push(Line {
                        top,
                        bottom: top + base * line_height,
                        offset: 0,
                    });
                }
                let height = flow_lines.last().map_or(0.0, |l| l.bottom) - top;
                (
                    Item {
                        bounds: Rectangle::new(
                            iced::Point::new(left, top),
                            Size::new(width, height),
                        ),
                        block: block_index,
                        lines: flow_lines,
                        kind: ItemKind::Text {
                            paragraph,
                            links,
                            marker,
                            prefix: prefix_len,
                        },
                    },
                    *heading,
                )
            }
            BlockKind::Image { path, link, .. } => {
                let Some(picture) = book.pictures.get(path) else {
                    continue;
                };
                #[allow(clippy::cast_precision_loss)]
                let (w, h) = (picture.width as f32, picture.height as f32);
                let max_h = if column.height.is_finite() {
                    column.height
                } else {
                    f32::MAX
                };
                let scale = (width / w).min(max_h / h).min(1.0);
                let size = Size::new((w * scale).floor().max(1.0), (h * scale).floor().max(1.0));
                let x = left + (width - size.width) / 2.0;
                (
                    Item {
                        bounds: Rectangle::new(iced::Point::new(x, top), size),
                        block: block_index,
                        lines: vec![Line {
                            top,
                            bottom: top + size.height,
                            offset: 0,
                        }],
                        kind: ItemKind::Image {
                            handle: picture.handle.clone(),
                            link: link.clone(),
                        },
                    },
                    false,
                )
            }
            BlockKind::Rule => {
                let x = left + width * 0.3;
                (
                    Item {
                        bounds: Rectangle::new(
                            iced::Point::new(x, top + base * 0.5),
                            Size::new(width * 0.4, 1.0),
                        ),
                        block: block_index,
                        lines: vec![Line {
                            top,
                            bottom: top + base,
                            offset: 0,
                        }],
                        kind: ItemKind::Rule,
                    },
                    false,
                )
            }
        };

        if block.background {
            let [pad_top, pad_right, pad_bottom, pad_left] = block.padding.map(|p| p * base);
            let bottom = item.lines.last().map_or(top, |l| l.bottom);
            let rect = Rectangle::new(
                iced::Point::new((left - pad_left).max(0.0), top - pad_top),
                Size::new(
                    (column.width - right + pad_right).min(column.width)
                        - (left - pad_left).max(0.0),
                    bottom + pad_bottom - (top - pad_top),
                ),
            );
            match backdrops.last_mut() {
                // One listing, one box: join it to the box of the block before.
                Some(last) if previous_background => *last = last.union(&rect),
                _ => backdrops.push(rect),
            }
        }
        previous_background = block.background;

        let count = item.lines.len();
        for (i, line) in item.lines.iter().enumerate() {
            atoms.push(Atom {
                line: *line,
                block: block_index,
                keep_with_next: keep,
                break_before: i == 0 && block.page_break_before,
                first_of_block: i == 0,
                last_of_block: i + 1 == count,
            });
        }
        y = item.lines.last().map_or(top, |l| l.bottom);
        previous_margin = block.margin_bottom;
        items.push(item);
    }

    let pages = paginate(&atoms, column.height, index);
    ChapterLayout {
        chapter: index,
        column,
        items,
        pages,
        height: y,
        backdrops,
    }
}

fn paginate(atoms: &[Atom], height: f32, chapter: usize) -> Vec<Page> {
    let locator = |a: &Atom| Locator {
        chapter,
        block: a.block,
        offset: a.line.offset,
    };
    let Some(last) = atoms.last() else {
        return vec![Page {
            top: 0.0,
            bottom: 0.0,
            start: Locator::chapter(chapter),
        }];
    };
    let mut pages = Vec::new();
    let mut first = 0;
    let mut top = 0.0;
    let mut i = 0;
    while i < atoms.len() {
        let atom = atoms[i];
        let overflow = atom.line.bottom - top > height + 0.5;
        if i > first && (atom.break_before || overflow) {
            let mut b = i;
            if !atom.break_before {
                // Keep headings with what follows them.
                while b > first + 1 && atoms[b - 1].keep_with_next {
                    b -= 1;
                }
                // Avoid a paragraph's last line alone at the top of a page (widow)…
                if b == i
                    && b > first + 2
                    && atoms[b].last_of_block
                    && !atoms[b].first_of_block
                    && !atoms[b - 1].first_of_block
                {
                    b -= 1;
                }
                // …and its first line alone at the bottom (orphan).
                if b > first + 1 && atoms[b - 1].first_of_block && !atoms[b - 1].last_of_block {
                    b -= 1;
                    // Moving that line can leave a heading behind; it goes too.
                    while b > first + 1 && atoms[b - 1].keep_with_next {
                        b -= 1;
                    }
                }
            }
            pages.push(Page {
                top,
                bottom: atoms[b].line.top,
                start: if pages.is_empty() {
                    Locator::chapter(chapter)
                } else {
                    locator(&atoms[first])
                },
            });
            first = b;
            top = atoms[b].line.top;
            if b == i {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    pages.push(Page {
        top,
        bottom: last.line.bottom,
        start: if pages.is_empty() {
            Locator::chapter(chapter)
        } else {
            locator(&atoms[first])
        },
    });
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(top: f32, block: usize, first: bool, last: bool) -> Atom {
        Atom {
            line: Line {
                top,
                bottom: top + 10.0,
                offset: 0,
            },
            block,
            keep_with_next: false,
            break_before: false,
            first_of_block: first,
            last_of_block: last,
        }
    }

    #[test]
    fn pages_break_on_lines_and_never_exceed_height() {
        // Ten single-line blocks, 10px each, on 35px pages → 3 lines per page.
        let atoms: Vec<Atom> = (0..10)
            .map(|i| atom(i as f32 * 10.0, i, true, true))
            .collect();
        let pages = paginate(&atoms, 35.0, 0);
        assert_eq!(pages.len(), 4);
        for p in &pages {
            assert!(p.bottom - p.top <= 35.0);
        }
        assert_eq!(pages[1].top, 30.0);
        assert_eq!(pages[1].start.block, 3);
        assert_eq!(pages[0].start, Locator::chapter(0));
    }

    #[test]
    fn headings_stay_with_next_and_forced_breaks() {
        let mut atoms: Vec<Atom> = (0..6)
            .map(|i| atom(i as f32 * 10.0, i, true, true))
            .collect();
        atoms[2].keep_with_next = true; // heading as the last line that would fit
        atoms[5].break_before = true;
        let pages = paginate(&atoms, 30.0, 0);
        assert_eq!(pages[1].start.block, 2);
        assert_eq!(pages[2].start.block, 5);
    }

    #[test]
    fn widows_move_a_line_over() {
        // Block 0 has 4 lines; page fits 3 → its last line would be alone.
        let mut atoms: Vec<Atom> = (0..4)
            .map(|i| atom(i as f32 * 10.0, 0, i == 0, i == 3))
            .collect();
        atoms.push(atom(40.0, 1, true, true));
        let pages = paginate(&atoms, 30.0, 0);
        assert_eq!(pages[0].bottom, 20.0);
    }

    #[test]
    fn real_text_paginates_consistently() {
        use crate::book::Chapter;
        use crate::content;
        use crate::css::Stylesheet;
        use crate::dom;

        let mut paragraphs = String::new();
        for i in 0..60 {
            use std::fmt::Write as _;
            let _ = write!(
                paragraphs,
                "<p>Paragraph {i}. It was the best of times, it was the worst of times, it was the age of wisdom, it was the age of foolishness.</p>"
            );
        }
        let html = format!("<html><body><h1>One</h1>{paragraphs}</body></html>");
        let root = dom::parse(&html);
        let chapter = Chapter {
            path: "c.xhtml".into(),
            linear: true,
            content: content::build(&root, &Stylesheet::default(), &|h| (h.to_owned(), None)),
            heading: None,
        };
        let book = Book::from_chapters(vec![chapter]);
        let column = Size::new(420.0, 600.0);
        let laid = layout(&book, 0, &Typography::default(), column);

        assert!(laid.pages.len() > 3, "{} pages", laid.pages.len());
        for (i, page) in laid.pages.iter().enumerate() {
            assert!(
                page.bottom - page.top <= column.height + 0.5,
                "page {i} too tall"
            );
            assert_eq!(laid.page_of(page.start), i);
            if i > 0 {
                assert_eq!(page.top, laid.pages[i - 1].bottom);
            }
        }
        // A position in the middle of the chapter maps to a page that contains it.
        let middle = Locator {
            chapter: 0,
            block: 30,
            offset: 40,
        };
        let p = laid.pages[laid.page_of(middle)];
        let y = laid.y_of(middle);
        assert!(p.top <= y && y < p.bottom);
        // Bigger text means more pages.
        let large = Typography {
            size: 28.0,
            ..Typography::default()
        };
        assert!(layout(&book, 0, &large, column).pages.len() > laid.pages.len());
    }

    #[test]
    fn empty_chapters_have_one_page() {
        assert_eq!(paginate(&[], 100.0, 2).len(), 1);
    }
}

#[cfg(test)]
mod indent_tests {
    use super::*;
    use crate::book::Chapter;
    use crate::css::Stylesheet;
    use crate::{content, dom};

    /// x of the first visible glyph of each item's first line.
    fn first_x(laid: &ChapterLayout) -> Vec<f32> {
        laid.items
            .iter()
            .map(|item| {
                let ItemKind::Text { paragraph, .. } = &item.kind else {
                    panic!()
                };
                let run = paragraph.buffer().layout_runs().next().unwrap();
                run.glyphs
                    .iter()
                    .find(|g| {
                        !run.text[g.start..g.end].chars().all(char::is_whitespace)
                            && &run.text[g.start..g.end] != "\u{2060}"
                    })
                    .map_or(0.0, |g| g.x)
            })
            .collect()
    }

    #[test]
    fn justified_indents_are_all_equal() {
        let html: String = [
            "Short words here and there, then more words to fill the line and wrap again later on.",
            "Extraordinarily lengthy vocabulary predominantly characterises this particular paragraph.",
            "A b c d e f g h i j k l m n o p q r s t u v w x y z a b c d e f g h i j k l m n o p.",
        ]
        .iter()
        .fold(String::new(), |mut html, t| {
            html.push_str("<p style='text-indent: 2em'>");
            html.push_str(t);
            html.push_str("</p>");
            html
        });
        let root = dom::parse(&format!("<html><body>{html}</body></html>"));
        let chapter = Chapter {
            path: "c.xhtml".into(),
            linear: true,
            content: content::build(&root, &Stylesheet::default(), &|h| (h.to_owned(), None)),
            heading: None,
        };
        let book = Book::from_chapters(vec![chapter]);
        let laid = layout(&book, 0, &Typography::default(), Size::new(300.0, 900.0));
        let xs = first_x(&laid);
        assert!(
            xs.iter().all(|x| (x - xs[0]).abs() < 0.5 && *x > 10.0),
            "{xs:?}"
        );
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::book::Chapter;
    use crate::css::Stylesheet;
    use crate::{content, dom};

    fn laid(html: &str, css: &str, column: Size) -> (Book, ChapterLayout) {
        let root = dom::parse(html);
        let chapter = Chapter {
            path: "c.xhtml".into(),
            linear: true,
            content: content::build(&root, &Stylesheet::parse(css), &|h| (h.to_owned(), None)),
            heading: None,
        };
        let book = Book::from_chapters(vec![chapter]);
        let laid = layout(&book, 0, &Typography::default(), column);
        (book, laid)
    }

    #[test]
    fn markers_hang_left_of_the_text() {
        let long = "word ".repeat(60);
        let (_, laid) = laid(
            &format!("<html><body><p>Intro.</p><ul><li>{long}</li></ul></body></html>"),
            "",
            Size::new(400.0, 2000.0),
        );
        let item = &laid.items[1];
        let ItemKind::Text { marker, .. } = &item.kind else {
            panic!()
        };
        let (marker, at) = marker.as_ref().expect("a hanging marker");
        // The marker sits wholly in the margin, left of every line of text.
        assert!(at.x + marker.min_width() < item.bounds.x);
        assert!(item.lines.len() > 2, "the item wraps");
        assert_eq!(at.y, item.bounds.y);
    }

    #[test]
    fn below_the_last_line_is_the_last_line() {
        let html = "<html><body><p>First.</p><p>Last.</p></body></html>";
        let (_, laid) = laid(html, "", Size::new(400.0, f32::INFINITY));
        let last = laid.locator_at(laid.items[1].bounds.y);
        assert_eq!(last.block, 1);
        assert_eq!(laid.locator_at(laid.height + 20.0), last);
    }

    #[test]
    fn a_listing_is_one_box() {
        let (_, laid) = laid(
            "<html><body><p>Before.</p>\
             <div class='code'><div>line one</div></div>\
             <div class='code'><div>line two</div></div>\
             <div class='code'><div>line three</div></div>\
             <p>After.</p>\
             <div class='code'><div>another listing</div></div></body></html>",
            ".code { background-color: #f2f2f2; padding: 0.25em 0 0.5em 0 }",
            Size::new(500.0, 2000.0),
        );
        assert_eq!(laid.backdrops.len(), 2, "{:?}", laid.backdrops);
        let first = laid.backdrops[0];
        let line = |i: usize| laid.items[i].bounds;
        // The box covers all three lines and the padding around them.
        assert!(first.y < line(1).y && first.y + first.height > line(3).y + line(3).height);
        // It stops before the paragraph after it.
        assert!(first.y + first.height <= line(4).y);
    }

    #[test]
    fn styled_headings_stay_with_their_text() {
        // A heading-like div right where a page would end.
        let filler =
            "<div class='p'>Some body text that fills a line or two of the page.</div>".repeat(9);
        let html = format!(
            "<html><body>{filler}<div class='h'>A Section Heading</div><div class='p'>{}</div></body></html>",
            "The section's first paragraph. ".repeat(8)
        );
        for height in (300..700).step_by(7) {
            let (book, laid) = laid(
                &html,
                ".h { font-size: 1.5rem } .p { font-size: 1rem }",
                Size::new(420.0, height as f32),
            );
            let heading = book.chapters[0].content.blocks.len() - 2;
            for page in &laid.pages[..laid.pages.len() - 1] {
                let last = laid
                    .items
                    .iter()
                    .filter(|i| i.bounds.y >= page.top && i.bounds.y < page.bottom)
                    .last()
                    .unwrap();
                assert_ne!(last.block, heading, "heading stranded at height {height}");
            }
        }
    }
}
