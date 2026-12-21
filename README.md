<div align="center">

<img src="assets/logo.svg" alt="Folio logo" width="160" height="160">

# Folio

**A beautiful, private reader for e-books, PDFs, audiobooks and comics.**
<br>
The calm, familiar feel of macOS Books — on macOS, Windows and Linux. Written in Rust.

[![License: MIT](https://img.shields.io/badge/license-MIT-6E5BFF.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-stable-E8590C.svg?logo=rust)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-4334C9.svg)](#installation)
[![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-FE5196.svg)](https://www.conventionalcommits.org)
[![SemVer](https://img.shields.io/badge/SemVer-2.0.0-1F1863.svg)](https://semver.org)

[Features](#features) · [Screenshots](#screenshots) · [Installation](#installation) · [Usage](#usage) · [Architecture](#architecture) · [Roadmap](#roadmap) · [Contributing](#contributing)

<br>

<img src="docs/screenshots/library-grid.png" alt="Folio's library in grid view: a sidebar with Home, Library sections and collections next to a grid of book covers" width="100%">

</div>

---

> [!NOTE]
> Folio is in **early development**. It has a library and an EPUB reader with paged,
> section-by-section and continuous scrolling views, two-page spreads, themes and typography,
> a PDF viewer, an audiobook player, a comic reader, Read Aloud, dictionary look-up, highlights,
> notes, bookmarks, search and reading goals. On macOS you can [build Folio.app](#build-a-macos-app) yourself. The features below describe the 1.0 target; see the
> [roadmap](#roadmap) for what ships when.

## Why Folio?

- **One look everywhere.** A faithful macOS-style interface — sidebar, unified toolbar,
  traffic-light controls, sheets and popovers — drawn natively on every platform.
- **Native speed.** Pure Rust and GPU rendering. Large libraries open instantly; page turns are smooth.
- **Yours, offline.** No accounts, no telemetry, no store. Your books and notes stay on your machine.
- **Open.** MIT-licensed, with an open SQLite library you can read and back up yourself.

## Features

### 📚 Library
- Import by drag & drop, file dialog or a watched folder
- **All · Want to Read · Finished · Books · Audiobooks · PDFs · Comics · Unread** smart sections
- Custom collections, grid and list views, sorting and instant search
- Automatic covers and metadata, duplicate detection

### 📖 Reading
- EPUB 2 & 3 and plain text with a purpose-built Rust layout engine
- Paginated, scrolling and two-page spread modes
- Six reading themes, curated reading fonts, size, spacing, margins and justification
- Table of contents, progress slider and per-book reading position
- **Read Aloud** with your system's voices: the spoken sentence is highlighted and the pages follow
- **Look Up** words offline in your own StarDict dictionaries

### ✍️ Annotations
- Highlights in five colours, underlines, notes and bookmarks
- Full-text search inside books
- Export notes to Markdown or JSON

### 🎧 Audiobooks & PDFs
- M4B, MP3, FLAC, Ogg and Opus audiobooks with chapters, 0.5× to 3× speed at natural pitch, and a sleep timer that fades out
- A folder of audio files becomes one book; a mini-player, media keys and your place, kept to the second
- PDFs as continuous, single or two pages, sharp at every zoom, with thumbnails, outline and links
- The same highlights, notes, bookmarks and search in PDFs as in books; the files are never changed

### 💬 Comics
- CBZ comics as single or two pages, with wide pages shown whole, zoom and thumbnails
- Right-to-left reading for manga, from the comic's own details or set per comic

### 🏠 Home
- Continue Reading, Recently Added, daily reading goals and streaks

### ⌨️ Desktop-class
- Full keyboard control and menus, multiple reader windows, full screen
- Light & dark appearance, accessibility support, localization-ready

## Screenshots

<sub>Folio 0.3.1 on macOS in dark mode. The sample books are public-domain titles; books without
cover art get a generated one, like <i>The Odyssey</i> below.</sub>

### Library

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Home with a Continue Reading shelf above Recently Added"></td>
    <td width="50%"><img src="docs/screenshots/library-list.png" alt="The library as a list with covers, authors, kind and reading status"></td>
  </tr>
  <tr>
    <td align="center"><b>Home</b> — goals, streaks, and where you left off</td>
    <td align="center"><b>List view</b> — title, author, kind and progress at a glance</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/search.png" alt="Search results for 'the' in the library"></td>
    <td><img src="docs/screenshots/sort-menu.png" alt="The Sort By menu with Recent, Title and Author"></td>
  </tr>
  <tr>
    <td align="center"><b>Instant search</b> across titles and authors</td>
    <td align="center"><b>Sorting</b> by recent, title or author</td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/screenshots/get-info.png" alt="The Get Info sheet with cover, details, Want to Read, Finished and collections"></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><b>Get Info</b> — mark a book Want to Read or Finished, file it in collections, or remove it</td>
  </tr>
</table>

### Reading

<table>
  <tr>
    <td colspan="2"><img src="docs/screenshots/reader-sepia.png" alt="A two-page spread in the Sepia theme opening on Chapter 4"></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><b>Two-page spread</b> with justified text, small caps, first-line indents and a progress slider</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/reader-white.png" alt="The reader in the White theme set in Palatino"></td>
    <td width="50%"><img src="docs/screenshots/reader-night.png" alt="The reader in the Night theme at the start of Chapter 1"></td>
  </tr>
  <tr>
    <td align="center"><b>White</b> theme, set in Palatino</td>
    <td align="center"><b>Night</b> theme for reading in the dark</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/appearance.png" alt="The Appearance panel with themes, text size, fonts, line spacing and layout switches"></td>
    <td><img src="docs/screenshots/contents.png" alt="The table of contents with the current chapter highlighted"></td>
  </tr>
  <tr>
    <td align="center"><b>Appearance</b> — six themes, fonts, size, spacing and layout</td>
    <td align="center"><b>Contents</b> — jump to any chapter</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/reader-paper.png" alt="A two-page spread in the Paper theme"></td>
    <td><img src="docs/screenshots/reader-scroll.png" alt="Scrolling view in the Paper theme"></td>
  </tr>
  <tr>
    <td align="center"><b>Paper</b> theme, paged</td>
    <td align="center"><b>Scrolling view</b> — one continuous column</td>
  </tr>
</table>

### Notes, search and goals

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/notes.png" alt="Highlights in several colours with the Notes panel open"></td>
    <td width="50%"><img src="docs/screenshots/book-search.png" alt="Search results with context next to the matches on the page"></td>
  </tr>
  <tr>
    <td align="center"><b>Notes</b> — highlights, underlines, notes and bookmarks</td>
    <td align="center"><b>Search</b> in the book, ignoring case and accents</td>
  </tr>
</table>

### Read Aloud and Look Up

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/read-aloud.png" alt="A text file being read aloud: the spoken sentence is highlighted, with playback controls at the bottom"></td>
    <td width="50%"><img src="docs/screenshots/look-up.png" alt="A popover with the dictionary entry for walk next to the selected word walked"></td>
  </tr>
  <tr>
    <td align="center"><b>Read Aloud</b> — the sentence is highlighted, the pages follow</td>
    <td align="center"><b>Look Up</b> in your own offline dictionaries</td>
  </tr>
</table>

### Comics

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/comic-spread.png" alt="Two pages of a comic side by side"></td>
    <td width="50%"><img src="docs/screenshots/comic-pages.png" alt="A right-to-left comic with thumbnails of its pages"></td>
  </tr>
  <tr>
    <td align="center"><b>Two pages</b> side by side</td>
    <td align="center"><b>Right to left</b>, with thumbnails of all pages</td>
  </tr>
</table>

### PDFs

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/pdf-pages.png" alt="A PDF with the side panel showing thumbnails of its pages"></td>
    <td width="50%"><img src="docs/screenshots/pdf-spread.png" alt="Two PDF pages side by side with a highlight, a bookmark and the view settings open"></td>
  </tr>
  <tr>
    <td align="center"><b>Thumbnails</b> and outline in the side panel</td>
    <td align="center"><b>Two pages</b> with highlights, bookmarks and zoom</td>
  </tr>
</table>

### Audiobooks

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/player.png" alt="The audiobook player with a large cover, playback controls and the list of chapters"></td>
    <td width="50%"><img src="docs/screenshots/mini-player.png" alt="The library with the mini-player at the bottom"></td>
  </tr>
  <tr>
    <td align="center"><b>Player</b> — chapters, bookmarks, speed and sleep timer</td>
    <td align="center"><b>Mini-player</b> — keeps playing while you browse</td>
  </tr>
</table>

## Supported formats

| Format | Read | Annotate | Notes |
|---|:---:|:---:|---|
| EPUB 2 / 3 | ✅ | ✅ | DRM-free only |
| PDF | ✅ | ✅ | via PDFium, also password-protected; scans without text can be read and bookmarked only |
| M4B / M4A / MP3 / FLAC / Ogg / Opus | ✅ | 🔖 bookmarks with notes | DRM-free only; HE-AAC files play with reduced treble; Opus needs the [`opus` feature](#build-from-source) |
| TXT | ✅ | ✅ | encoding and chapters are detected; Project Gutenberg's licence moves to the back |
| CBZ | ✅ | 🔖 bookmarks | reads `ComicInfo.xml`; CBR and CB7 are not supported |

## Installation

### Pre-built packages

Packages will be published on the Releases page starting with **0.12.0**.
Until then, macOS users can [build Folio.app](#build-a-macos-app) themselves.

| Platform | Package |
|---|---|
| macOS 12+ (Apple Silicon & Intel) | `.dmg` |
| Windows 10/11 (x64, ARM64) | `.msi`, portable `.zip` |
| Linux (x64, ARM64) | AppImage, `.deb`, Flatpak |

### Build from source

Requirements: the latest stable [Rust toolchain](https://rustup.rs).
On Linux, also install the development headers for ALSA, xkbcommon and Speech Dispatcher, and
libclang (e.g. `libasound2-dev libxkbcommon-dev libspeechd-dev libclang-dev` on Debian/Ubuntu).
Read Aloud needs Speech Dispatcher (`speech-dispatcher`) with a voice at run time.

```bash
git clone <repository-url> folio
cd folio
cargo run --release -p folio-app
```

PDFs are drawn by [PDFium](https://pdfium.googlesource.com/pdfium/), which is fetched
separately. Without it, everything but PDFs works:

```bash
cargo xtask pdfium
```

This downloads one fixed build from
[pdfium-binaries](https://github.com/bblanchon/pdfium-binaries), checks it against a known
SHA-256 fingerprint and puts it in `target/pdfium`. To use another copy, set `FOLIO_PDFIUM`
to the path of the library.

Opus audiobooks need [CMake](https://cmake.org) to build and are switched on separately;
Folio.app always includes them:

```bash
cargo run --release -p folio-app --features opus
```

To try Folio without touching your real library, point it at a scratch folder:

```bash
FOLIO_DATA_DIR=/tmp/folio-sandbox cargo run --release -p folio-app
```

### Build a macOS app

To build `Folio.app`, which you can double-click, drag to Applications and keep in the Dock,
install [CMake](https://cmake.org) and run:

```bash
cargo xtask bundle
```

The app is written to `target/bundle/macos/Folio.app`, with PDFium inside. Folio runs on
macOS 12 and later; PDFs need macOS 13, as PDFium does. Options:

| Option | Effect |
|---|---|
| `--universal` | One app for Apple Silicon and Intel (needs `rustup target add aarch64-apple-darwin x86_64-apple-darwin`) |
| `--sign "<identity>"` | Sign with your Developer ID instead of the default ad-hoc signature |

An ad-hoc signed app runs on the Mac that built it. Copied to another Mac, macOS blocks it the
first time; open it from the context menu (**Open**) or allow it under
**System Settings → Privacy & Security**. Notarized `.dmg` releases arrive in 0.12.0.

### Where your data lives

| Platform | Library, books and covers | Settings |
|---|---|---|
| macOS | `~/Library/Application Support/Folio` | same folder |
| Windows | `%APPDATA%\Folio\data` | `%APPDATA%\Folio\config` |
| Linux | `~/.local/share/folio` | `~/.config/folio` |

Notes and reading time are stored in the library database and never leave your computer.
Before a new version changes the database, Folio saves a copy next to it
(`library.backup-….sqlite3`).

## Usage

Add books with the **+** button, by dropping files or folders on the window, or by
choosing an auto-import folder in **Settings** (gear icon, or <kbd>⌘</kbd> <kbd>,</kbd>).
Click or right-click a book for **Get Info**: mark it Want to Read or Finished, add it
to collections, or remove it. Right-click or double-click a collection to rename or delete it.

| Action | macOS | Windows / Linux |
|---|---|---|
| Add to Library | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>A</kbd> | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>A</kbd> |
| Search library | <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>Ctrl</kbd> <kbd>F</kbd> |
| Home / library sections | <kbd>⌘</kbd> <kbd>0</kbd> … <kbd>8</kbd> | <kbd>Ctrl</kbd> <kbd>0</kbd> … <kbd>8</kbd> |
| Settings | <kbd>⌘</kbd> <kbd>,</kbd> | <kbd>Ctrl</kbd> <kbd>,</kbd> |
| Close menu or sheet | <kbd>Esc</kbd> | <kbd>Esc</kbd> |

Click a book to read it; each book opens in its own window and reopens where you left
off. Click the page margins or use the arrow keys to turn pages, drag the slider to
jump, and use **Aa** for themes, fonts, text size, line spacing, justification,
scrolling view and two-page spreads. In scrolling view, **Continuous Scrolling** (on by
default) scrolls through the whole book; turn it off to read one section at a time.
Text stops at a comfortable reading width in wide windows; turn on **Fit Window Width**
to let it fill the window.

Drag to select text, double-click for a word and triple-click for a paragraph;
Shift-click extends the selection, also after turning the page. Copied text keeps
paragraphs, list markers and code indentation. Click an image to enlarge it: scroll or
double-click to zoom, drag to move around, and press <kbd>Esc</kbd> to close.

A small bar next to selected text highlights it in five colours, underlines it or adds a
note. Click a highlight to change or remove it. The panel with the table of contents also
lists bookmarks and notes, and exports them as Markdown or JSON. Home shows today's
reading time, your streak and the books you finished this year; **Goals…** changes the
daily and yearly goals or hides them.

PDFs open the same way. Scroll through all pages, or choose single or two pages under
**Aa**; hold <kbd>⌘</kbd> (<kbd>Ctrl</kbd>) and scroll to zoom around the pointer. The side
panel adds thumbnails of all pages. Highlights and notes in PDFs stay in Folio's library:
the files are never changed. Folio asks for the password of a locked PDF each time and does
not store it.

Click the speaker in the toolbar to have a book, text file or PDF read aloud, from the
selected text or the top of the page. The controls at the bottom pause, skip a sentence back
or forward, change the speed and stop. Choose the voice under **Aa**; Folio uses the voices
installed on your system and remembers one for each language. Scanned PDFs without text
cannot be read aloud.

To look up a word, right-click it, or select it and choose **Look Up**. Folio comes without
a dictionary: add dictionaries in the StarDict format in **Settings**, as an archive
(`.tar.gz`, `.zip`) or an `.ifo` file. They are copied into your library folder and searched on
your computer only. **Search the Web** opens your browser with the word, and only when you
click it.

Comics turn their pages with a click on either side, the arrow keys or the slider. **Aa** has
single and two pages, zoom and the reading direction, which Folio remembers for each comic.

Click an audiobook to play it. Closing the player window keeps it playing, with controls at
the bottom of the library; click the cover there to bring the player back. Folio remembers
the place and the speed of each book, and starts a few seconds earlier after a longer break.
The moon sets the sleep timer, in minutes or until the end of the chapter. Add a folder to
turn its audio files into one book with a chapter per file. Files that were added one by one
in earlier versions stay separate; remove them and add their folder to combine them.

| Action | macOS | Windows / Linux |
|---|---|---|
| Next / previous page | <kbd>→</kbd> / <kbd>←</kbd>, <kbd>Space</kbd> / <kbd>⇧</kbd> <kbd>Space</kbd> | <kbd>→</kbd> / <kbd>←</kbd>, <kbd>Space</kbd> / <kbd>Shift</kbd> <kbd>Space</kbd> |
| Scroll down / up a screen (scrolling view) | <kbd>Space</kbd> / <kbd>⇧</kbd> <kbd>Space</kbd>, <kbd>Page Down</kbd> / <kbd>Page Up</kbd> | <kbd>Space</kbd> / <kbd>Shift</kbd> <kbd>Space</kbd>, <kbd>Page Down</kbd> / <kbd>Page Up</kbd> |
| Scroll a little (scrolling view) | <kbd>↓</kbd> / <kbd>↑</kbd> | <kbd>↓</kbd> / <kbd>↑</kbd> |
| Next / previous section (scrolling view) | <kbd>→</kbd> / <kbd>←</kbd> | <kbd>→</kbd> / <kbd>←</kbd> |
| Bigger / smaller text | <kbd>⌘</kbd> <kbd>+</kbd> / <kbd>⌘</kbd> <kbd>−</kbd> | <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>Ctrl</kbd> <kbd>−</kbd> |
| Zoom a PDF in / out | <kbd>⌘</kbd> <kbd>+</kbd> / <kbd>⌘</kbd> <kbd>−</kbd> | <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>Ctrl</kbd> <kbd>−</kbd> |
| PDF at 100% / fit the page | <kbd>⌘</kbd> <kbd>0</kbd> / <kbd>⌘</kbd> <kbd>9</kbd> | <kbd>Ctrl</kbd> <kbd>0</kbd> / <kbd>Ctrl</kbd> <kbd>9</kbd> |
| Search in the book | <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>Ctrl</kbd> <kbd>F</kbd> |
| Next / previous result | <kbd>⌘</kbd> <kbd>G</kbd> / <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>G</kbd> | <kbd>Ctrl</kbd> <kbd>G</kbd> / <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>G</kbd> |
| Start / pause Read Aloud | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>R</kbd> | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>R</kbd> |
| Add / remove a bookmark | <kbd>⌘</kbd> <kbd>D</kbd> | <kbd>Ctrl</kbd> <kbd>D</kbd> |
| Undo removing a note or bookmark | <kbd>⌘</kbd> <kbd>Z</kbd> | <kbd>Ctrl</kbd> <kbd>Z</kbd> |
| Copy selected text | <kbd>⌘</kbd> <kbd>C</kbd> or right-click | <kbd>Ctrl</kbd> <kbd>C</kbd> or right-click |
| Select the whole section | <kbd>⌘</kbd> <kbd>A</kbd> | <kbd>Ctrl</kbd> <kbd>A</kbd> |
| Zoom an enlarged image / fit it | <kbd>+</kbd> / <kbd>−</kbd>, <kbd>0</kbd> | <kbd>+</kbd> / <kbd>−</kbd>, <kbd>0</kbd> |
| Show table of contents | <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>T</kbd> | <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>T</kbd> |
| Close book | <kbd>⌘</kbd> <kbd>W</kbd> | <kbd>Ctrl</kbd> <kbd>W</kbd> |
| Full screen | <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>F11</kbd> |

In the audiobook player:

| Action | macOS | Windows / Linux |
|---|---|---|
| Play / pause | <kbd>Space</kbd> | <kbd>Space</kbd> |
| Skip back / forward (15 or 30 s, see Settings) | <kbd>←</kbd> / <kbd>→</kbd> | <kbd>←</kbd> / <kbd>→</kbd> |
| Previous / next chapter | <kbd>⌘</kbd> <kbd>←</kbd> / <kbd>⌘</kbd> <kbd>→</kbd> | <kbd>Ctrl</kbd> <kbd>←</kbd> / <kbd>Ctrl</kbd> <kbd>→</kbd> |
| Add a bookmark | <kbd>⌘</kbd> <kbd>D</kbd> | <kbd>Ctrl</kbd> <kbd>D</kbd> |
| Show or hide the side panel | <kbd>⌘</kbd> <kbd>T</kbd> | <kbd>Ctrl</kbd> <kbd>T</kbd> |
| Show the library | <kbd>⌘</kbd> <kbd>L</kbd> | <kbd>Ctrl</kbd> <kbd>L</kbd> |
| Close the window, keep playing | <kbd>⌘</kbd> <kbd>W</kbd> | <kbd>Ctrl</kbd> <kbd>W</kbd> |

To see how Folio parses and paginates a book without opening the app:

```bash
cargo run -p folio-layout --example inspect -- path/to/book.epub
```

## Architecture

Folio is a Cargo workspace of focused crates:

| Crate | Responsibility |
|---|---|
| `folio-core` | Library database, collections, progress, annotations, goals |
| `folio-formats` | EPUB, PDF, plain-text, audiobook, comic and dictionary readers |
| `folio-layout` | XHTML + CSS → styled text → paginated layout |
| `folio-aqua` | Reusable macOS-style widget kit and theme for iced |
| `folio-audio` | Audiobook playback engine |
| `folio-app` | The desktop application |

Built with [iced](https://iced.rs), [cosmic-text](https://github.com/pop-os/cosmic-text),
[rusqlite](https://github.com/rusqlite/rusqlite), [symphonia](https://github.com/pdeljanov/Symphonia),
[pdfium-render](https://github.com/ajrcarey/pdfium-render) and more — see [PLAN.md](PLAN.md#5-third-party-libraries)
for the complete list.

## Roadmap

| Version | Milestone |
|---|---|
| 0.1.0 | Foundation — workspace, CI, macOS-style widget kit, main window |
| 0.2.0 | Library — import, covers, collections, search |
| 0.3.0 | EPUB reader — layout engine, themes, pagination |
| 0.4.0 | Continuous scrolling through the whole book |
| 0.5.0 | Fit Window Width option for the text column |
| 0.6.0 | Text selection and copying, image zoom |
| 0.7.0 | Annotations & Home — highlights, notes, goals |
| 0.8.0 | PDF support |
| 0.9.0 | Audiobooks |
| 0.10.0 | Read Aloud, dictionary look-up, CBZ & TXT |
| 0.11.0 | Accessibility, localization, polish |
| 0.12.0 | Release candidate & packaging |
| **1.0.0** | **Stable release** |

## Contributing

Contributions are welcome!

1. Fork and create a feature branch.
2. Follow [Conventional Commits](https://www.conventionalcommits.org) —
   e.g. `feat(layout): support CSS text-indent`, `fix(core): keep progress on re-import`.
3. Make sure `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test` pass.
4. Open a pull request.

Releases follow [Semantic Versioning](https://semver.org); the changelog is generated from commit history.

## License

Folio is released under the [MIT License](LICENSE).
Bundled fonts are licensed under the SIL Open Font License 1.1.
PDFium is licensed under the BSD 3-Clause and Apache 2.0 licenses; its notices are included in the app.
libopus, used for Opus audiobooks, is licensed under the BSD 3-Clause license; its notice is included too.

---

<div align="center">
<sub>Folio is an independent project and is not affiliated with, endorsed by, or sponsored by Apple Inc.
macOS and Apple Books are trademarks of Apple Inc.</sub>
</div>
