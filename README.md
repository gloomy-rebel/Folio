<div align="center">

<img src="assets/logo.svg" alt="Folio logo" width="160" height="160">

# Folio

**A beautiful, private reader for e-books, PDFs and audiobooks.**
<br>
The calm, familiar feel of macOS Books — on macOS, Windows and Linux. Written in Rust.

[![License: MIT](https://img.shields.io/badge/license-MIT-6E5BFF.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-stable-E8590C.svg?logo=rust)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-4334C9.svg)](#installation)
[![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-FE5196.svg)](https://www.conventionalcommits.org)
[![SemVer](https://img.shields.io/badge/SemVer-2.0.0-1F1863.svg)](https://semver.org)

[Features](#features) · [Installation](#installation) · [Usage](#usage) · [Architecture](#architecture) · [Roadmap](#roadmap) · [Contributing](#contributing)

</div>

---

> [!NOTE]
> Folio is in **early development**. Version 0.3.0 adds the EPUB reader: paged and
> scrolling views, two-page spreads, themes, typography and a table of contents, on top
> of the 0.2.0 library. The features below describe the 1.0 target; see the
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
- **All · Want to Read · Finished · Books · Audiobooks · PDFs** smart sections
- Custom collections, grid and list views, sorting and instant search
- Automatic covers and metadata, duplicate detection

### 📖 Reading
- EPUB 2 & 3 with a purpose-built Rust layout engine
- Paginated, scrolling and two-page spread modes
- Six reading themes, curated reading fonts, size, spacing, margins and justification
- Table of contents, progress slider and per-book reading position

### ✍️ Annotations
- Highlights in five colours, underlines, notes and bookmarks
- Full-text search inside books
- Export notes to Markdown or JSON

### 🎧 Audiobooks & PDFs
- M4B, MP3, FLAC and Ogg audiobooks with chapters, playback speed and sleep timer
- PDF viewing with thumbnails, outline, search and highlights

### 🏠 Home
- Continue Reading, Recently Added, daily reading goals and streaks

### ⌨️ Desktop-class
- Full keyboard control and menus, multiple reader windows, full screen
- Light & dark appearance, accessibility support, localization-ready

## Supported formats

| Format | Read | Annotate | Notes |
|---|:---:|:---:|---|
| EPUB 2 / 3 | ✅ | ✅ | DRM-free only |
| PDF | ✅ | ✅ | via PDFium |
| M4B / MP3 / FLAC / Ogg | ✅ | 🔖 bookmarks | audiobooks |
| CBZ, TXT | 🗓️ | — | planned for 0.7 |

## Installation

### Pre-built packages

Packages will be published on the Releases page starting with **0.9.0**.
Until then, macOS users can [build Folio.app](#build-a-macos-app) themselves.

| Platform | Package |
|---|---|
| macOS 12+ (Apple Silicon & Intel) | `.dmg` |
| Windows 10/11 (x64, ARM64) | `.msi`, portable `.zip` |
| Linux (x64, ARM64) | AppImage, `.deb`, Flatpak |

### Build from source

Requirements: the latest stable [Rust toolchain](https://rustup.rs).
On Linux, also install the development headers for ALSA and xkbcommon
(e.g. `libasound2-dev libxkbcommon-dev` on Debian/Ubuntu).

```bash
git clone <repository-url> folio
cd folio
cargo run --release -p folio-app
```

To try Folio without touching your real library, point it at a scratch folder:

```bash
FOLIO_DATA_DIR=/tmp/folio-sandbox cargo run --release -p folio-app
```

### Build a macOS app

To build `Folio.app`, which you can double-click, drag to Applications and keep in the Dock:

```bash
cargo xtask bundle
```

The app is written to `target/bundle/macos/Folio.app`. Options:

| Option | Effect |
|---|---|
| `--universal` | One app for Apple Silicon and Intel (needs `rustup target add aarch64-apple-darwin x86_64-apple-darwin`) |
| `--sign "<identity>"` | Sign with your Developer ID instead of the default ad-hoc signature |

An ad-hoc signed app runs on the Mac that built it. Copied to another Mac, macOS blocks it the
first time; open it from the context menu (**Open**) or allow it under
**System Settings → Privacy & Security**. Notarized `.dmg` releases arrive in 0.9.0.

### Where your data lives

| Platform | Library, books and covers | Settings |
|---|---|---|
| macOS | `~/Library/Application Support/Folio` | same folder |
| Windows | `%APPDATA%\Folio\data` | `%APPDATA%\Folio\config` |
| Linux | `~/.local/share/folio` | `~/.config/folio` |

## Usage

Add books with the **+** button, by dropping files or folders on the window, or by
choosing an auto-import folder in **Settings** (gear icon, or <kbd>⌘</kbd> <kbd>,</kbd>).
Click or right-click a book for **Get Info**: mark it Want to Read or Finished, add it
to collections, or remove it. Right-click or double-click a collection to rename or delete it.

| Action | macOS | Windows / Linux |
|---|---|---|
| Add to Library | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>A</kbd> | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>A</kbd> |
| Search library | <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>Ctrl</kbd> <kbd>F</kbd> |
| Home / library sections | <kbd>⌘</kbd> <kbd>0</kbd> … <kbd>7</kbd> | <kbd>Ctrl</kbd> <kbd>0</kbd> … <kbd>7</kbd> |
| Settings | <kbd>⌘</kbd> <kbd>,</kbd> | <kbd>Ctrl</kbd> <kbd>,</kbd> |
| Close menu or sheet | <kbd>Esc</kbd> | <kbd>Esc</kbd> |

Click a book to read it; each book opens in its own window and reopens where you left
off. Click the page margins or use the arrow keys to turn pages, drag the slider to
jump, and use **Aa** for themes, fonts, text size, line spacing, justification,
scrolling view and two-page spreads.

| Action | macOS | Windows / Linux |
|---|---|---|
| Next / previous page | <kbd>→</kbd> / <kbd>←</kbd>, <kbd>Space</kbd> / <kbd>⇧</kbd> <kbd>Space</kbd> | <kbd>→</kbd> / <kbd>←</kbd>, <kbd>Space</kbd> / <kbd>Shift</kbd> <kbd>Space</kbd> |
| Bigger / smaller text | <kbd>⌘</kbd> <kbd>+</kbd> / <kbd>⌘</kbd> <kbd>−</kbd> | <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>Ctrl</kbd> <kbd>−</kbd> |
| Show table of contents | <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>T</kbd> | <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>T</kbd> |
| Close book | <kbd>⌘</kbd> <kbd>W</kbd> | <kbd>Ctrl</kbd> <kbd>W</kbd> |
| Full screen | <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>F11</kbd> |

To see how Folio parses and paginates a book without opening the app:

```bash
cargo run -p folio-layout --example inspect -- path/to/book.epub
```

## Architecture

Folio is a Cargo workspace of focused crates:

| Crate | Responsibility |
|---|---|
| `folio-core` | Library database, collections, progress, annotations, goals |
| `folio-formats` | EPUB, PDF, audiobook and comic readers behind one document API |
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
| 0.4.0 | Annotations & Home — highlights, notes, goals |
| 0.5.0 | PDF support |
| 0.6.0 | Audiobooks |
| 0.7.0 | Read Aloud, dictionary, CBZ & TXT |
| 0.8.0 | Accessibility, localization, polish |
| 0.9.0 | Release candidate & packaging |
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

---

<div align="center">
<sub>Folio is an independent project and is not affiliated with, endorsed by, or sponsored by Apple Inc.
macOS and Apple Books are trademarks of Apple Inc.</sub>
</div>
