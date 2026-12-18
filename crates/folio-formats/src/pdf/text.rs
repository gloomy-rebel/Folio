//! The text of PDF pages and the place of every character.

use pdfium_render::prelude::{PdfPage, PdfPoints, PdfRect, PdfRenderConfig};

use super::Target;

/// A rectangle on a page, in points from its top-left corner as displayed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl Area {
    fn right(&self) -> f32 {
        self.x + self.width
    }

    fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Whether the point is inside.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }

    fn union(&self, other: &Area) -> Area {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Area {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }
}

/// A page's text, where its characters are, and its links.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageText {
    /// The text; the same as the page's plain text.
    pub text: String,
    /// Byte offset and place of every visible character, in text order.
    pub places: Vec<(u32, Area)>,
    /// Links and where they lead.
    pub links: Vec<(Area, Target)>,
}

impl PageText {
    fn char_len(&self, offset: usize) -> usize {
        self.text
            .get(offset..)
            .and_then(|t| t.chars().next())
            .map_or(0, char::len_utf8)
    }

    /// The text offset nearest to a point: before a character left of its middle,
    /// after it otherwise.
    pub fn position_at(&self, x: f32, y: f32) -> usize {
        let distance = |a: &Area| {
            let dx = (a.x - x).max(x - a.right()).max(0.0);
            let dy = (a.y - y).max(y - a.bottom()).max(0.0);
            // The line counts more than the place in it.
            dx + 8.0 * dy
        };
        self.places
            .iter()
            .min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)))
            .map_or(0, |(offset, area)| {
                let offset = *offset as usize;
                if x < area.x + area.width / 2.0 {
                    offset
                } else {
                    offset + self.char_len(offset)
                }
            })
    }

    /// Whether the point is on a line of text.
    pub fn is_on_text(&self, x: f32, y: f32) -> bool {
        self.places.iter().any(|(_, a)| {
            let room = a.height * 0.5;
            x >= a.x - room && x <= a.right() + room && y >= a.y && y <= a.bottom()
        })
    }

    /// Rectangles covering the characters from `from` up to `to`, one for each run
    /// of characters next to each other on a line.
    pub fn areas(&self, from: usize, to: usize) -> Vec<Area> {
        let mut runs: Vec<Area> = Vec::new();
        for (offset, area) in &self.places {
            let offset = *offset as usize;
            if offset < from || offset >= to {
                continue;
            }
            match runs.last_mut() {
                Some(run) if follows(run, area) => *run = run.union(area),
                _ => runs.push(*area),
            }
        }
        runs
    }

    /// The link at a point.
    pub fn link_at(&self, x: f32, y: f32) -> Option<&Target> {
        self.links
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, target)| target)
    }
}

/// Whether `next` continues the line of `run`.
fn follows(run: &Area, next: &Area) -> bool {
    let overlap = run.bottom().min(next.bottom()) - run.y.max(next.y);
    let height = run.height.min(next.height).max(0.1);
    let gap = (next.x - run.right()).max(run.x - next.right());
    overlap > height * 0.4 && gap < run.height.max(next.height) * 2.0
}

/// How a page's own coordinates become places on the displayed page: PDF measures
/// from the bottom left, pages can be rotated, and may start anywhere.
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    origin: (f32, f32),
    along_x: (f32, f32),
    along_y: (f32, f32),
}

impl Placement {
    /// Measured with PDFium's own conversion of three points.
    #[allow(clippy::cast_precision_loss)]
    pub fn of(page: &PdfPage<'_>) -> Self {
        const FINE: f32 = 64.0;
        const FAR: f32 = 1000.0;
        let config = PdfRenderConfig::new().scale_page_by_factor(FINE);
        let place = |x: f32, y: f32| {
            page.points_to_pixels(PdfPoints::new(x), PdfPoints::new(y), &config)
                .map(|(x, y)| (x as f32 / FINE, y as f32 / FINE))
                .ok()
        };
        let height = page.height().value;
        match (place(0.0, 0.0), place(FAR, 0.0), place(0.0, FAR)) {
            (Some(o), Some(x), Some(y)) => Self {
                origin: o,
                along_x: ((x.0 - o.0) / FAR, (x.1 - o.1) / FAR),
                along_y: ((y.0 - o.0) / FAR, (y.1 - o.1) / FAR),
            },
            _ => Self {
                origin: (0.0, height),
                along_x: (1.0, 0.0),
                along_y: (0.0, -1.0),
            },
        }
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.origin.0 + x * self.along_x.0 + y * self.along_y.0,
            self.origin.1 + x * self.along_x.1 + y * self.along_y.1,
        )
    }

    /// A PDF rectangle as displayed.
    pub fn area(&self, rect: &PdfRect) -> Area {
        let a = self.point(rect.left().value, rect.bottom().value);
        let b = self.point(rect.right().value, rect.top().value);
        Area {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: (a.0 - b.0).abs(),
            height: (a.1 - b.1).abs(),
        }
    }
}

/// Goes through a page's characters as text: `add` gets each character kept and the
/// number of the PDF character it comes from.
///
/// PDFium ends lines with `\r\n` and marks words split between two lines: those are
/// joined again with an invisible soft hyphen, so they can be found and copied whole.
fn read(characters: impl Iterator<Item = char>, mut add: impl FnMut(usize, char)) {
    let mut joining = false;
    for (index, c) in characters.enumerate() {
        match c {
            '\r' | '\0' => {}
            '\u{2}' | '\u{fffe}' => {
                joining = true;
                add(index, '\u{ad}');
            }
            '\n' if joining => {}
            c => {
                joining = false;
                add(index, c);
            }
        }
    }
}

/// The plain text of a page.
pub fn plain(page: &PdfPage<'_>) -> String {
    let Ok(text) = page.text() else {
        return String::new();
    };
    let mut out = String::new();
    let characters = text.chars();
    read(
        characters.iter().map(|c| c.unicode_char().unwrap_or('\0')),
        |_, c| out.push(c),
    );
    out
}

/// The text of a page with the place of every visible character.
pub fn placed(page: &PdfPage<'_>) -> PageText {
    let Ok(text) = page.text() else {
        return PageText::default();
    };
    let place = Placement::of(page);
    let mut areas = Vec::new();
    let mut values = Vec::new();
    for c in text.chars().iter() {
        let value = c.unicode_char().unwrap_or('\0');
        values.push(value);
        areas.push(if value.is_whitespace() {
            None
        } else {
            c.loose_bounds()
                .ok()
                .map(|bounds| place.area(&bounds))
                .filter(|a| a.width > 0.0 && a.height > 0.0)
        });
    }
    let mut out = PageText::default();
    read(values.into_iter(), |index, c| {
        if let Some(area) = areas[index]
            && let Ok(offset) = u32::try_from(out.text.len())
        {
            out.places.push((offset, area));
        }
        out.text.push(c);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text with characters 10 points wide and 12 high, lines 20 apart.
    fn page(text: &str) -> PageText {
        let (mut x, mut y) = (0.0, 0.0);
        let mut page = PageText {
            text: text.into(),
            ..PageText::default()
        };
        for (i, c) in text.char_indices() {
            if c == '\n' {
                (x, y) = (0.0, y + 20.0);
                continue;
            }
            if c != ' ' {
                let area = Area {
                    x,
                    y,
                    width: 10.0,
                    height: 12.0,
                };
                page.places.push((u32::try_from(i).unwrap(), area));
            }
            x += 10.0;
        }
        page
    }

    #[test]
    fn points_find_the_nearest_character() {
        let p = page("añb cd\nefg");
        assert_eq!(p.position_at(1.0, 5.0), 0);
        assert_eq!(p.position_at(12.0, 5.0), 1);
        assert_eq!(p.position_at(18.0, 5.0), 3, "after the two bytes of ñ");
        // Right of a line stays on the line; below the text is its last line.
        assert_eq!(p.position_at(500.0, 5.0), "añb cd".len());
        assert_eq!(p.position_at(500.0, 900.0), p.text.len());
        assert_eq!(PageText::default().position_at(1.0, 1.0), 0);
    }

    #[test]
    fn areas_join_words_but_not_lines_or_columns() {
        let p = page("ab cd\nef");
        let all = p.areas(0, p.text.len());
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].x, all[0].width), (0.0, 50.0));
        assert_eq!(p.areas(1, 4).len(), 1);
        assert!(p.areas(3, 3).is_empty());
        let mut columns = page("ab");
        columns.places[1].1.x = 300.0;
        assert_eq!(columns.areas(0, 2).len(), 2);
    }

    #[test]
    fn split_words_are_joined() {
        let mut out = String::new();
        read("one exam\u{2}\r\nple\r\nnext".chars(), |_, c| out.push(c));
        assert_eq!(out, "one exam\u{ad}ple\nnext");
    }
}
