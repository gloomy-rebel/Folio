//! # folio-core
//!
//! Folio's headless core: the library database, importing, and settings.

#![forbid(unsafe_code)]

pub mod annotations;
pub mod audiobook;
pub mod db;
pub mod dictionaries;
pub mod export;
pub mod import;
pub mod model;
pub mod paths;
pub mod settings;

pub use annotations::{Annotation, AnnotationId, MarkColor, MarkKind};
pub use db::{DbError, Library, ReadingStats};
pub use model::{
    Audio, AudioChapter, AudioTrack, Book, BookId, Collection, CollectionId, Filter, Kind, Sort,
};
pub use paths::AppPaths;
pub use settings::{
    AudioSettings, Goals, LibraryView, LookUpSettings, PdfLayout, ReaderSettings, ReaderTheme,
    ReadingMode, Settings, SpeechSettings,
};
