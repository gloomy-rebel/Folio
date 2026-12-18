//! # folio-aqua
//!
//! A macOS-style ("Aqua") widget kit and theme for [iced], used by Folio to
//! look the same on macOS, Windows and Linux.
//!
//! - [`tokens`] — semantic colours, metrics and type scale for light and dark.
//! - [`theme`] — iced [`Theme`](iced::Theme) construction and token lookup.
//! - [`icon`] — tintable line icons.
//! - [`controls`] — push buttons, toolbar buttons, search field, segmented control.
//! - [`layout`] — sidebar, toolbar, separators, empty states.
//! - [`book`] — book covers and library tiles.
//! - [`overlay`] — modal sheets, pull-down menus, toasts and drop targets.
//! - [`window`] — traffic lights and resize edges for self-drawn window chrome.

pub mod book;
pub mod controls;
pub mod icon;
pub mod image_view;
pub mod layout;
pub mod overlay;
pub mod theme;
pub mod tokens;
pub mod window;

pub use icon::Icon;
