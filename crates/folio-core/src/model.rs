//! Library domain types.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub use folio_formats::Kind;

/// Stable identifier of a library item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BookId(pub Uuid);

impl BookId {
    /// A new random id.
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for BookId {
    fn default() -> Self {
        Self::new()
    }
}

/// Stable identifier of a collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CollectionId(pub Uuid);

impl CollectionId {
    /// A new random id.
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for CollectionId {
    fn default() -> Self {
        Self::new()
    }
}

/// A library item: e-book, PDF or audiobook.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub id: BookId,
    /// BLAKE3 hash of the file contents, used to detect duplicates.
    pub hash: String,
    pub kind: Kind,
    pub title: String,
    pub authors: Vec<String>,
    pub language: Option<String>,
    pub identifier: Option<String>,
    pub publisher: Option<String>,
    /// Location of the file (inside the managed library folder or referenced in place).
    pub path: PathBuf,
    /// Whether Folio owns `path` (copied into the library folder).
    pub managed: bool,
    /// Cover thumbnail, if one was extracted.
    pub cover: Option<PathBuf>,
    pub added_at: OffsetDateTime,
    pub last_opened_at: Option<OffsetDateTime>,
    pub finished_at: Option<OffsetDateTime>,
    pub want_to_read: bool,
    /// Reading progress in `0.0..=1.0`, `None` if never opened.
    pub progress: Option<f32>,
    /// Where the reader left off (a format-specific locator).
    pub location: Option<String>,
}

impl Book {
    /// Authors joined for display ("A, B & C").
    pub fn author_line(&self) -> String {
        match self.authors.as_slice() {
            [] => String::from("Unknown Author"),
            [one] => one.clone(),
            [init @ .., last] => format!("{} & {last}", init.join(", ")),
        }
    }

    /// Whether the book has been marked finished.
    pub fn is_finished(&self) -> bool {
        self.finished_at.is_some()
    }
}

/// The files and chapters of an audiobook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audio {
    /// The files, in the order they play.
    pub tracks: Vec<AudioTrack>,
    /// The chapters, in order; the first one starts at the beginning.
    pub chapters: Vec<AudioChapter>,
}

impl Audio {
    /// How long the whole book plays.
    pub fn duration(&self) -> Duration {
        self.tracks.iter().map(|t| t.duration).sum()
    }

    /// The chapter playing at a time.
    pub fn chapter_at(&self, at: Duration) -> usize {
        self.chapters
            .partition_point(|c| c.start <= at)
            .saturating_sub(1)
    }

    /// When a chapter ends: where the next one starts, or the book ends.
    pub fn chapter_end(&self, chapter: usize) -> Duration {
        self.chapters
            .get(chapter + 1)
            .map_or_else(|| self.duration(), |next| next.start)
    }
}

/// One file of an audiobook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrack {
    /// Where it is.
    pub path: PathBuf,
    /// BLAKE3 hash of its contents.
    pub hash: String,
    /// How long it plays.
    pub duration: Duration,
}

/// A chapter of an audiobook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioChapter {
    /// Its title.
    pub title: String,
    /// When it starts in the whole book.
    pub start: Duration,
}

/// A user-defined collection of books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
    pub created_at: OffsetDateTime,
}

/// Which items a library query returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    WantToRead,
    Finished,
    Books,
    Audiobooks,
    Pdfs,
    Comics,
    /// Never opened and not finished.
    Unread,
    Collection(CollectionId),
}

/// Library sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Most recently opened or added first.
    #[default]
    Recent,
    /// By title, ignoring leading articles.
    Title,
    /// By the first author's last name.
    Author,
}

impl Sort {
    /// All sort orders, in menu order.
    pub const ALL: [Sort; 3] = [Sort::Recent, Sort::Title, Sort::Author];

    /// Menu label.
    pub const fn label(self) -> &'static str {
        match self {
            Sort::Recent => "Recent",
            Sort::Title => "Title",
            Sort::Author => "Author",
        }
    }
}

/// Sort key for a title: lowercase, without a leading English article.
pub fn sort_title(title: &str) -> String {
    let lower = title.trim().to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = lower.strip_prefix(article)
            && !rest.trim().is_empty()
        {
            return rest.trim_start().to_owned();
        }
    }
    lower
}

/// Sort key for authors: "last, first" of the first author, lowercase.
pub fn sort_author(authors: &[String]) -> String {
    let Some(first) = authors.first() else {
        return String::new();
    };
    let first = first.trim();
    if first.contains(',') {
        return first.to_lowercase();
    }
    match first.rsplit_once(' ') {
        Some((given, family)) => format!("{family}, {given}").to_lowercase(),
        None => first.to_lowercase(),
    }
}

/// A readable title from a file name: `pride_and-prejudice.epub` → `pride and prejudice`.
pub fn title_from_file_name(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().replace(['_', '-'], " "))
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("Untitled"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_title_drops_articles() {
        assert_eq!(sort_title("The Hobbit"), "hobbit");
        assert_eq!(sort_title("A Tale of Two Cities"), "tale of two cities");
        assert_eq!(sort_title("An"), "an");
        assert_eq!(sort_title("Theodore"), "theodore");
    }

    #[test]
    fn sort_author_uses_family_name() {
        assert_eq!(sort_author(&["Jane Austen".into()]), "austen, jane");
        assert_eq!(sort_author(&["Austen, Jane".into()]), "austen, jane");
        assert_eq!(sort_author(&["Homer".into()]), "homer");
        assert_eq!(sort_author(&[]), "");
    }

    #[test]
    fn titles_from_file_names() {
        assert_eq!(
            title_from_file_name(std::path::Path::new("/x/moby_dick-v2.pdf")),
            "moby dick v2"
        );
        assert_eq!(title_from_file_name(std::path::Path::new("/")), "Untitled");
    }
}
