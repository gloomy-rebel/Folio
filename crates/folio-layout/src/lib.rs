//! The Folio layout engine: chapter XHTML and CSS to styled, paginated text.
//!
//! - [`dom`] parses chapters into a document tree.
//! - [`css`] parses stylesheets and matches selectors.
//! - [`content`] turns the tree into styled blocks.
//! - [`book`] loads a whole EPUB: chapters, images and contents.
//! - [`layout`] measures blocks with iced's text engine and splits them into pages.
//! - [`widget`] draws pages.

pub mod book;
pub mod content;
pub mod css;
pub mod dom;
pub mod layout;
pub mod search;
pub mod selection;
pub mod sentences;
pub mod widget;

pub use book::{Book, Chapter, Contents, Locator};
pub use content::Link;
pub use layout::{ChapterLayout, Page, Typography, layout};
