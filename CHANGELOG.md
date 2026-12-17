# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-17

### Added

- **formats:** EPUB 2 and 3 metadata (title, authors with roles, language, identifier, publisher)
- **formats:** cover extraction for EPUB 3, EPUB 2 and heuristic covers
- **formats:** audiobook metadata and cover art from M4B, MP3, FLAC, Ogg and Opus tags
- **formats:** JPEG cover thumbnails
- **core:** SQLite library with schema migrations and FTS5 title/author search
- **core:** filters for want to read, finished, kind, unread and collections; sort by recent, title or author
- **core:** collections with create, rename, delete and membership
- **core:** importer with duplicate detection (BLAKE3), copying into the library folder or referencing in place
- **core:** persisted settings (copy to library, auto-import folder, sort, view)
- **aqua:** cover images, list rows, pull-down menus, modal sheets, toasts and a drop target
- **aqua:** text field, switch, checkbox and destructive button
- **app:** add books by dialog, folder, drag and drop, or an auto-import folder
- **app:** grid and list views, sorting, search, Home with recently added
- **app:** Get Info sheet with Want to Read, Finished, collections and removal
- **app:** collections in the sidebar and a Settings sheet
- **app:** `FOLIO_DATA_DIR` to keep all data in one folder

### Fixed

- **core:** importing a folder whose own name starts with a dot no longer skips it

## [0.1.0] - 2026-12-17

### Added

- **aqua:** macOS-style design tokens for light and dark appearance
- **aqua:** iced theme built from the tokens, platform UI fonts
- **aqua:** tintable line icon set
- **aqua:** toolbar, push and accent buttons, search field and segmented control
- **aqua:** sidebar, toolbar, separator and empty-state layouts
- **aqua:** placeholder book covers and library grid tiles
- **aqua:** traffic-light buttons and resize edges for self-drawn window chrome
- **app:** main window with sidebar sections, unified toolbar and empty states
- **app:** follows the system light/dark appearance
- **app:** native title bar with translucent sidebar on macOS, custom chrome on Windows and Linux
- **app:** keyboard shortcuts for search (⌘/Ctrl F) and sections (⌘/Ctrl 0–7)

### Documentation

- Project plan, README, MIT license and logo
