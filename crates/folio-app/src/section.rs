//! The sidebar destinations of the main window.

use folio_aqua::Icon;
use folio_core::{CollectionId, Filter};

/// A sidebar destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    /// Recently added and, later, continue reading and goals.
    Home,
    /// Every item in the library.
    #[default]
    All,
    /// Books marked "Want to Read".
    WantToRead,
    /// Books marked finished.
    Finished,
    /// E-books only.
    Books,
    /// Audiobooks only.
    Audiobooks,
    /// PDF documents only.
    Pdfs,
    /// Comic book archives only.
    Comics,
    /// Items that have never been opened.
    Unread,
    /// A user collection.
    Collection(CollectionId),
}

/// Copy shown when a section has no items.
#[derive(Debug, Clone, Copy)]
pub struct EmptyCopy {
    pub icon: Icon,
    pub title: &'static str,
    pub message: &'static str,
}

impl Section {
    /// The library sections, in sidebar order.
    pub const LIBRARY: [Section; 8] = [
        Section::All,
        Section::WantToRead,
        Section::Finished,
        Section::Books,
        Section::Audiobooks,
        Section::Pdfs,
        Section::Comics,
        Section::Unread,
    ];

    /// Name shown in the sidebar and the toolbar title (collections use their own name).
    pub const fn title(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::All => "All",
            Section::WantToRead => "Want to Read",
            Section::Finished => "Finished",
            Section::Books => "Books",
            Section::Audiobooks => "Audiobooks",
            Section::Pdfs => "PDFs",
            Section::Comics => "Comics",
            Section::Unread => "Unread",
            Section::Collection(_) => "Collection",
        }
    }

    /// Sidebar icon.
    pub const fn icon(self) -> Icon {
        match self {
            Section::Home => Icon::Home,
            Section::All => Icon::Library,
            Section::WantToRead => Icon::Bookmark,
            Section::Finished => Icon::Finished,
            Section::Books => Icon::Book,
            Section::Audiobooks => Icon::Headphones,
            Section::Pdfs => Icon::Document,
            Section::Comics => Icon::Comic,
            Section::Unread => Icon::OpenBook,
            Section::Collection(_) => Icon::List,
        }
    }

    /// The library query behind the section.
    pub const fn filter(self) -> Filter {
        match self {
            Section::Home | Section::All => Filter::All,
            Section::WantToRead => Filter::WantToRead,
            Section::Finished => Filter::Finished,
            Section::Books => Filter::Books,
            Section::Audiobooks => Filter::Audiobooks,
            Section::Pdfs => Filter::Pdfs,
            Section::Comics => Filter::Comics,
            Section::Unread => Filter::Unread,
            Section::Collection(id) => Filter::Collection(id),
        }
    }

    /// Whether the section shows library items with view and sort controls.
    pub const fn is_library(self) -> bool {
        !matches!(self, Section::Home)
    }

    /// Empty-state copy for the section.
    pub const fn empty(self) -> EmptyCopy {
        let (title, message) = match self {
            Section::Home => (
                "Welcome to Folio",
                "Add books, PDFs, audiobooks, comics and text files with the + button or by dropping files on this window.",
            ),
            Section::All => (
                "Your Library Is Empty",
                "Add books, PDFs, audiobooks, comics and text files with the + button or by dropping files on this window.",
            ),
            Section::WantToRead => (
                "Nothing on Your List",
                "Mark books as Want to Read to keep track of what's next.",
            ),
            Section::Finished => (
                "No Finished Books",
                "Books you finish reading or listening to are collected here.",
            ),
            Section::Books => (
                "No Books",
                "EPUB books and text files in your library will appear here.",
            ),
            Section::Audiobooks => (
                "No Audiobooks",
                "M4B, MP3, FLAC, Ogg and Opus audiobooks in your library will appear here.",
            ),
            Section::Pdfs => ("No PDFs", "PDF documents in your library will appear here."),
            Section::Comics => ("No Comics", "CBZ comics in your library will appear here."),
            Section::Unread => (
                "Nothing Unread",
                "Books and audiobooks you haven't opened yet will appear here.",
            ),
            Section::Collection(_) => (
                "This Collection Is Empty",
                "Right-click a book and tick this collection to add it here.",
            ),
        };
        EmptyCopy {
            icon: self.icon(),
            title,
            message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_sections_exclude_home() {
        assert!(!Section::LIBRARY.contains(&Section::Home));
        assert!(Section::LIBRARY.iter().all(|s| s.is_library()));
        assert!(!Section::Home.is_library());
    }

    #[test]
    fn every_section_has_copy() {
        let collection = Section::Collection(CollectionId::new());
        for s in Section::LIBRARY
            .into_iter()
            .chain([Section::Home, collection])
        {
            let copy = s.empty();
            assert!(!copy.title.is_empty() && !copy.message.is_empty());
        }
    }

    #[test]
    fn sections_map_to_filters() {
        let id = CollectionId::new();
        assert_eq!(Section::Collection(id).filter(), Filter::Collection(id));
        assert_eq!(Section::Pdfs.filter(), Filter::Pdfs);
        assert_eq!(Section::Home.filter(), Filter::All);
    }
}
