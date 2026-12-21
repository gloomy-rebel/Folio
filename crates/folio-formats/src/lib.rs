//! # folio-formats
//!
//! Readers for the document formats Folio supports: EPUB, PDF, audiobooks, comic
//! archives and plain text, with their library metadata and covers.

#![forbid(unsafe_code)]

pub mod audio;
pub mod comic;
pub mod cover;
pub mod epub;
pub mod mp4;
pub mod pdf;
pub mod stardict;
pub mod text;
pub mod xml;

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Errors produced while reading a document.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file could not be read.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The ZIP container is damaged.
    #[error("damaged archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// An XML document is malformed.
    #[error("malformed XML: {0}")]
    Xml(String),
    /// The dictionary cannot be read.
    #[error("invalid dictionary: {0}")]
    InvalidDictionary(String),
    /// The comic archive cannot be read.
    #[error("invalid comic: {0}")]
    InvalidComic(String),
    /// The EPUB structure is invalid.
    #[error("invalid EPUB: {0}")]
    InvalidEpub(String),
    /// Audio tags could not be read.
    #[error("unreadable audio file: {0}")]
    Audio(String),
    /// The PDF could not be opened.
    #[error(transparent)]
    Pdf(#[from] pdf::OpenError),
    /// A cover image could not be decoded or encoded.
    #[error("unreadable image: {0}")]
    Image(#[from] image::ImageError),
    /// The file type is not supported.
    #[error("unsupported file type")]
    Unsupported,
}

/// The kind of a library item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// EPUB e-book.
    Epub,
    /// PDF document.
    Pdf,
    /// Audiobook.
    Audiobook,
    /// Comic book archive.
    Comic,
    /// Plain text.
    Text,
}

impl Kind {
    /// Detects the kind from a file extension (case-insensitive).
    pub fn from_path(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "epub" => Some(Kind::Epub),
            "pdf" => Some(Kind::Pdf),
            "m4b" | "m4a" | "mp3" | "flac" | "ogg" | "oga" | "opus" => Some(Kind::Audiobook),
            "cbz" => Some(Kind::Comic),
            "txt" => Some(Kind::Text),
            _ => None,
        }
    }

    /// Stable identifier used for storage.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Epub => "epub",
            Kind::Pdf => "pdf",
            Kind::Audiobook => "audiobook",
            Kind::Comic => "comic",
            Kind::Text => "text",
        }
    }

    /// Parses [`Kind::as_str`] output.
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "epub" => Some(Kind::Epub),
            "pdf" => Some(Kind::Pdf),
            "audiobook" => Some(Kind::Audiobook),
            "comic" => Some(Kind::Comic),
            "text" => Some(Kind::Text),
            _ => None,
        }
    }
}

/// Library-level metadata of a document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// Title, if the document declares one.
    pub title: Option<String>,
    /// Authors in declared order.
    pub authors: Vec<String>,
    /// Language tag, e.g. `en`.
    pub language: Option<String>,
    /// Unique identifier (ISBN, UUID, …).
    pub identifier: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Raw cover image bytes in their original format.
    pub cover: Option<Vec<u8>>,
}

/// Reads the metadata of any supported file.
///
/// A PDF that is locked, damaged or cannot be read because PDFium is missing is an
/// error; callers fall back to the file name.
pub fn read_metadata(path: &Path) -> Result<Metadata, Error> {
    match Kind::from_path(path).ok_or(Error::Unsupported)? {
        Kind::Epub => epub::read_metadata(BufReader::new(File::open(path)?)),
        Kind::Audiobook => audio::read_metadata(path),
        Kind::Pdf => pdf::read_metadata(path),
        Kind::Comic => comic::read_metadata(path),
        Kind::Text => text::read_metadata(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_kinds_by_extension() {
        assert_eq!(Kind::from_path(Path::new("a/B.EPUB")), Some(Kind::Epub));
        assert_eq!(Kind::from_path(Path::new("x.pdf")), Some(Kind::Pdf));
        assert_eq!(Kind::from_path(Path::new("x.m4b")), Some(Kind::Audiobook));
        assert_eq!(Kind::from_path(Path::new("x.TXT")), Some(Kind::Text));
        assert_eq!(Kind::from_path(Path::new("x.cbz")), Some(Kind::Comic));
        assert_eq!(Kind::from_path(Path::new("x.cbr")), None);
        assert_eq!(Kind::from_path(Path::new("noext")), None);
    }

    #[test]
    fn kind_round_trips() {
        for k in [
            Kind::Epub,
            Kind::Pdf,
            Kind::Audiobook,
            Kind::Comic,
            Kind::Text,
        ] {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
        }
    }
}
