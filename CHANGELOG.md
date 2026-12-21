# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.10.0] - 2026-12-21

### Added

- **app:** Read Aloud (⌘⇧R) for books, text files and PDFs with the system's voices; the spoken sentence is highlighted and the pages follow, with controls to pause, skip sentences and change the speed
- **app:** choose the voice for each language and the speed under **Aa**; listening counts towards reading goals
- **app:** Look Up shows a word in your own dictionaries, from the context menu or the selection bar, with a button to search the web instead
- **app:** add, order and remove StarDict dictionaries in Settings
- **app:** comic reader with single and two pages, zoom, thumbnails, bookmarks and right-to-left reading, remembered for each comic
- **app:** Comics section in the library (⌘7; Unread moved to ⌘8)
- **core:** import CBZ comics and plain-text files, also from the watched folder
- **formats:** CBZ comics with `ComicInfo.xml` details, and StarDict dictionaries
- **formats:** plain-text books with encoding detection and chapters; the Project Gutenberg licence moves to the back
- **layout:** find sentences in a book

### Changed

- **app:** building on Linux needs `libspeechd-dev` and `libclang-dev`

### Fixed

- **app:** the Settings sheet and the **Aa** panel scroll in low windows instead of being cut off
- **app:** the selection bar closes when the window is resized, as the text below it moves

### Notes

- Folio comes without a dictionary; Look Up needs one added in Settings
- Read Aloud on Linux needs Speech Dispatcher with a voice installed

## [0.9.0] - 2026-12-18

### Added

- **app:** audiobook player with cover, chapters, a slider per chapter, skipping by 15 or 30 seconds and volume
- **app:** playback speed from 0.5× to 3× at natural pitch, remembered for each book
- **app:** sleep timer, in minutes or until the end of the chapter, with a gentle fade-out
- **app:** bookmarks with notes in audiobooks, exported as Markdown or JSON
- **app:** mini-player in the library; closing the player window keeps the book playing
- **app:** media keys and the system's Now Playing controls
- **app:** listening counts towards reading goals and streaks, and reaching the end marks a book as finished
- **audio:** new playback engine for M4B, M4A, MP3, FLAC, Ogg Vorbis and, with the `opus` feature, Opus
- **core:** a folder of audio files is added as one audiobook with a chapter per file
- **formats:** chapters in M4B, MP3 and Ogg files

### Changed

- **xtask:** `cargo xtask bundle` needs CMake, as Folio.app includes Opus
- **core:** the library database is upgraded; a backup is saved next to it first

### Notes

- HE-AAC files play without their highest frequencies and sound a little duller
- Audiobook files added one by one in earlier versions stay separate books; remove them and add their folder to combine them

## [0.8.0] - 2026-12-18

### Added

- **app:** read PDFs as continuous, single or two pages, fitted to the width or page or at any zoom (⌘+, ⌘−, or ⌘ / Ctrl and scrolling around the pointer); place and zoom are remembered
- **app:** thumbnails of all pages in the side panel, next to the PDF's outline, bookmarks and notes
- **app:** select and copy text, highlights, underlines, notes, bookmarks, search and export in PDFs, like in books; the files are never changed
- **app:** links in PDFs, to other pages and to the web
- **app:** password-protected PDFs ask for their password each time; it is not stored
- **core:** title, author and a cover from the first page for PDFs, also for those already in the library
- **formats:** PDF documents through PDFium, drawn and read in the background
- **xtask:** `cargo xtask pdfium` fetches a fixed, verified build of PDFium; `cargo xtask bundle` puts it into Folio.app

### Changed

- **app:** audiobooks say that they open in Folio 0.9

### Notes

- PDFs need macOS 13 or later; everything else still works on macOS 12

## [0.7.0] - 2026-12-18

### Added

- **app:** highlights in five colours, underlines and notes, from a small bar next to selected text or the right-click menu; click marked text to change or remove it
- **app:** bookmarks (⌘D / Ctrl D) with a ribbon next to the page
- **app:** the side panel lists contents, bookmarks and notes; ⌘Z / Ctrl Z brings back what was removed
- **app:** search in the book (⌘F / Ctrl F) with context, ignoring case, accents and the style of quotes; ⌘G and ⇧⌘G step through the matches
- **app:** export notes as Markdown or JSON, also offered before removing a book
- **app:** Home shows today's reading time against a daily goal, streaks, and books finished this year
- **core:** the library is backed up before its database is upgraded
- **layout:** passages are found again by their text if their position in the book changes

### Changed

- **app:** reaching the end of a book marks it as finished, also in scrolling view; books already read to the end are marked when the library is upgraded
- **app:** a book read to the end and then marked unread no longer shows as finished on its cover

### Fixed

- **app:** stopping in the gap after a section in continuous scrolling saved the start of that section as the reading position

## [0.6.0] - 2026-12-18

### Added

- **app:** select text by dragging, double-clicking a word, triple-clicking a paragraph or Shift-clicking, across the pages of a spread and, in scrolling view, across sections; dragging past the edge scrolls
- **app:** copy with ⌘C / Ctrl C or the right-click menu; ⌘A / Ctrl A selects the section. Copied text keeps paragraphs, list markers and code indentation
- **app:** click an image to enlarge it; scroll, + and −, or double-click to zoom up to 8×, drag to move
- **aqua:** image viewer with zoom around the pointer
- **layout:** text positions from points, highlight rectangles and clean text for any range

### Changed

- **app:** links open when the mouse is released rather than pressed, so their text can be selected
- **app:** images inside links follow the link when clicked
- **docs:** the roadmap's later milestones move up one minor version: Annotations & Home is now 0.7.0, and the release candidate 0.12.0

## [0.5.0] - 2026-12-17

### Added

- **app:** Fit Window Width: an option in the Aa panel, off by default, that lets the text column fill the window instead of stopping at a comfortable reading width, in paged, two-page and scrolling views. Very wide windows keep two pages at larger text sizes
- **core:** the `fit_width` reader setting

### Changed

- **docs:** the roadmap's later milestones move up one minor version again: Annotations & Home is now 0.6.0, and the release candidate 0.11.0

## [0.4.0] - 2026-12-17

### Added

- **app:** Continuous Scrolling: in scrolling view the whole book scrolls as one, from cover to last page, without stopping at sections. An option in the Aa panel, on by default; turn it off to read one section at a time
- **app:** scrolling keys: Space, Shift-Space, Page Down and Page Up scroll by a screen, ↓ and ↑ scroll a little, → and ← jump between sections
- **core:** the `continuous` reader setting

### Changed

- **docs:** the roadmap's later milestones move up one minor version: Annotations & Home is now 0.5.0, and the release candidate 0.10.0

## [0.3.2] - 2026-12-17

### Fixed

- **app:** opening the Appearance or Contents panel in scrolling view no longer jumps back to the start of the chapter and loses your place; library menus, sheets and notifications no longer reset its scroll position
- **app:** library covers keep their own proportions instead of being cropped to the tile
- **app:** two-page spreads pair pages across sections, so short sections and chapter title pages no longer leave the right page blank; the footer names both pages
- **app:** large text shows one page instead of a spread of very short lines
- **app:** the last page counts as 100% read
- **app:** web and email links open in the system's browser or mail app; other link types are no longer shown as clickable
- **layout:** list bullets and numbers hang in the margin, so wrapped lines align with the text, including bullets made with a negative `text-indent`
- **layout:** headings written as styled `div`s (as Kindle Create does) stay with the text after them
- **layout:** a heading is no longer left at the bottom of a page when the first line of its paragraph moves to the next page
- **layout:** publisher backgrounds, such as grey boxes around code listings, are drawn as one box in a tint that suits each reading theme

## [0.3.1] - 2026-12-17

### Added

- **build:** `cargo xtask bundle` builds `Folio.app` for macOS: icon drawn from the logo at every size, `Info.plist`, optional universal binary (`--universal`) and signing (`--sign`, ad-hoc by default)
- **ci:** the macOS job builds, verifies and uploads `Folio.app`

## [0.3.0] - 2026-12-17

### Added

- **layout:** new `folio-layout` crate: chapter DOM (XML with an HTML fallback), a CSS subset with selector matching and specificity, and styled blocks
- **layout:** pagination on iced's text engine with line-exact page breaks, headings kept with their text, and widow and orphan control
- **layout:** page widget with clickable internal links (footnotes, cross-references)
- **layout:** stable reading locators and book-wide progress
- **layout:** `inspect` example that prints how a book is parsed and paginated
- **formats:** reading order, EPUB 3 navigation and EPUB 2 NCX tables of contents
- **core:** saved reading position, last-opened time and "continue reading" query (schema v2)
- **core:** reader settings: theme, font, size, line spacing, justification, scrolling, two pages
- **aqua:** popovers and chevron icons
- **app:** reader windows, one per book, reopening where you left off
- **app:** paged and scrolling views, two-page spreads on wide windows, progress slider with chapter preview
- **app:** themes (Auto, White, Paper, Sepia, Gray, Night), installed reading fonts, text size and line spacing
- **app:** table of contents, keyboard page turning, full screen
- **app:** Continue Reading on Home; clicking a book opens it, right-click shows Get Info

### Changed

- **app:** the app now runs several windows; the library can be reopened from a reader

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
