# Folio — Project Plan

> A cross-platform e-book, PDF and audiobook reader written in Rust, recreating the
> look, feel and workflow of the macOS Books application on Windows, Linux and macOS.

| | |
|---|---|
| **Status** | Approved 2026-12-17 — 0.10.0 Extras released; next: 0.11.0 Polish |
| **License** | MIT |
| **Versioning** | Semantic Versioning 2.0.0 |
| **Commits** | Conventional Commits 1.0.0 |
| **Author** | Gloomy Rebel &lt;gloomy.rebel@protonmail.com&gt; |
| **MSRV** | Latest stable Rust at the time 0.1.0 ships (pinned in `rust-toolchain.toml`) |

---

## 1. Goals and non-goals

### Goals

1. Feature parity with the **local** part of macOS Books: library, collections,
   reading, annotations, audiobooks, PDFs.
2. One consistent **macOS-style UI on every platform**: sidebar with vibrancy,
   unified toolbar, traffic-light window controls, SF-like typography, sheets,
   popovers, smooth spring animations, light and dark appearance.
3. Pure-Rust application code; no web view, no Electron.
4. Fast: a 5 000-book library opens in under 1 second; page turns under 16 ms.
5. Private by design: no telemetry, no network access unless the user asks for it.

### Non-goals

| Excluded | Reason |
|---|---|
| Apple Book Store, Apple Account, iCloud sync | Proprietary services with no public API |
| FairPlay-protected books / audiobooks | DRM; cannot and will not be circumvented |
| Apple trademarks, icons, SF Symbols, SF Pro font | Licensing — Folio uses its own artwork and icons and OFL fonts. The *style* is replicated, not Apple's assets |
| Mobile platforms | Desktop only for 1.0 |

---

## 2. Feature scope (mapped from macOS Books)

| Area | macOS Books feature | Folio | Milestone |
|---|---|---|---|
| **Home** | Continue Reading, Reading Goals, Recently Added | ✅ | 0.7 |
| **Library** | All, Want to Read, Finished, Books, Audiobooks, PDFs, Samples | ✅ (Samples → "Unread") | 0.2 |
| | Grid / list views, sort by recent, title, author, manual | ✅ | 0.2 |
| | Custom collections, drag & drop into collections | ✅ | 0.2 |
| | Import by drag & drop, File ▸ Add to Library | ✅ | 0.2 |
| | Search library | ✅ (SQLite FTS5) | 0.2 |
| **Reader (EPUB)** | Paginated and scrolling modes, two-page spread | ✅ | 0.3 |
| | Themes: Original, Quiet, Paper, Bold, Calm, Focus | ✅ (own palette) | 0.3 |
| | Font, size, line spacing, margins, justification | ✅ | 0.3 |
| | Table of contents, page slider, reading progress | ✅ | 0.3 |
| | Highlights (5 colours + underline), notes, bookmarks | ✅ | 0.7 |
| | Search in book | ✅ | 0.7 |
| | Notes panel, export notes | ✅ (Markdown / JSON) | 0.7 |
| | Look Up / Dictionary | ✅ Offline StarDict dictionaries, added by the user | 0.10 |
| | Read Aloud (speech) | ✅ via OS TTS | 0.10 |
| **PDF** | View, zoom, thumbnails, outline, search, highlights | ✅ | 0.8 |
| **Audiobooks** | Player, chapters, speed, sleep timer, mini-player | ✅ (M4B/MP3/FLAC/Ogg/Opus) | 0.9 |
| **Other formats** | — | ➕ CBZ comics, plain text | 0.10 |
| | — | ➕ FB2 (stretch) | 1.x |
| **System** | Menu bar, keyboard shortcuts, full screen, multiple reader windows | ✅ | 0.3–0.11 |
| | Reading goals & streaks | ✅ | 0.7 |
| | Sync between devices | ➕ Optional folder-based sync (Syncthing/Dropbox-friendly) | 1.x |
| | Localization | ✅ Fluent, English first | 0.11 |
| | Accessibility (screen readers) | ✅ via AccessKit | 0.11 |

---

## 3. Architecture

### 3.1 Cargo workspace

```
folio/
├── Cargo.toml                 # workspace, shared lints & deps
├── crates/
│   ├── folio-core/            # domain model, library DB, annotations, goals (no UI)
│   ├── folio-formats/         # EPUB, PDF, audiobook, CBZ readers → common Document API
│   ├── folio-layout/          # XHTML+CSS → styled text → paginated layout engine
│   ├── folio-aqua/            # macOS-style widget kit & theme for iced (reusable)
│   ├── folio-audio/           # playback engine (decode, chapters, speed, sleep timer)
│   └── folio-app/             # the binary: windows, menus, screens, state machine
├── assets/                    # logo, bundled OFL fonts
├── docs/                      # architecture notes, ADRs
└── xtask/                     # build/release helpers (bundle, icons, licenses)
```

Dependencies only point downward: `app → aqua, layout, audio, formats, core`.
`core`, `formats`, `layout`, `audio` have no GUI dependency and are unit-testable headless.

### 3.2 Data flow

```
 file on disk ──► folio-formats ──► Document { metadata, cover, spine, toc, resources }
                                         │
                       ┌─────────────────┴───────────────┐
                       ▼                                 ▼
               folio-core (SQLite)               folio-layout
           books, collections, progress,     CSS cascade → styled runs →
           highlights, notes, goals          line breaking → pages (cached)
                       │                                 │
                       └──────────────► folio-app ◄──────┘
                                  (iced Elm-style update/view)
                                           │
                                       folio-aqua widgets
```

### 3.3 Key design decisions

- **UI framework: iced** (MIT). Elm architecture, GPU rendering via wgpu with a
  tiny-skia software fallback, first-class custom widgets and theming — needed to
  draw macOS-style controls ourselves on every OS.
  *Considered:* Slint (has a Cupertino style, but GPL/royalty-free licensing clashes
  with a plain-MIT distribution), egui (immediate-mode look is hard to make feel
  native), gpui (API still unstable, weaker Windows support).
- **EPUB rendering: own layout engine** (`folio-layout`). Parse XHTML as XML (with an
  html5ever fallback for broken markup), apply a CSS subset (box model basics, fonts,
  text, lists, images, tables-lite) with a small built-in CSS parser and selector
  matcher, shape and break lines with cosmic-text through iced's own text engine, then
  paginate. Pages are windows onto one laid-out column per chapter that always start
  and end on line boundaries, so what is measured is exactly what is drawn. This gives
  exact control of pagination, themes, highlights and selection, which a web view
  cannot offer portably. Unsupported CSS degrades gracefully.
  *Changed in 0.3.0:* `cssparser` + `selectors` were dropped. Publisher CSS in EPUBs
  needs only a small selector subset, and the two crates would have added the MPL-2.0
  licence and a large API surface for little benefit.
- **Positions** use stable locators (`spine index + block index + byte offset`, stored as
  `epub:3/14/159`) so progress, and later highlights, survive font and size changes.
  Blocks depend only on the book and its CSS, never on reader typography.
- **Storage:** one SQLite database (`library.sqlite3`) with migrations; books are
  copied into a managed library folder (configurable, like Books), or referenced in place.
- **Window chrome:**
  - macOS: native traffic lights with transparent, full-size-content title bar and
    native menu bar (muda).
  - Windows / Linux: undecorated window with Folio-drawn traffic lights, drag
    region, resize edges, and an in-window menu bar styled like macOS. Vibrancy via
    Mica/Acrylic on Windows 11, blurred-translucent fallback elsewhere.
- **Shortcuts:** `⌘` on macOS maps to `Ctrl` on Windows/Linux automatically.
- **Async work** (import, cover thumbnails, indexing) runs on a background
  thread pool and reports to the UI through iced tasks.

---

## 4. Look & feel ("Aqua" kit)

`folio-aqua` implements, with pixel references taken from the macOS Human Interface
Guidelines (not from Apple assets):

- Design tokens: colors (system accent, label hierarchy, separators, materials)
  for light & dark, corner radii, spacing, shadows, spring animation curves.
- Widgets: sidebar source list, unified toolbar, segmented control, search field,
  push/pill buttons, popover, sheet, context menu, slider, switch, stepper,
  progress ring, scroll view with overlay scrollbars, book-cover grid tile with
  shadow & progress badge, traffic-light buttons, tooltips.
- Typography: system font on macOS (San Francisco via the OS), Inter elsewhere,
  with SF-like tracking tables.
- Respects OS light/dark mode, accent color (where queryable) and reduced motion.

---

## 5. Third-party libraries

All versions are pinned in `Cargo.lock` to the latest stable release at the time
they are added. `cargo-deny` enforces the license allowlist
(MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode-3.0, MPL-2.0, OFL-1.1, CC0-1.0).

### 5.1 Runtime crates

| Crate | Used in | Purpose | License |
|---|---|---|---|
| `iced` | app, aqua | GUI framework (wgpu + tiny-skia renderers, winit windowing) | MIT |
| `cosmic-text` | layout | Text shaping, font fallback, line breaking (also used by iced) | MIT OR Apache-2.0 |
| `muda` | app | Native macOS menu bar | MIT OR Apache-2.0 |
| `window-vibrancy` | app | Mica/Acrylic/NSVisualEffect window materials | MIT OR Apache-2.0 |
| `rfd` | app | Native open/save file dialogs | MIT |
| `dark-light` | aqua | Detect system light/dark appearance | MIT OR Apache-2.0 |
| `accesskit` | aqua | Accessibility tree for screen readers | MIT OR Apache-2.0 |
| `zip` | formats | EPUB / CBZ container | MIT |
| `flate2` | formats | Compressed StarDict dictionaries (gzip, dictzip) | MIT OR Apache-2.0 |
| `chardetng` + `encoding_rs` | formats | Detect and decode the encoding of plain-text files | MIT OR Apache-2.0 (`encoding_rs` also BSD-3-Clause) |
| `quick-xml` | formats | OPF, NCX, nav, container.xml, ComicInfo parsing | MIT |
| `html5ever` + `markup5ever_rcdom` | layout | Robust XHTML/HTML parsing of chapters | MIT OR Apache-2.0 |
| `unicode-segmentation` | layout | Grapheme/word boundaries for selection | MIT OR Apache-2.0 |
| `hyphenation` | layout | Knuth–Liang hyphenation for justified text | MIT OR Apache-2.0 |
| `image` | formats | Decode/resize covers and inline images | MIT OR Apache-2.0 |
| `resvg` | formats, aqua | Render SVG images, icons and logo | Apache-2.0 OR MIT |
| `pdfium-render` | formats | PDF rendering, text extraction, search (dynamically loads PDFium, BSD-3 / Apache-2.0, bundled per platform) | MIT OR Apache-2.0 |
| `symphonia` | audio | Pure-Rust decoding of MP3, AAC/M4B, FLAC, Ogg/Vorbis | MPL-2.0 |
| `symphonia-adapter-libopus` | audio | Opus decoding through libopus (BSD-3), built from source with CMake; optional feature `opus`, on in Folio.app and CI | MIT OR Apache-2.0 |
| `rodio` | audio | Audio output (cpal) | MIT OR Apache-2.0 |
| `souvlaki` | app | Media keys and the system's Now Playing controls | MIT |
| `lofty` | formats | Audiobook tags, cover art, chapter metadata | MIT OR Apache-2.0 |
| `tts` | app | Read Aloud via OS speech engines (Speech Dispatcher on Linux: needs `libspeechd-dev`) | MIT |
| `rusqlite` (feature `bundled`) | core | SQLite database with FTS5 search; schema migrations use SQLite's `user_version` (`rusqlite_migration` dropped: it lagged behind `rusqlite`) | MIT |
| `serde` + `serde_json` | core | Serialization (settings, note export) | MIT OR Apache-2.0 |
| `toml` | core | Settings file | MIT OR Apache-2.0 |
| `directories` | core | Per-OS data/config/cache paths | MIT OR Apache-2.0 |
| `uuid` | core | Stable book/annotation ids | MIT OR Apache-2.0 |
| `time` | core | Timestamps, reading streaks | MIT OR Apache-2.0 |
| `blake3` | core | Content hash for duplicate detection | CC0-1.0 OR Apache-2.0 |
| `notify` | core | Watch an "auto-import" folder | CC0-1.0 / MIT OR Apache-2.0 |
| `rayon` | core, formats | Parallel import & thumbnail generation | MIT OR Apache-2.0 |
| `fluent-bundle` + `unic-langid` | app | Localization | MIT OR Apache-2.0 |
| `thiserror` | libs | Typed library errors | MIT OR Apache-2.0 |
| `anyhow` | app | Application-level error handling | MIT OR Apache-2.0 |
| `tracing` + `tracing-subscriber` | all | Structured logging | MIT |

### 5.2 Development / test / release tooling

| Tool / crate | Purpose | License |
|---|---|---|
| `insta` | Snapshot tests (layout output, parsed metadata) | Apache-2.0 |
| `proptest` | Property tests (locators, pagination invariants) | MIT OR Apache-2.0 |
| `criterion` | Benchmarks (layout, import) | MIT OR Apache-2.0 |
| `tempfile` | Temporary libraries in tests | MIT OR Apache-2.0 |
| `cargo-nextest` | Test runner in CI | MIT OR Apache-2.0 |
| `cargo-deny` | License, advisory and duplicate checks | MIT OR Apache-2.0 |
| `resvg` | `xtask`: draws the app icon from `assets/logo.svg` at every size (already used by iced for SVG) | MIT OR Apache-2.0 |
| `cargo-packager` | `.dmg`, `.msi`/NSIS, AppImage/`.deb` bundles (decision due in 0.12.0; the `.app` is built by `xtask`) | MIT OR Apache-2.0 |
| `git-cliff` | CHANGELOG generation from Conventional Commits | MIT OR Apache-2.0 |
| `committed` | Conventional Commit message lint in CI | MIT OR Apache-2.0 |
| GitHub Actions | CI matrix: macos-latest, windows-latest, ubuntu-latest | — |

### 5.3 Bundled assets

| Asset | Purpose | License |
|---|---|---|
| Inter | UI font on Windows/Linux | OFL-1.1 |
| Literata, Source Serif 4, Charis SIL, Atkinson Hyperlegible, Iosevka Aile | Reading fonts | OFL-1.1 |
| Folio line icons (drawn for the project, `folio-aqua::icon`) | Toolbar & sidebar icons | MIT |
| PDFium prebuilt binaries | PDF engine | BSD-3-Clause / Apache-2.0 |

A generated `THIRD_PARTY_LICENSES.md` ships with every release.

---

## 6. Data model (SQLite)

`books` (id, hash, title, sort_title, authors, series, language, kind[epub|pdf|audio|cbz],
path, cover, added_at, last_opened_at, finished_at, want_to_read, rating) ·
`collections` / `collection_books` (manual order) · `progress` (book, locator, percent,
updated_at) · `annotations` (id, book, kind[highlight|underline|note|bookmark], color,
start/end locator, text, note, created/updated) · `reading_sessions` (book, start, end,
seconds) → goals & streaks · `books_fts` (FTS5 on title/author/annotations).

---

## 7. Cross-platform specifics

| Concern | macOS | Windows | Linux |
|---|---|---|---|
| Window chrome | Native traffic lights, transparent title bar | Custom-drawn | Custom-drawn (X11 & Wayland) |
| Menu bar | Native global menu (muda) | In-window macOS-style | In-window macOS-style |
| Material | NSVisualEffectView | Mica / Acrylic (Win 11), solid fallback | Translucent solid fallback |
| File associations | `Info.plist` UTIs | MSI registry entries | `.desktop` + MIME XML |
| Packaging | `.app` in signed-ready `.dmg` | `.msi` + portable `.zip` | AppImage, `.deb`, Flatpak manifest |
| TTS | AVSpeechSynthesizer | WinRT SAPI | Speech Dispatcher |

**macOS bundle (since 0.3.1).** `cargo xtask bundle [--universal] [--sign <identity>]` writes
`target/bundle/macos/Folio.app`: bundle identifier `io.github.gloomyrebel.folio`, minimum
macOS 12, executable named `Folio` (macOS titles the app menu after it), icon drawn from the
logo, ad-hoc signature by default. Document types (`Info.plist` UTIs) wait until Folio can
receive the system's "open file" events, so "Open With" never launches an app that ignores
the file. `.dmg`, notarization and the tag-triggered release workflow stay in 0.12.0.

---

## 8. Quality

- `#![forbid(unsafe_code)]` in `core`, `formats`, `layout`, `audio`.
- Workspace lints: `clippy::pedantic` (curated), `rustfmt` enforced in CI.
- Test corpus: public-domain EPUBs (Standard Ebooks, Project Gutenberg), IDPF EPUB 3
  test suite, sample PDFs, generated audio fixtures.
- Snapshot tests of layout output; property tests on locator round-trips;
  benchmarks gate performance regressions.
- CI on all three OSes for every push; release workflow builds bundles on tag `vX.Y.Z`.

---

## 9. Conventions

- **Conventional Commits** — `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`,
  `ci`, `chore`, `style`; scopes = crate names (`feat(layout): …`). Breaking changes
  use `!` / `BREAKING CHANGE:`.
- **Semantic Versioning** — workspace shares one version; `0.y.z` until the 1.0 feature
  set is stable. Tags `vX.Y.Z`; `CHANGELOG.md` generated by git-cliff.
- **Author** — every commit authored and committed as
  `Gloomy Rebel <gloomy.rebel@protonmail.com>` (repository-local git config).
  No co-author trailers or other attribution anywhere.
- **License** — MIT, `Copyright (c) 2026 Gloomy Rebel`; SPDX headers in `Cargo.toml`.
- Branching: `main` + short-lived feature branches; small, focused commits.

---

## 10. Roadmap

| Version | Milestone | Deliverables |
|---|---|---|
| **0.1.0** | Foundation | Workspace, CI, lints, cargo-deny, logo/icons, `folio-aqua` tokens + core widgets, empty main window with sidebar/toolbar on all 3 OSes |
| **0.2.0** | Library | Import (drag & drop, dialog, watch folder), EPUB metadata & covers, SQLite library, grid/list, sorting, collections, search |
| **0.3.0** | EPUB reader | Layout engine, pagination, scrolling mode, two-page spread, themes & typography sheet, TOC, progress slider, reader windows |
| **0.3.1** | macOS app bundle | `cargo xtask bundle`: `Folio.app` with icon, `Info.plist`, universal binary and signing; built in CI |
| **0.3.2** | Reader fixes | Uncropped covers, hanging list markers, styled headings, code boxes, spreads across sections, panels keep the scroll position |
| **0.4.0** | Continuous scrolling | Scrolling view runs through the whole book (option, on by default); scrolling keys |
| **0.5.0** | Fit Window Width | Option (off by default) to let the text column fill the window instead of stopping at a reading width |
| **0.6.0** | Selection & zoom | Select text across pages and sections, copy clean text, image viewer with zoom |
| **0.7.0** | Annotations & Home | Highlights, notes, bookmarks, in-book search, notes export, Home screen, reading goals & streaks |
| **0.8.0** | PDF | PDFium integration, continuous, single and two-page views, zoom, thumbnails, outline, links, passwords, search, highlights, notes |
| **0.9.0** | Audiobooks | Player, chapters, speed, sleep timer, bookmarks, mini-player, resume, media keys, folders of files as one book |
| **0.10.0** | Extras | Read Aloud, dictionary look-up, CBZ, plain text |
| **0.11.0** | Polish | Accessibility, localization, animations, performance pass, file associations |
| **0.12.0** | Release candidate | Packaging for all OSes, docs, bug bash |
| **1.0.0** | Stable | Public release |

---

## 11. Risks

| Risk | Mitigation |
|---|---|
| EPUB CSS is vast; own engine won't support everything | Target the subset used by >95% of real books (measured on the corpus); graceful fallback to publisher-neutral styling |
| iced lacks some native affordances (global menu, vibrancy) | `muda`, `window-vibrancy`, raw window handle hooks; isolate in `folio-app::platform` |
| PDFium is a native binary | Load dynamically, ship per-platform builds; PDF features disabled with a clear message if missing |
| Custom window chrome on Linux/Wayland | Client-side decorations through winit; fall back to native decorations by setting |
| Look-alike UI vs trademarks | Own name, logo and icons; no Apple assets; README disclaimer |

---

## 12. Approval checklist

- [ ] Project name **Folio**
- [ ] Scope and non-goals (§1–2)
- [ ] Architecture and iced as the UI framework (§3)
- [ ] Third-party library list (§5)
- [ ] Roadmap and versioning (§10)
