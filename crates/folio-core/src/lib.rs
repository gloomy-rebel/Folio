//! # folio-core
//!
//! Folio's headless core: the library database, importing, and settings.

#![forbid(unsafe_code)]

pub mod db;
pub mod import;
pub mod model;
pub mod paths;
pub mod settings;

pub use db::{DbError, Library};
pub use model::{Book, BookId, Collection, CollectionId, Filter, Kind, Sort};
pub use paths::AppPaths;
pub use settings::{LibraryView, ReaderSettings, ReaderTheme, ReadingMode, Settings};
