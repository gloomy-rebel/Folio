//! Highlights, underlines, notes and bookmarks.

use time::OffsetDateTime;
use uuid::Uuid;

/// Stable identifier of an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnnotationId(pub Uuid);

impl AnnotationId {
    /// A new random id.
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for AnnotationId {
    fn default() -> Self {
        Self::new()
    }
}

/// What an annotation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// Text on a coloured background.
    Highlight,
    /// Underlined text.
    Underline,
    /// A marked place, without text.
    Bookmark,
}

impl MarkKind {
    /// Name in the database and in exports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Highlight => "highlight",
            Self::Underline => "underline",
            Self::Bookmark => "bookmark",
        }
    }

    /// Reads a name; unknown ones are highlights.
    pub fn parse(name: &str) -> Self {
        match name {
            "underline" => Self::Underline,
            "bookmark" => Self::Bookmark,
            _ => Self::Highlight,
        }
    }
}

/// Highlight colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MarkColor {
    #[default]
    Yellow,
    Green,
    Blue,
    Pink,
    Purple,
}

impl MarkColor {
    /// Every colour, in the order they are offered.
    pub const ALL: [Self; 5] = [
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Pink,
        Self::Purple,
    ];

    /// Name in the database and in exports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Pink => "pink",
            Self::Purple => "purple",
        }
    }

    /// Reads a name; unknown ones are yellow.
    pub fn parse(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.as_str() == name)
            .unwrap_or_default()
    }
}

/// A marked passage or place in a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub id: AnnotationId,
    pub kind: MarkKind,
    pub color: MarkColor,
    /// Start position (an opaque locator).
    pub start: String,
    /// End position.
    pub end: String,
    /// The marked text, for showing and exporting.
    pub text: String,
    /// The marked text without spaces and list markers, to find the passage again
    /// should its position ever change.
    pub anchor: String,
    /// The reader's note; empty without one.
    pub note: String,
    pub created_at: OffsetDateTime,
}
