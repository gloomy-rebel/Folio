//! The sidebar destinations of the main window.

use folio_aqua::Icon;

/// A sidebar destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    /// Continue reading, goals, recently added.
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
    /// Items that have never been opened.
    Unread,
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
    pub const LIBRARY: [Section; 7] = [
        Section::All,
        Section::WantToRead,
        Section::Finished,
        Section::Books,
        Section::Audiobooks,
        Section::Pdfs,
        Section::Unread,
    ];

    /// Name shown in the sidebar and the toolbar title.
    pub const fn title(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::All => "All",
            Section::WantToRead => "Want to Read",
            Section::Finished => "Finished",
            Section::Books => "Books",
            Section::Audiobooks => "Audiobooks",
            Section::Pdfs => "PDFs",
            Section::Unread => "Unread",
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
            Section::Unread => Icon::OpenBook,
        }
    }

    /// Whether the section shows library items (and therefore view controls).
    pub const fn is_library(self) -> bool {
        !matches!(self, Section::Home)
    }

    /// Empty-state copy for the section.
    pub const fn empty(self) -> EmptyCopy {
        let (title, message) = match self {
            Section::Home => (
                "Nothing to Continue Yet",
                "Books you start reading show up here, so you can pick up right where you left off.",
            ),
            Section::All => (
                "Your Library Is Empty",
                "EPUB books, PDFs and audiobooks you add to Folio will appear here.",
            ),
            Section::WantToRead => (
                "Nothing on Your List",
                "Mark books as Want to Read to keep track of what's next.",
            ),
            Section::Finished => (
                "No Finished Books",
                "Books you finish reading or listening to are collected here.",
            ),
            Section::Books => ("No Books", "EPUB books in your library will appear here."),
            Section::Audiobooks => (
                "No Audiobooks",
                "M4B, MP3, FLAC and Ogg audiobooks in your library will appear here.",
            ),
            Section::Pdfs => ("No PDFs", "PDF documents in your library will appear here."),
            Section::Unread => (
                "Nothing Unread",
                "Books and audiobooks you haven't opened yet will appear here.",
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
        for s in Section::LIBRARY.into_iter().chain([Section::Home]) {
            let copy = s.empty();
            assert!(!copy.title.is_empty() && !copy.message.is_empty());
        }
    }
}
