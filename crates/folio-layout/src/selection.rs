//! Selecting text: from a point to a position, from a range to the rectangles that
//! highlight it, and from a range to clean text for the clipboard.

use iced::advanced::graphics::text::cosmic_text::Cursor;
use iced::{Point, Rectangle, Size};

use crate::book::{Book, Locator};
use crate::content::{Block, BlockKind};
use crate::layout::{ChapterLayout, ItemKind, line_starts, text_offset};

impl ChapterLayout {
    /// The text position nearest to `point`, in flow coordinates.
    pub fn position_at(&self, point: Point) -> Option<Locator> {
        let distance = |r: &Rectangle| (r.y - point.y).max(point.y - (r.y + r.height)).max(0.0);
        let item = self
            .items
            .iter()
            .min_by(|a, b| distance(&a.bounds).total_cmp(&distance(&b.bounds)))?;
        let bounds = item.bounds;
        let offset = match &item.kind {
            ItemKind::Text {
                paragraph, prefix, ..
            } => {
                let x = point.x - bounds.x - text_offset(paragraph, bounds.width);
                let y = (point.y - bounds.y).clamp(0.0, (bounds.height - 0.5).max(0.0));
                let cursor = paragraph.buffer().hit(x, y)?;
                let start = line_starts(paragraph)
                    .get(cursor.line)
                    .copied()
                    .unwrap_or(0);
                (start + cursor.index).saturating_sub(*prefix)
            }
            // Images and rules are selected whole.
            _ => usize::from(point.y > bounds.y + bounds.height / 2.0),
        };
        Some(Locator {
            chapter: self.chapter,
            block: item.block,
            offset,
        })
    }

    /// Rectangles covering the text from `start` to `end` that shows between flow
    /// positions `top` and `bottom`.
    pub fn highlights(
        &self,
        start: Locator,
        end: Locator,
        top: f32,
        bottom: f32,
    ) -> Vec<Rectangle> {
        let mut rects = Vec::new();
        for item in &self.items {
            let bounds = item.bounds;
            if bounds.y + bounds.height < top || bounds.y > bottom {
                continue;
            }
            let at = |offset| Locator {
                chapter: self.chapter,
                block: item.block,
                offset,
            };
            if at(usize::MAX) < start || at(0) >= end {
                continue;
            }
            let from = if at(0) > start { 0 } else { start.offset };
            let to = if at(usize::MAX) < end {
                usize::MAX
            } else {
                end.offset
            };
            match &item.kind {
                ItemKind::Text {
                    paragraph, prefix, ..
                } => {
                    let x = bounds.x + text_offset(paragraph, bounds.width);
                    let starts = line_starts(paragraph);
                    let (from, to) = (from + prefix, to.saturating_add(*prefix));
                    for run in paragraph.buffer().layout_runs() {
                        let line = starts.get(run.line_i).copied().unwrap_or(0);
                        if to < line || from > line + run.text.len() {
                            continue;
                        }
                        let cursor = |offset: usize| {
                            Cursor::new(run.line_i, offset.saturating_sub(line).min(run.text.len()))
                        };
                        if let Some((left, width)) = run.highlight(cursor(from), cursor(to))
                            && width > 0.0
                        {
                            rects.push(Rectangle::new(
                                Point::new(x + left, bounds.y + run.line_top),
                                Size::new(width, run.line_height),
                            ));
                        }
                    }
                }
                ItemKind::Image { .. } if from == 0 && to >= 1 => rects.push(bounds),
                _ => {}
            }
        }
        rects
    }
}

/// `text` cut to the bytes `from..to`, moved to character boundaries if needed.
fn slice(text: &str, from: usize, to: usize) -> &str {
    let boundary = |at: usize| {
        (0..=at.min(text.len()))
            .rev()
            .find(|i| text.is_char_boundary(*i))
            .unwrap_or(0)
    };
    let to = boundary(to);
    &text[boundary(from).min(to)..to]
}

impl Book {
    fn block(&self, at: Locator) -> Option<&Block> {
        self.chapters.get(at.chapter)?.content.blocks.get(at.block)
    }

    /// The start and end of the block at `at`, or of the line where lines are kept as
    /// they are.
    pub fn block_range(&self, at: Locator) -> (Locator, Locator) {
        if let Some(block) = self.block(at)
            && let BlockKind::Text {
                preformatted: true, ..
            } = block.kind
        {
            let text = block.text();
            let before = slice(&text, 0, at.offset);
            let start = before.rfind('\n').map_or(0, |i| i + 1);
            let end = text[before.len()..]
                .find('\n')
                .map_or(text.len(), |i| before.len() + i);
            return (
                Locator {
                    offset: start,
                    ..at
                },
                Locator { offset: end, ..at },
            );
        }
        let len = self.block(at).map_or(0, Block::len);
        (Locator { offset: 0, ..at }, Locator { offset: len, ..at })
    }

    /// The start and end of the word at `at`, or of the single character there
    /// when it is not part of a word.
    pub fn word_range(&self, at: Locator) -> (Locator, Locator) {
        let Some(block) = self.block(at) else {
            return (at, at);
        };
        if !matches!(block.kind, BlockKind::Text { .. }) {
            return self.block_range(at);
        }
        let text = block.text();
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let is_word = |i: usize| {
            let plain = |i: usize| {
                chars
                    .get(i)
                    .is_some_and(|(_, c)| c.is_alphanumeric() || *c == '_')
            };
            // Apostrophes count inside a word: "don't".
            plain(i)
                || (matches!(chars.get(i), Some((_, '\'' | '\u{2019}')))
                    && i > 0
                    && plain(i - 1)
                    && plain(i + 1))
        };
        // The character after the position; at the end of a word, the one before.
        let mut index = chars.partition_point(|(i, _)| *i < at.offset);
        if !is_word(index) && index > 0 && (is_word(index - 1) || index == chars.len()) {
            index -= 1;
        }
        let (mut first, mut last) = (index, index);
        if is_word(index) {
            while first > 0 && is_word(first - 1) {
                first -= 1;
            }
            while is_word(last + 1) {
                last += 1;
            }
        }
        let byte = |i: usize| chars.get(i).map_or(text.len(), |(b, _)| *b);
        (
            Locator {
                offset: byte(first),
                ..at
            },
            Locator {
                offset: byte(last + 1),
                ..at
            },
        )
    }

    /// The text from `start` to `end`, ready for pasting elsewhere: paragraphs are
    /// separated by a blank line, lists and code listings by line breaks; list
    /// markers are kept; non-breaking spaces become plain ones, so code indented
    /// with them still works.
    pub fn text_between(&self, start: Locator, end: Locator) -> String {
        let mut out = String::new();
        let mut previous: Option<&Block> = None;
        let chapters = self.chapters.iter().enumerate().take(end.chapter + 1);
        for (chapter, content) in chapters.skip(start.chapter) {
            for (index, block) in content.content.blocks.iter().enumerate() {
                let at = |offset| Locator {
                    chapter,
                    block: index,
                    offset,
                };
                if !matches!(block.kind, BlockKind::Text { .. })
                    || at(block.len()) <= start
                    || at(0) >= end
                {
                    continue;
                }
                let from = if at(0) > start { 0 } else { start.offset };
                let to = if at(block.len()) < end {
                    block.len()
                } else {
                    end.offset
                };
                let text = block.text();
                let text = slice(&text, from, to);
                if text.is_empty() {
                    continue;
                }
                if let Some(previous) = previous {
                    let together = (previous.background && block.background)
                        || (previous.marker.is_some() && block.marker.is_some());
                    out.push_str(if together { "\n" } else { "\n\n" });
                }
                if from == 0
                    && let Some(marker) = &block.marker
                {
                    out.push_str(marker.text.trim());
                    out.push(' ');
                }
                for c in text.chars() {
                    match c {
                        '\u{a0}' => out.push(' '),
                        // Invisible hyphenation and joining hints.
                        '\u{ad}' | '\u{2060}' | '\u{feff}' => {}
                        c => out.push(c),
                    }
                }
                previous = Some(block);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Chapter;
    use crate::css::Stylesheet;
    use crate::layout::{Typography, layout};
    use crate::{content, dom};

    fn book(chapters: &[&str]) -> Book {
        let css = Stylesheet::parse(".code { background-color: #eee }");
        Book::from_chapters(
            chapters
                .iter()
                .map(|body| Chapter {
                    path: "c.xhtml".into(),
                    linear: true,
                    content: content::build(
                        &dom::parse(&format!("<html><body>{body}</body></html>")),
                        &css,
                        &|h| (h.to_owned(), None),
                    ),
                    heading: None,
                })
                .collect(),
        )
    }

    fn at(chapter: usize, block: usize, offset: usize) -> Locator {
        Locator {
            chapter,
            block,
            offset,
        }
    }

    /// Every character is found again at the middle of its own highlight.
    #[test]
    fn points_and_highlights_agree() {
        let words = "Short and considerably longer words fill several lines of text. ".repeat(4);
        let book = book(&[&format!(
            "<p style='text-indent: 2em; text-align: justify'>{words}</p>\
             <p style='text-align: center'>In the middle</p>\
             <p style='text-align: right'>At the end<br/>of two lines</p>\
             <ul><li>{words}</li></ul>"
        )]);
        let laid = layout(&book, 0, &Typography::default(), Size::new(420.0, 600.0));
        for (block, content) in book.chapters[0].content.blocks.iter().enumerate() {
            for (offset, c) in content.text().char_indices() {
                if c.is_whitespace() {
                    continue;
                }
                let (start, end) = (at(0, block, offset), at(0, block, offset + c.len_utf8()));
                let rects = laid.highlights(start, end, 0.0, f32::MAX);
                assert_eq!(rects.len(), 1, "{block}/{offset} {c:?}");
                let r = rects[0];
                // Just right of the left edge: the position before the character.
                let hit = laid.position_at(Point::new(r.x + r.width * 0.25, r.y + r.height / 2.0));
                assert_eq!(hit, Some(start), "{c:?}");
            }
        }
    }

    #[test]
    fn points_outside_the_text_find_the_nearest_position() {
        let book = book(&["<p>First.</p><p>Last.</p>"]);
        let laid = layout(&book, 0, &Typography::default(), Size::new(400.0, 600.0));
        assert_eq!(
            laid.position_at(Point::new(-50.0, -50.0)),
            Some(at(0, 0, 0))
        );
        assert_eq!(
            laid.position_at(Point::new(900.0, 9000.0)),
            Some(at(0, 1, 5))
        );
    }

    #[test]
    fn highlights_stay_inside_the_window_and_the_range() {
        let book = book(&["<p>One.</p><p>Two.</p><p>Three.</p>"]);
        let laid = layout(&book, 0, &Typography::default(), Size::new(400.0, 600.0));
        let all = laid.highlights(at(0, 0, 0), at(0, 2, 6), 0.0, f32::MAX);
        assert_eq!(all.len(), 3);
        // Nothing in other chapters, nothing for an empty range.
        assert!(
            laid.highlights(at(1, 0, 0), at(2, 0, 0), 0.0, f32::MAX)
                .is_empty()
        );
        assert!(
            laid.highlights(at(0, 1, 2), at(0, 1, 2), 0.0, f32::MAX)
                .is_empty()
        );
        // A range starting in an earlier chapter covers this one from its start.
        let laid_from_before = laid.highlights(Locator::default(), at(5, 0, 0), 0.0, f32::MAX);
        assert_eq!(laid_from_before.len(), 3);
        let first = laid.items[0].bounds;
        let visible = laid.highlights(at(0, 0, 0), at(0, 2, 6), 0.0, first.height * 0.5);
        assert_eq!(visible.len(), 1);
    }

    #[test]
    fn words_and_blocks() {
        let book = book(&["<p>I don’t know, café_1!</p>"]);
        let word = |offset| {
            let (a, b) = book.word_range(at(0, 0, offset));
            book.text_between(a, b)
        };
        assert_eq!(word(0), "I");
        assert_eq!(word(3), "don’t");
        assert_eq!(word(2), "don’t", "from its first letter");
        assert_eq!(word(9), "don’t", "from just after its last letter");
        let cafe = book.chapters[0].content.blocks[0]
            .text()
            .find("café")
            .unwrap();
        assert_eq!(word(cafe + 2), "café_1");
        let end = book.chapters[0].content.blocks[0].len();
        assert_eq!(word(end), "!");
        let (a, b) = book.block_range(at(0, 0, 4));
        assert_eq!(book.text_between(a, b), "I don’t know, café_1!");
    }

    #[test]
    fn fixed_pages_work_like_chapters() {
        let mut book = Book::paged("Doc".into(), 3, Vec::new());
        book.set_page_text(0, "First line\nsecond li\u{ad}ne".into());
        book.set_page_text(2, "Last page".into());
        let (a, b) = book.block_range(at(0, 0, 14));
        assert_eq!(book.text_between(a, b), "second line");
        let (a, b) = book.word_range(at(0, 0, 2));
        assert_eq!(book.text_between(a, b), "First");
        assert_eq!(
            book.text_between(at(0, 0, 11), at(2, 0, 4)),
            "second line\n\nLast"
        );
        // Lines and split words do not get in the way of searching.
        let found = book.search("line second line", 5);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].start, at(0, 0, 6));
        assert!(!found[0].text.contains('\n'), "results are single lines");
        assert_eq!(book.search("page", 5)[0].start, at(2, 0, 5));
    }

    #[test]
    fn copied_text_is_clean() {
        let book = book(&[
            "<p>First para.</p><p>Second&#173;ary para.</p>\
             <ul><li>one</li><li>two</li></ul>\
             <div class='code'>def f():</div><div class='code'>&#160;&#160; return 1</div>",
            "<p>Next section.</p>",
        ]);
        assert_eq!(
            book.text_between(at(0, 0, 6), at(1, 0, 4)),
            "para.\n\nSecondary para.\n\n• one\n• two\n\ndef f():\n   return 1\n\nNext"
        );
        // Starting inside a list item leaves its marker out.
        assert_eq!(book.text_between(at(0, 2, 1), at(0, 3, 3)), "ne\n• two");
        // Offsets inside a character never panic.
        assert_eq!(slice("é", 1, 2), "é");
        assert_eq!(book.text_between(at(0, 0, 3), at(0, 0, 3)), "");
    }
}
