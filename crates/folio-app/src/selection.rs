//! The text selection of a reader window, and the drag that makes it.

use folio_layout::widget::Press;
use folio_layout::{Book, Link, Locator};
use iced::Point;

/// Pointer travel that turns a click into a drag.
const DRAG_DISTANCE: f32 = 3.0;

/// What a drag selects: characters, or whole words or paragraphs after a double
/// or triple click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Character,
    Word,
    Paragraph,
}

impl Unit {
    fn range(self, book: &Book, at: Locator) -> (Locator, Locator) {
        match self {
            Self::Character => (at, at),
            Self::Word => book.word_range(at),
            Self::Paragraph => book.block_range(at),
        }
    }
}

/// Selected text: where it was started and where it was dragged to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    anchor: (Locator, Locator),
    focus: (Locator, Locator),
}

impl Selection {
    /// A selection from `start` to `end`.
    pub fn new(start: Locator, end: Locator) -> Self {
        Self {
            anchor: (start, end),
            focus: (start, end),
        }
    }

    /// Start and end of the selected text, or `None` when nothing is selected.
    /// A plain click leaves such an empty selection, for Shift-click to extend.
    pub fn range(&self) -> Option<(Locator, Locator)> {
        let start = self.anchor.0.min(self.focus.0);
        let end = self.anchor.1.max(self.focus.1);
        (start < end).then_some((start, end))
    }

    /// Whether `at` is inside the selected text.
    pub fn contains(&self, at: Locator) -> bool {
        self.range().is_some_and(|(s, e)| s <= at && at <= e)
    }
}

/// What a click, as opposed to a drag, does.
#[derive(Debug, Clone, PartialEq)]
pub enum Click {
    Follow(Link),
    ZoomImage(Locator),
}

/// A press on a page that has not been released yet.
#[derive(Debug, Clone)]
pub struct Drag {
    unit: Unit,
    click: Option<Click>,
    /// The pointer when pressed, in window coordinates.
    from: Point,
    /// The pointer now, in window coordinates.
    pub pointer: Point,
    /// Whether the pointer has moved far enough to select.
    pub moved: bool,
    /// Where the pressed page was.
    pub press: Press,
    /// Whether the view is scrolling because the pointer is past its edge.
    pub scrolling: bool,
}

impl Drag {
    /// Starts a drag at `press`, with the pointer at `from` in the window, and
    /// returns it with the selection it begins.
    pub fn start(
        press: Press,
        from: Point,
        book: &Book,
        previous: Option<Selection>,
    ) -> (Self, Selection) {
        let unit = match press.clicks {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Paragraph,
        };
        let range = unit.range(book, press.at);
        let anchor = match previous {
            Some(previous) if press.extend => previous.anchor,
            _ => range,
        };
        let click = if press.clicks > 1 || press.extend {
            None
        } else if let Some(link) = press.link.clone() {
            Some(Click::Follow(link))
        } else {
            press.image.then_some(Click::ZoomImage(press.at))
        };
        let drag = Self {
            unit,
            click,
            from,
            pointer: from,
            moved: false,
            press,
            scrolling: false,
        };
        (
            drag,
            Selection {
                anchor,
                focus: range,
            },
        )
    }

    /// Moves the pointer. Small movements still count as a click.
    pub fn move_to(&mut self, pointer: Point) {
        self.pointer = pointer;
        self.moved |= self.from.distance(pointer) >= DRAG_DISTANCE;
    }

    /// Extends `selection` to the text at `at`.
    pub fn extend(&self, selection: &mut Selection, book: &Book, at: Locator) {
        selection.focus = self.unit.range(book, at);
    }

    /// Whether this is a plain click so far: not a drag, double click or Shift-click.
    pub fn is_click(&self) -> bool {
        !self.moved && self.press.clicks == 1 && !self.press.extend
    }

    /// What to do on release, if it was a click.
    pub fn click(self) -> Option<Click> {
        self.click.filter(|_| !self.moved)
    }
}
