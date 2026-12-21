//! Reader windows: one open EPUB each, paged or scrolling.

pub mod aloud;
pub mod look_up;
pub mod notes;
pub mod pdf;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use folio_aqua::controls::{borderless_button_style, switch};
use folio_aqua::icon::{Icon, icon};
use folio_aqua::image_view::image_viewer;
use folio_aqua::overlay::popover;
use folio_aqua::theme::{tokens, ui_font, ui_font_weight};
use folio_aqua::tokens::text_size;
use folio_aqua::window::{TrafficLight, has_native_traffic_lights, resize_frame, traffic_lights};
use folio_core::{Annotation, AnnotationId, Book, ReaderSettings, ReaderTheme, ReadingMode};
use folio_layout::content::{BlockKind, Link};
use folio_layout::widget::{Pointer, Press, flow, page};
use folio_layout::{ChapterLayout, Locator, Typography};
use iced::futures::channel::mpsc;
use iced::widget::{
    Column, button, column, container, mouse_area, row, scrollable, slider, space, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Font, Length, Padding, Point, Size, Task, Theme,
    font, keyboard, window,
};

use crate::fonts;
use crate::selection::{Click, Drag, Selection};
use aloud::{Aloud, AloudMessage, Speech};
use notes::{Notes, NotesMessage};
use pdf::{PdfMessage, PdfView};

/// Height of the reader toolbar.
const TOOLBAR: f32 = 52.0;
/// Height of the footer with progress.
const FOOTER: f32 = 56.0;
/// Space between the two pages of a spread.
const GUTTER: f32 = 72.0;
/// Widest single column, for comfortable line lengths.
const MAX_COLUMN: f32 = 680.0;
/// Windows at least this wide show two pages side by side.
const SPREAD_MIN_WIDTH: f32 = 1000.0;
/// The narrowest spread column, in ems of the body text (about 40 characters).
const SPREAD_MIN_EMS: f32 = 18.0;
/// Pause after the last resize event before laying out again.
const RESIZE_SETTLE: Duration = Duration::from_millis(180);
/// Font size step for bigger / smaller text.
const SIZE_STEP: f32 = 2.0;
/// Scroll container id for scrolling mode.
const SCROLL_ID: &str = "reader-scroll";
/// Space above the first section in scrolling view.
const SCROLL_TOP: f32 = 24.0;
/// Space between sections in continuous scrolling.
const SECTION_GAP: f32 = 56.0;
/// Room left above the target of a jump in continuous scrolling.
const JUMP_MARGIN: f32 = 16.0;

/// Pause between steps while a drag past the edge scrolls the view.
const DRAG_SCROLL_STEP: Duration = Duration::from_millis(30);
/// Highlight of selected text: a tint that stays readable on every theme.
const SELECTION: Color = Color::from_rgba(0.18, 0.48, 0.96, 0.32);

/// Line spacing presets: label and multiple.
pub const LINE_SPACINGS: [(&str, f32); 3] = [("Compact", 1.25), ("Normal", 1.45), ("Relaxed", 1.7)];

/// Settings for a new reader window.
pub fn window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(1100.0, 780.0),
        min_size: Some(Size::new(520.0, 420.0)),
        decorations: has_native_traffic_lights(),
        transparent: cfg!(target_os = "macos"),
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..window::Settings::default()
    }
}

/// Page and text colors of a reader theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Page background.
    pub background: Color,
    /// Body text.
    pub text: Color,
    /// Chrome and secondary text.
    pub secondary: Color,
    /// Whether the page is dark (selects the dark control theme).
    pub dark: bool,
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

/// The colors of `theme`; `Auto` follows the system appearance.
pub fn palette(theme: ReaderTheme, dark_mode: bool) -> Palette {
    let theme = match theme {
        ReaderTheme::Auto if dark_mode => ReaderTheme::Night,
        ReaderTheme::Auto => ReaderTheme::White,
        t => t,
    };
    let (background, text, dark) = match theme {
        ReaderTheme::Auto | ReaderTheme::White => (
            Color::from_rgb8(0xFF, 0xFF, 0xFF),
            Color::from_rgb8(0x1D, 0x1D, 0x1F),
            false,
        ),
        ReaderTheme::Paper => (
            Color::from_rgb8(0xF7, 0xF4, 0xEE),
            Color::from_rgb8(0x2B, 0x28, 0x24),
            false,
        ),
        ReaderTheme::Sepia => (
            Color::from_rgb8(0xF3, 0xE7, 0xCF),
            Color::from_rgb8(0x5B, 0x46, 0x36),
            false,
        ),
        ReaderTheme::Gray => (
            Color::from_rgb8(0x4A, 0x4A, 0x4E),
            Color::from_rgb8(0xE8, 0xE8, 0xE8),
            true,
        ),
        ReaderTheme::Night => (
            Color::from_rgb8(0x14, 0x14, 0x15),
            Color::from_rgb8(0xCF, 0xCF, 0xCF),
            true,
        ),
    };
    Palette {
        background,
        text,
        secondary: mix(text, background, 0.45),
        dark,
    }
}

/// A floating panel of the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// Table of contents.
    Contents,
    /// Themes and typography.
    Appearance,
    /// Search in the book.
    Search,
}

/// Loading state of the book's content.
#[derive(Debug, Clone)]
pub enum Document {
    /// Being parsed.
    Loading,
    /// Ready for layout.
    Ready(Arc<folio_layout::Book>),
    /// Could not be opened.
    Failed(String),
}

/// What the current layouts were made for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LayoutKey {
    column: Size,
    typography: Typography,
}

/// Reader messages.
#[derive(Debug, Clone)]
pub enum Message {
    Loaded(Result<Arc<folio_layout::Book>, String>),
    Laid(u64, Arc<ChapterLayout>),
    Resized(Size),
    ResizeSettled(u64),
    Next,
    Previous,
    GoTo(Locator),
    /// The pointer pressed, dragged or released on a page.
    Pointer(Pointer),
    /// Scrolls one step further while a selection is dragged past the edge.
    DragScroll,
    Copy,
    /// Looks up the selected word in the dictionaries.
    LookUp,
    /// What the dictionaries said about a text.
    LookedUp(String, Arc<look_up::Found>),
    CloseLookUp,
    /// Searches the web for the meaning of a text.
    SearchWeb(String),
    SelectSection,
    ClearSelection,
    /// Highlights, notes, bookmarks and search.
    Notes(NotesMessage),
    SearchFound(u64, Arc<Vec<folio_layout::search::Match>>),
    CloseImage,
    TogglePanel(Panel),
    ClosePanel,
    Slide(f32),
    SlideReleased,
    Scrolled(f32),
    RestoreScroll,
    SetTheme(ReaderTheme),
    SetFont(&'static str),
    Bigger,
    Smaller,
    SetLineSpacing(f32),
    SetJustify(bool),
    SetScrolling(bool),
    SetContinuous(bool),
    SetFitWidth(bool),
    SetTwoPages(bool),
    /// Something only PDFs do.
    Pdf(PdfMessage),
    /// Read Aloud.
    Aloud(AloudMessage),
    /// Scrolls the scrolling view by this many pixels (negative is up).
    ScrollBy(f32),
    // Window chrome, handled by the application with this window's id.
    Drag,
    ToggleMaximize,
    TrafficLight(TrafficLight),
    ResizeWindow(window::Direction),
    Close,
    ToggleFullscreen,
    ShowLibrary,
    ExportNotes(folio_core::export::Format),
}

/// A change to the book's annotations, to be stored.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Save(Box<Annotation>),
    Delete(AnnotationId),
}

/// What the application must do after a reader update.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Work for the reader.
    pub task: Option<Task<Message>>,
    /// The reading position changed and should be saved.
    pub moved: bool,
    /// Shared reader settings changed: save them and re-lay out other readers.
    pub settings_changed: bool,
    /// A window action for this reader's window.
    pub window: Option<Message>,
    /// The end of the book was just reached.
    pub finished: bool,
    /// Annotation changes to store, in order.
    pub edits: Vec<Edit>,
    /// A text to look up in the dictionaries.
    pub look_up: Option<String>,
    /// Something to say, or to stop saying.
    pub speech: Option<Speech>,
}

impl Outcome {
    fn task(task: Task<Message>) -> Self {
        Self {
            task: Some(task),
            ..Self::default()
        }
    }
}

/// An open book.
#[derive(Debug)]
pub struct Reader {
    /// The library record.
    pub book: Book,
    /// Parsed content.
    pub document: Document,
    /// Current position.
    pub location: Locator,
    /// The view of a PDF; `None` for books.
    pdf: Option<PdfView>,
    /// Per-chapter layouts for the current key; `None` until laid out.
    layouts: Vec<Option<Arc<ChapterLayout>>>,
    key: Option<LayoutKey>,
    generation: Arc<AtomicU64>,
    /// Window size.
    pub size: Size,
    resize_ticket: u64,
    /// Open floating panel.
    pub panel: Option<Panel>,
    /// Progress shown while the slider is dragged.
    pub slider: Option<f32>,
    /// Whether the window has focus.
    pub focused: bool,
    /// Restore the scroll position once the current chapter is laid out.
    scroll_pending: bool,
    /// Scroll offset of the scrolling view.
    scroll_offset: f32,
    selection: Option<Selection>,
    drag: Option<Drag>,
    notes: Notes,
    /// The end was reached, now or when the book was last read.
    reached_end: bool,
    /// The image shown enlarged, and its size in pixels.
    image: Option<(iced::widget::image::Handle, Size)>,
    /// The Look Up popover.
    look_up: Option<look_up::LookUp>,
    /// Read Aloud, while it is in use.
    aloud: Option<Aloud>,
}

impl Reader {
    /// A reader for `book`, starting where it was left.
    pub fn new(book: Book) -> Self {
        let location = book
            .location
            .as_deref()
            .and_then(|l| l.parse().ok())
            .unwrap_or_default();
        let reached_end = book.is_finished() || book.progress.is_some_and(|p| p >= 1.0);
        let pdf = matches!(book.kind, folio_core::Kind::Pdf | folio_core::Kind::Comic).then(|| {
            PdfView::new(
                book.location.as_deref(),
                book.kind == folio_core::Kind::Comic,
            )
        });
        Self {
            book,
            pdf,
            reached_end,
            document: Document::Loading,
            location,
            layouts: Vec::new(),
            key: None,
            generation: Arc::new(AtomicU64::new(0)),
            size: window_settings().size,
            resize_ticket: 0,
            panel: None,
            slider: None,
            focused: true,
            scroll_pending: true,
            scroll_offset: 0.0,
            selection: None,
            drag: None,
            notes: Notes::default(),
            image: None,
            look_up: None,
            aloud: None,
        }
    }

    /// The same reader with the book's stored annotations.
    #[must_use]
    pub fn with_annotations(mut self, annotations: Vec<Annotation>) -> Self {
        self.notes = Notes::new(annotations);
        if self.is_comic() {
            self.notes.show_pages();
        }
        self
    }

    /// Parses the book in the background.
    pub fn load(&mut self) -> Task<Message> {
        let path = self.book.path.clone();
        if let Some(pdf) = &mut self.pdf {
            pdf.resize(self.size);
            return pdf.open(path);
        }
        Task::perform(
            crate::app::blocking(move || {
                folio_layout::Book::open(&path)
                    .map(Arc::new)
                    .map_err(|e| e.to_string())
            }),
            Message::Loaded,
        )
    }

    /// The parsed book, if ready.
    pub fn document(&self) -> Option<&Arc<folio_layout::Book>> {
        match &self.document {
            Document::Ready(doc) => Some(doc),
            _ => None,
        }
    }

    /// Reading progress at the current position: 100% once the last page shows.
    pub fn progress(&self, settings: &ReaderSettings) -> f32 {
        if let Some(pdf) = &self.pdf {
            return pdf.progress();
        }
        let Some(doc) = self.document() else {
            return 0.0;
        };
        if settings.mode == ReadingMode::Paged
            && let Some(total) = self.total_pages()
            && let Some(first) = self.first_shown_global(settings)
            && first + self.step(settings) >= total
        {
            return 1.0;
        }
        if settings.mode == ReadingMode::Scroll && self.scrolled_to_end(settings) {
            return 1.0;
        }
        doc.progress(self.location)
    }

    /// The position to store in the library.
    pub fn stored_location(&self) -> Option<String> {
        match &self.pdf {
            Some(pdf) => pdf.location(),
            None => Some(self.location.to_string()),
        }
    }

    /// Whether the end of the last section is on screen in scrolling view.
    fn scrolled_to_end(&self, settings: &ReaderSettings) -> bool {
        let last = self.layouts.len().saturating_sub(1);
        let Some(Some(layout)) = self.layouts.last() else {
            return false;
        };
        let top = if self.continuous(settings) {
            self.section_tops()[last]
        } else {
            SCROLL_TOP
        };
        let visible = self.size.height - TOOLBAR - FOOTER;
        self.location.chapter == last
            && !self.scroll_pending
            && self.scroll_offset > 0.0
            && self.scroll_offset + visible >= top + layout.height
    }

    fn typography(settings: &ReaderSettings) -> Typography {
        Typography {
            font: fonts::resolve(&settings.font).1,
            size: settings.font_size,
            line_height: settings.line_spacing,
            justify: settings.justify,
            ..Typography::default()
        }
    }

    /// Whether two pages are shown side by side: in a wide window, and only while
    /// each column still holds a comfortable line (about 40 characters) at the
    /// current text size.
    pub fn spread(&self, settings: &ReaderSettings) -> bool {
        let column = (self.size.width - 2.0 * self.padding() - GUTTER) / 2.0;
        settings.two_pages
            && settings.mode == ReadingMode::Paged
            && self.size.width >= SPREAD_MIN_WIDTH
            && column.min(Self::max_column(settings)) >= settings.font_size * SPREAD_MIN_EMS
    }

    /// The widest text column: a comfortable reading width, or the whole window
    /// when Fit Window Width is on.
    fn max_column(settings: &ReaderSettings) -> f32 {
        if settings.fit_width {
            f32::INFINITY
        } else {
            MAX_COLUMN
        }
    }

    /// Horizontal page padding for the window width.
    fn padding(&self) -> f32 {
        (self.size.width * 0.07).clamp(44.0, 110.0)
    }

    fn column(&self, settings: &ReaderSettings) -> Size {
        let pad = self.padding();
        let width = if self.spread(settings) {
            (self.size.width - 2.0 * pad - GUTTER) / 2.0
        } else {
            self.size.width - 2.0 * pad
        };
        let height = if settings.mode == ReadingMode::Scroll {
            f32::INFINITY
        } else {
            (self.size.height - TOOLBAR - FOOTER - 24.0)
                .max(120.0)
                .floor()
        };
        Size::new(
            width.clamp(200.0, Self::max_column(settings)).floor(),
            height,
        )
    }

    /// The layout of the current chapter, if ready.
    fn current(&self) -> Option<&Arc<ChapterLayout>> {
        self.layouts.get(self.location.chapter)?.as_ref()
    }

    fn all_laid_out(&self) -> bool {
        !self.layouts.is_empty() && self.layouts.iter().all(Option::is_some)
    }

    /// Whether the whole book scrolls as one: continuous scrolling is on and every
    /// section is laid out. Until then the current section shows on its own.
    fn continuous(&self, settings: &ReaderSettings) -> bool {
        settings.mode == ReadingMode::Scroll && settings.continuous && self.all_laid_out()
    }

    /// The top of each section in the continuous scrolling view, in order.
    fn section_tops(&self) -> Vec<f32> {
        let mut top = SCROLL_TOP;
        self.layouts
            .iter()
            .map(|layout| {
                let this = top;
                top += layout.as_ref().map_or(0.0, |l| l.height) + SECTION_GAP;
                this
            })
            .collect()
    }

    /// The book position at the top of the scrolling view, `offset` pixels down.
    /// The inverse of `offset_of`.
    fn locator_at_offset(&self, offset: f32, settings: &ReaderSettings) -> Option<Locator> {
        if self.continuous(settings) {
            // Mirrors `offset_of`: the place is read just below the jump margin.
            let offset = offset + JUMP_MARGIN;
            let tops = self.section_tops();
            // The last section that starts above the middle of the gap before it.
            let chapter = tops
                .iter()
                .rposition(|&top| top - SECTION_GAP / 2.0 <= offset)
                .unwrap_or(0);
            let layout = self.layouts.get(chapter)?.as_ref()?;
            Some(layout.locator_at((offset - tops[chapter]).max(0.0)))
        } else {
            Some(self.current()?.locator_at((offset - SCROLL_TOP).max(0.0)))
        }
    }

    /// The scroll offset that shows `locator` at the top of the scrolling view.
    fn offset_of(&self, locator: Locator, settings: &ReaderSettings) -> Option<f32> {
        let layout = self.layouts.get(locator.chapter)?.as_ref()?;
        if self.continuous(settings) {
            // A little room above, so a heading does not sit against the toolbar.
            let y = self.section_tops()[locator.chapter] + layout.y_of(locator);
            Some((y - JUMP_MARGIN).max(0.0))
        } else {
            Some(layout.y_of(locator))
        }
    }

    /// Lays the book out again if the window or typography changed.
    pub fn relayout(&mut self, settings: &ReaderSettings) -> Task<Message> {
        if self.pdf.is_some() {
            self.refresh_pdf(settings);
            return Task::none();
        }
        let Some(doc) = self.document().cloned() else {
            return Task::none();
        };
        let key = LayoutKey {
            column: self.column(settings),
            typography: Self::typography(settings),
        };
        if self.key == Some(key) {
            return Task::none();
        }
        self.key = Some(key);
        self.scroll_pending = true;
        self.layouts = vec![None; doc.chapters.len()];
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = Arc::clone(&self.generation);
        let start = self
            .location
            .chapter
            .min(doc.chapters.len().saturating_sub(1));
        let (sender, receiver) = mpsc::unbounded();

        std::thread::spawn(move || {
            let count = doc.chapters.len();
            // The current chapter first, then outwards.
            let order = std::iter::once(start).chain((1..count).flat_map(|d| {
                [
                    start.checked_add(d).filter(|c| *c < count),
                    start.checked_sub(d),
                ]
                .into_iter()
                .flatten()
            }));
            for chapter in order {
                if latest.load(Ordering::SeqCst) != generation {
                    return;
                }
                let laid = folio_layout::layout(&doc, chapter, &key.typography, key.column);
                if sender.unbounded_send((generation, Arc::new(laid))).is_err() {
                    return;
                }
            }
        });
        Task::run(receiver, |(generation, laid)| {
            Message::Laid(generation, laid)
        })
    }

    /// The (page index, page count) shown for the current position, book-wide when
    /// every chapter is laid out.
    pub fn page_numbers(&self) -> Option<(usize, usize)> {
        let current = self.current()?;
        let page = current.page_of(self.location);
        if !self.all_laid_out() {
            return None;
        }
        let before: usize = self.layouts[..self.location.chapter]
            .iter()
            .flatten()
            .map(|l| l.pages.len())
            .sum();
        let total = self.layouts.iter().flatten().map(|l| l.pages.len()).sum();
        Some((before + page, total))
    }

    fn step(&self, settings: &ReaderSettings) -> usize {
        if self.spread(settings) { 2 } else { 1 }
    }

    /// The number of pages in the book, once every chapter is laid out.
    fn total_pages(&self) -> Option<usize> {
        self.all_laid_out()
            .then(|| self.layouts.iter().flatten().map(|l| l.pages.len()).sum())
    }

    /// The book-wide index of the first page on screen, once every chapter is laid
    /// out. Spreads pair book-wide pages, so a short section shares its spread
    /// with the next one instead of leaving the right page blank.
    fn first_shown_global(&self, settings: &ReaderSettings) -> Option<usize> {
        let (page, _) = self.page_numbers()?;
        Some(page - page % self.step(settings))
    }

    /// The chapter layout and page index of book-wide page `index`.
    fn page_at_global(&self, mut index: usize) -> Option<(&Arc<ChapterLayout>, usize)> {
        for layout in self.layouts.iter().flatten() {
            if index < layout.pages.len() {
                return Some((layout, index));
            }
            index -= layout.pages.len();
        }
        None
    }

    /// Moves to book-wide page `index`, if it exists.
    fn show_global(&mut self, index: usize) -> bool {
        match self.page_at_global(index) {
            Some((layout, page)) => {
                self.location = layout.pages[page].start;
                true
            }
            None => false,
        }
    }

    fn first_shown(&self, layout: &ChapterLayout, settings: &ReaderSettings) -> usize {
        let page = layout.page_of(self.location);
        page - page % self.step(settings)
    }

    fn next(&mut self, settings: &ReaderSettings) -> bool {
        if let Some(first) = self.first_shown_global(settings) {
            return self.show_global(first + self.step(settings));
        }
        let Some(layout) = self.current().cloned() else {
            return false;
        };
        let next = self.first_shown(&layout, settings) + self.step(settings);
        if let Some(page) = layout.pages.get(next) {
            self.location = page.start;
        } else if self.location.chapter + 1 < self.layouts.len() {
            self.location = Locator::chapter(self.location.chapter + 1);
        } else {
            return false;
        }
        true
    }

    fn previous(&mut self, settings: &ReaderSettings) -> bool {
        if let Some(first) = self.first_shown_global(settings) {
            return first
                .checked_sub(self.step(settings))
                .is_some_and(|index| self.show_global(index));
        }
        let Some(layout) = self.current().cloned() else {
            return false;
        };
        let first = self.first_shown(&layout, settings);
        if first > 0 {
            self.location = layout.pages[first - self.step(settings)].start;
        } else if let Some(chapter) = self.location.chapter.checked_sub(1) {
            self.location = match self.layouts.get(chapter).cloned().flatten() {
                Some(prev) => {
                    let last = prev.pages.len() - 1;
                    prev.pages[last - last % self.step(settings)].start
                }
                None => Locator::chapter(chapter),
            };
        } else {
            return false;
        }
        true
    }

    /// Moves to `locator`, snapping to the start of its page when laid out.
    fn go_to(&mut self, locator: Locator, settings: &ReaderSettings) -> Task<Message> {
        if let Some(pdf) = &mut self.pdf {
            pdf.go_to(locator);
            return Task::none();
        }
        self.location = locator;
        if settings.mode == ReadingMode::Scroll {
            self.scroll_pending = true;
            return Self::schedule_restore();
        }
        if let Some(layout) = self.current() {
            self.location = layout.pages[layout.page_of(locator)].start;
        }
        Task::none()
    }

    /// The pages on screen, left to right: book-wide pages once everything is laid
    /// out; until then, the current chapter's.
    fn shown_pages(&self, settings: &ReaderSettings) -> [Option<(&Arc<ChapterLayout>, usize)>; 2] {
        if let Some(first) = self.first_shown_global(settings) {
            [self.page_at_global(first), self.page_at_global(first + 1)]
        } else if let Some(layout) = self.current() {
            let first = self.first_shown(layout, settings);
            [first, first + 1].map(|i| (i < layout.pages.len()).then_some((layout, i)))
        } else {
            [None, None]
        }
    }

    /// The text position under the dragged pointer. The pressed page tells where
    /// it is in the window, and from that where every other page is; pointers
    /// outside the pages find the nearest text.
    fn position_under(&self, drag: &Drag, settings: &ReaderSettings) -> Option<Locator> {
        let (pointer, press) = (drag.pointer, &drag.press);
        if let Some(pdf) = &self.pdf {
            let bottom = (self.size.height - FOOTER).max(TOOLBAR);
            let y = pointer.y.clamp(TOOLBAR, bottom) - TOOLBAR;
            return pdf.locator_at(Point::new(pointer.x, y));
        }
        if settings.mode == ReadingMode::Scroll {
            let bottom = (self.size.height - FOOTER).max(TOOLBAR);
            let y = pointer.y.clamp(TOOLBAR, bottom) + self.scroll_offset;
            let x = pointer.x - press.origin.x;
            if !self.continuous(settings) {
                let layout = self.layouts.get(press.at.chapter)?.as_ref()?;
                return layout.position_at(Point::new(x, y - press.origin.y));
            }
            let tops = self.section_tops();
            let shift = press.origin.y - tops.get(press.at.chapter)?;
            let chapter = tops
                .iter()
                .rposition(|top| top + shift - SECTION_GAP / 2.0 <= y)
                .unwrap_or(0);
            let layout = self.layouts.get(chapter)?.as_ref()?;
            return layout.position_at(Point::new(x, y - shift - tops[chapter]));
        }
        let shown = self.shown_pages(settings);
        let pressed = shown.iter().position(|page| {
            page.is_some_and(|(l, i)| l.chapter == press.at.chapter && i == press.page)
        })?;
        let stride = self.column(settings).width + GUTTER;
        let left = press.origin.x - if pressed == 1 { stride } else { 0.0 };
        let second =
            self.spread(settings) && shown[1].is_some() && pointer.x > left + stride - GUTTER / 2.0;
        let (layout, index) = shown[usize::from(second)]?;
        let page = layout.pages.get(index)?;
        let last = (page.bottom - 0.5).max(page.top);
        layout.position_at(Point::new(
            pointer.x - left - if second { stride } else { 0.0 },
            (pointer.y - press.origin.y + page.top).clamp(page.top, last),
        ))
    }

    /// Extends the selection to the dragged pointer.
    fn extend_selection(&mut self, settings: &ReaderSettings) {
        if let Some(drag) = &self.drag
            && drag.moved
            && let Some(at) = self.position_under(drag, settings)
            && let Document::Ready(doc) = &self.document
            && let Some(selection) = &mut self.selection
        {
            drag.extend(selection, doc, at);
        }
    }

    /// How far to scroll for a drag past the top or bottom edge, faster further out.
    fn drag_scroll(&self, settings: &ReaderSettings) -> Option<f32> {
        let drag = self.drag.as_ref().filter(|d| d.moved)?;
        let bottom = self.size.height - FOOTER;
        let past = if drag.pointer.y < TOOLBAR {
            drag.pointer.y - TOOLBAR
        } else {
            (drag.pointer.y - bottom).max(0.0)
        };
        let scrolls = self.pdf.is_some() || settings.mode == ReadingMode::Scroll;
        (scrolls && past != 0.0).then(|| past.signum() * (past.abs() * 0.5).clamp(3.0, 40.0))
    }

    /// Where a press is in the window: inside the scroll view its position moves
    /// with the content.
    fn window_position(&mut self, press: &Press, settings: &ReaderSettings) -> Point {
        if settings.mode == ReadingMode::Scroll && self.pdf.is_none() {
            self.scroll_offset = press.viewport.y - TOOLBAR;
            Point::new(press.position.x, press.position.y - self.scroll_offset)
        } else {
            press.position
        }
    }

    fn pointer(&mut self, pointer: Pointer, settings: &ReaderSettings) -> Option<Task<Message>> {
        let doc = Arc::clone(self.document()?);
        match pointer {
            Pointer::Press(press) => {
                let from = self.window_position(&press, settings);
                self.notes.bar = None;
                self.look_up = None;
                let (drag, selection) = Drag::start(press, from, &doc, self.selection);
                self.drag = Some(drag);
                self.selection = Some(selection);
            }
            Pointer::Drag(position) => {
                self.drag.as_mut()?.move_to(position);
                self.extend_selection(settings);
                if self.drag_scroll(settings).is_some() && !self.drag.as_ref()?.scrolling {
                    self.drag.as_mut()?.scrolling = true;
                    return Some(Task::done(Message::DragScroll));
                }
            }
            Pointer::Release => {
                let drag = self.drag.take()?;
                let (pointer, position) = (drag.pointer, drag.press.at);
                let clicked = drag.is_click().then_some(position);
                match drag.click() {
                    Some(Click::Follow(link)) => return self.follow(&link, settings),
                    Some(Click::ZoomImage(at)) => {
                        let block = doc.chapters.get(at.chapter)?.content.blocks.get(at.block)?;
                        if let BlockKind::Image { path, .. } = &block.kind {
                            let picture = doc.pictures.get(path)?;
                            #[allow(clippy::cast_precision_loss)]
                            let size = Size::new(picture.width as f32, picture.height as f32);
                            self.image = Some((picture.handle.clone(), size));
                        }
                    }
                    None => self.open_bar(pointer, clicked),
                }
            }
            Pointer::Menu(press) => {
                let position = self.window_position(&press, settings);
                self.open_menu(position, press.at);
            }
        }
        None
    }

    fn follow(&mut self, link: &Link, settings: &ReaderSettings) -> Option<Task<Message>> {
        if let Link::External(url) = link {
            if link.is_followable() {
                open_externally(url.clone());
            }
            return None;
        }
        let target = self.document()?.resolve(link)?;
        Some(self.go_to(target, settings))
    }

    /// The selected text, ready for the clipboard.
    fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection?.range()?;
        let text = self.document()?.text_between(start, end);
        (!text.is_empty()).then_some(text)
    }

    /// Restores the scroll position after the next frame, once the scroll view
    /// shows the chapter's content.
    fn schedule_restore() -> Task<Message> {
        Task::perform(
            crate::app::blocking(|| std::thread::sleep(Duration::from_millis(60))),
            |()| Message::RestoreScroll,
        )
    }

    fn restore_scroll(&mut self, settings: &ReaderSettings) -> Task<Message> {
        let Some(y) = self.offset_of(self.location, settings) else {
            return Task::none();
        };
        self.scroll_pending = false;
        iced::widget::operation::scroll_to(SCROLL_ID, scrollable::AbsoluteOffset { x: 0.0, y })
    }

    /// Handles a reader message. `settings` are shared by all readers.
    pub fn update(&mut self, message: Message, settings: &mut ReaderSettings) -> Outcome {
        let before = self.location;
        let mut outcome = Outcome::default();
        if self.pdf.is_some() {
            if let Some(message) = self.update_pdf(message, settings, &mut outcome) {
                self.update_book(message, settings, &mut outcome);
            }
            self.refresh_pdf(settings);
        } else {
            self.update_book(message, settings, &mut outcome);
        }
        self.conclude(before, settings, &mut outcome);
        outcome
    }

    #[allow(clippy::too_many_lines)] // one arm per message
    fn update_book(
        &mut self,
        message: Message,
        settings: &mut ReaderSettings,
        outcome: &mut Outcome,
    ) {
        match message {
            Message::Loaded(Ok(doc)) => {
                let count = doc.chapters.len();
                if self.location.chapter >= count {
                    self.location = Locator::default();
                }
                let moved = self.notes.place(&doc);
                outcome
                    .edits
                    .extend(moved.into_iter().map(|a| Edit::Save(Box::new(a))));
                self.document = Document::Ready(doc);
                outcome.task = Some(self.relayout(settings));
            }
            Message::Loaded(Err(error)) => self.document = Document::Failed(error),
            Message::Laid(generation, laid) => {
                if generation == self.generation.load(Ordering::SeqCst)
                    && let Some(slot) = self.layouts.get_mut(laid.chapter)
                {
                    let chapter = laid.chapter;
                    *slot = Some(laid);
                    if self.continuous(settings) {
                        // The whole book just became available: it replaces the
                        // section shown so far, at the same spot.
                        self.scroll_pending = true;
                        outcome.task = Some(Self::schedule_restore());
                    } else if chapter == self.location.chapter
                        && settings.mode == ReadingMode::Scroll
                        && self.scroll_pending
                    {
                        outcome.task = Some(Self::schedule_restore());
                    }
                }
            }
            Message::Resized(size) => {
                self.size = size;
                // The text they point at moves.
                self.notes.bar = None;
                self.look_up = None;
                self.resize_ticket += 1;
                let ticket = self.resize_ticket;
                outcome.task = Some(Task::perform(
                    crate::app::blocking(|| std::thread::sleep(RESIZE_SETTLE)),
                    move |()| Message::ResizeSettled(ticket),
                ));
            }
            Message::ResizeSettled(ticket) => {
                if ticket == self.resize_ticket {
                    outcome.task = Some(self.relayout(settings));
                }
            }
            Message::Next => {
                if settings.mode == ReadingMode::Paged {
                    self.next(settings);
                } else if self.location.chapter + 1 < self.layouts.len() {
                    outcome.task =
                        Some(self.go_to(Locator::chapter(self.location.chapter + 1), settings));
                }
            }
            Message::Previous => {
                if settings.mode == ReadingMode::Paged {
                    self.previous(settings);
                } else if let Some(chapter) = self.location.chapter.checked_sub(1) {
                    outcome.task = Some(self.go_to(Locator::chapter(chapter), settings));
                }
            }
            Message::GoTo(locator) => {
                self.panel = None;
                outcome.task = Some(self.go_to(locator, settings));
            }
            Message::Pointer(pointer) => outcome.task = self.pointer(pointer, settings),
            Message::DragScroll => {
                let step = self.drag_scroll(settings);
                if let Some(dy) = step {
                    outcome.task = Some(Task::batch([
                        iced::widget::operation::scroll_by(
                            SCROLL_ID,
                            scrollable::AbsoluteOffset { x: 0.0, y: dy },
                        ),
                        Task::perform(
                            crate::app::blocking(|| std::thread::sleep(DRAG_SCROLL_STEP)),
                            |()| Message::DragScroll,
                        ),
                    ]));
                } else if let Some(drag) = &mut self.drag {
                    drag.scrolling = false;
                }
            }
            Message::Copy => {
                outcome.task = self.text_to_copy().map(iced::clipboard::write);
                self.notes.bar = None;
            }
            Message::Aloud(message) => self.update_aloud(message, settings, outcome),
            Message::LookUp => self.start_look_up(outcome),
            Message::LookedUp(asked, found) => self.looked_up(&asked, found),
            Message::CloseLookUp => self.look_up = None,
            Message::SearchWeb(asked) => {
                self.look_up = None;
                open_externally(look_up::web_search(&asked));
            }
            Message::SelectSection => {
                self.notes.bar = None;
                let chapter = self.location.chapter;
                if let Some(blocks) = self
                    .document()
                    .and_then(|d| d.chapters.get(chapter))
                    .map(|c| &c.content.blocks)
                    && let Some(last) = blocks.last()
                {
                    let end = Locator {
                        chapter,
                        block: blocks.len() - 1,
                        offset: last.len(),
                    };
                    self.selection = Some(Selection::new(Locator::chapter(chapter), end));
                }
            }
            Message::Notes(message) => self.update_notes(message, settings, outcome),
            Message::SearchFound(ticket, found) => self.search_found(ticket, found),
            Message::ClearSelection => self.selection = None,
            Message::CloseImage => self.image = None,
            Message::TogglePanel(panel) => {
                self.notes.bar = None;
                self.look_up = None;
                self.panel = (self.panel != Some(panel)).then_some(panel);
            }
            Message::ClosePanel => self.panel = None,
            Message::Slide(value) => self.slider = Some(value),
            Message::SlideReleased => {
                if let (Some(value), Some(doc)) = (self.slider.take(), self.document().cloned()) {
                    outcome.task = Some(self.go_to(doc.at_progress(value), settings));
                }
            }
            Message::RestoreScroll => {
                if self.scroll_pending {
                    outcome.task = Some(self.restore_scroll(settings));
                }
            }
            Message::Scrolled(offset) => {
                self.scroll_offset = offset;
                // The text moved under the pointer.
                self.extend_selection(settings);
                if !self.scroll_pending
                    && let Some(locator) = self.locator_at_offset(offset, settings)
                {
                    self.location = locator;
                }
            }
            Message::SetTheme(theme) => {
                settings.theme = theme;
                outcome.settings_changed = true;
            }
            Message::SetFont(name) => {
                name.clone_into(&mut settings.font);
                outcome.settings_changed = true;
            }
            Message::Bigger | Message::Smaller => {
                let delta = if matches!(message, Message::Bigger) {
                    SIZE_STEP
                } else {
                    -SIZE_STEP
                };
                let size = (settings.font_size + delta).clamp(
                    *ReaderSettings::FONT_SIZES.start(),
                    *ReaderSettings::FONT_SIZES.end(),
                );
                if (size - settings.font_size).abs() > f32::EPSILON {
                    settings.font_size = size;
                    outcome.settings_changed = true;
                }
            }
            Message::SetLineSpacing(spacing) => {
                settings.line_spacing = spacing;
                outcome.settings_changed = true;
            }
            Message::SetJustify(justify) => {
                settings.justify = justify;
                outcome.settings_changed = true;
            }
            Message::SetScrolling(scrolling) => {
                settings.mode = if scrolling {
                    ReadingMode::Scroll
                } else {
                    ReadingMode::Paged
                };
                outcome.settings_changed = true;
            }
            Message::SetTwoPages(two) => {
                settings.two_pages = two;
                outcome.settings_changed = true;
            }
            Message::SetFitWidth(fit) => {
                settings.fit_width = fit;
                outcome.settings_changed = true;
            }
            Message::SetContinuous(continuous) => {
                settings.continuous = continuous;
                outcome.settings_changed = true;
                // Same layouts, different view: stay at the same spot.
                self.scroll_pending = true;
                outcome.task = Some(Self::schedule_restore());
            }
            Message::ScrollBy(dy) => {
                outcome.task = Some(iced::widget::operation::scroll_by(
                    SCROLL_ID,
                    scrollable::AbsoluteOffset { x: 0.0, y: dy },
                ));
            }
            Message::Drag
            | Message::ToggleMaximize
            | Message::TrafficLight(_)
            | Message::ResizeWindow(_)
            | Message::Close
            | Message::ToggleFullscreen
            | Message::ShowLibrary
            | Message::ExportNotes(_) => outcome.window = Some(message),
            Message::Pdf(_) => {}
        }
        if outcome.settings_changed {
            let relayout = self.relayout(settings);
            outcome.task = Some(match outcome.task.take() {
                Some(task) => Task::batch([task, relayout]),
                None => relayout,
            });
        }
    }

    /// Works out what follows from a change of the position.
    fn conclude(&mut self, before: Locator, settings: &ReaderSettings, outcome: &mut Outcome) {
        outcome.moved = self.location != before;
        if outcome.moved {
            self.notes.bar = None;
            self.look_up = None;
        }
        // The last page finishes the book: once, so that it can be marked unread
        // again, and anew when the book is read again.
        let progress = self.progress(settings);
        if progress >= 1.0 && !self.reached_end {
            self.reached_end = true;
            outcome.finished = true;
        } else if outcome.moved && progress < 0.95 {
            self.reached_end = false;
        }
    }

    /// Re-lays out after another reader changed the shared settings.
    pub fn settings_changed(&mut self, settings: &ReaderSettings) -> Outcome {
        Outcome::task(self.relayout(settings))
    }

    /// Maps a key press to a reader message.
    #[allow(clippy::too_many_lines)] // one arm per key
    pub fn shortcut(&self, event: &keyboard::Event, settings: &ReaderSettings) -> Option<Message> {
        use keyboard::key::Named;
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
            return None;
        };
        // Typing in a text field leaves only a few keys for the reader.
        if let Some(editing) = self.typing() {
            return match key.as_ref() {
                keyboard::Key::Named(Named::Escape) if editing => {
                    Some(Message::Notes(NotesMessage::SaveNote))
                }
                keyboard::Key::Named(Named::Escape) => Some(Message::ClosePanel),
                keyboard::Key::Character("g" | "G") if modifiers.command() && !editing => {
                    Some(Message::Notes(NotesMessage::Find(!modifiers.shift())))
                }
                keyboard::Key::Character("w") if modifiers.command() && !editing => {
                    Some(Message::Close)
                }
                _ => None,
            };
        }
        let paged = settings.mode == ReadingMode::Paged && self.pdf.is_none();
        // A screenful, less a couple of lines so the reader keeps their place.
        let line = settings.font_size * settings.line_spacing;
        let screen = (self.size.height - TOOLBAR - FOOTER - 2.0 * line).max(line);
        match key.as_ref() {
            keyboard::Key::Named(Named::Space) if !paged => {
                Some(Message::ScrollBy(if modifiers.shift() {
                    -screen
                } else {
                    screen
                }))
            }
            keyboard::Key::Named(Named::PageDown) if !paged => Some(Message::ScrollBy(screen)),
            keyboard::Key::Named(Named::PageUp) if !paged => Some(Message::ScrollBy(-screen)),
            keyboard::Key::Named(Named::ArrowDown) if !paged => Some(Message::ScrollBy(3.0 * line)),
            keyboard::Key::Named(Named::ArrowUp) if !paged => Some(Message::ScrollBy(-3.0 * line)),
            keyboard::Key::Named(Named::ArrowRight | Named::ArrowLeft) if !paged => {
                // Comics read right to left turn their pages the other way.
                let backwards = self.pdf.as_ref().is_some_and(PdfView::reads_right_to_left);
                let right = *key == keyboard::Key::Named(Named::ArrowRight);
                Some(if right == backwards {
                    Message::Previous
                } else {
                    Message::Next
                })
            }
            keyboard::Key::Named(Named::Escape) => {
                if self.look_up.is_some() {
                    Some(Message::CloseLookUp)
                } else if self.notes.bar.is_some() {
                    Some(Message::Notes(NotesMessage::CloseBar))
                } else if self.panel.is_some() {
                    Some(Message::ClosePanel)
                } else if self.selection.is_some_and(|s| s.range().is_some()) {
                    Some(Message::ClearSelection)
                } else if self.has_search() {
                    Some(Message::Notes(NotesMessage::ClearSearch))
                } else {
                    None
                }
            }
            keyboard::Key::Named(Named::ArrowRight | Named::PageDown) if paged => {
                Some(Message::Next)
            }
            keyboard::Key::Named(Named::ArrowLeft | Named::PageUp) if paged => {
                Some(Message::Previous)
            }
            keyboard::Key::Named(Named::Space) if paged => Some(if modifiers.shift() {
                Message::Previous
            } else {
                Message::Next
            }),
            keyboard::Key::Named(Named::F11) => Some(Message::ToggleFullscreen),
            keyboard::Key::Character("f") if modifiers.command() && modifiers.control() => {
                Some(Message::ToggleFullscreen)
            }
            keyboard::Key::Character("0") if modifiers.command() && self.pdf.is_some() => {
                Some(Message::Pdf(PdfMessage::SetZoom(pdf::Zoom::Scale(1.0))))
            }
            keyboard::Key::Character("9") if modifiers.command() && self.pdf.is_some() => {
                Some(Message::Pdf(PdfMessage::SetZoom(pdf::Zoom::Page)))
            }
            keyboard::Key::Character("+" | "=") if modifiers.command() => Some(Message::Bigger),
            keyboard::Key::Character("-") if modifiers.command() => Some(Message::Smaller),
            keyboard::Key::Character("t" | "†") if modifiers.command() && modifiers.alt() => {
                Some(Message::TogglePanel(Panel::Contents))
            }
            keyboard::Key::Character("f") if modifiers.command() && !self.is_comic() => {
                Some(Message::Notes(NotesMessage::OpenSearch))
            }
            keyboard::Key::Character("g" | "G") if modifiers.command() => {
                Some(Message::Notes(NotesMessage::Find(!modifiers.shift())))
            }
            keyboard::Key::Character("d") if modifiers.command() => {
                Some(Message::Notes(NotesMessage::ToggleBookmark))
            }
            keyboard::Key::Character("z") if modifiers.command() => {
                Some(Message::Notes(NotesMessage::Undo))
            }
            keyboard::Key::Character("c") if modifiers.command() => Some(Message::Copy),
            keyboard::Key::Character("a") if modifiers.command() => Some(Message::SelectSection),
            keyboard::Key::Character("r" | "R")
                if modifiers.command() && modifiers.shift() && !self.is_comic() =>
            {
                Some(Message::Aloud(AloudMessage::Toggle))
            }
            keyboard::Key::Character("w") if modifiers.command() => Some(Message::Close),
            _ => None,
        }
    }

    /// Whether the book is a comic: pictures without text.
    fn is_comic(&self) -> bool {
        self.pdf.as_ref().is_some_and(PdfView::is_comic)
    }

    /// Window title.
    pub fn title(&self) -> String {
        self.book.title.clone()
    }

    /// Renders the reader window.
    pub fn view<'a>(
        &'a self,
        settings: &'a ReaderSettings,
        dark_mode: bool,
    ) -> Element<'a, Message> {
        let colors = palette(settings.theme, dark_mode);
        let pdf = self.pdf.as_ref().and_then(|pdf| self.pdf_body(pdf));
        let body: Element<'a, Message> = match &self.document {
            Document::Failed(error) if self.pdf.is_some() => {
                centered_note(format!("This PDF can't be opened.\n{error}"), colors)
            }
            _ if pdf.is_some() => pdf.unwrap_or_else(|| space().into()),
            Document::Loading => centered_note("Opening…", colors),
            Document::Failed(error) => {
                centered_note(format!("This book can't be opened.\n{error}"), colors)
            }
            Document::Ready(doc) => match settings.mode {
                ReadingMode::Paged => self.pages(settings, colors),
                ReadingMode::Scroll => self.scrolling(doc, settings, colors),
            },
        };

        let mut screen: Element<'a, Message> = container(column![
            self.toolbar(settings, colors),
            body,
            self.footer(settings, colors),
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(colors.background)),
            ..container::Style::default()
        })
        .into();

        // The popover layer is always present, so opening a panel never resets
        // the scrolling view underneath it.
        let panel = self
            .panel
            .zip(self.document())
            .map(|(panel, doc)| match panel {
                Panel::Contents => self.side_panel(doc),
                Panel::Search => self.search_panel(doc, colors),
                Panel::Appearance => match &self.pdf {
                    Some(pdf) => self.pdf_panel(pdf, settings),
                    None => column![appearance_panel(settings, dark_mode)]
                        .push(self.aloud_settings(settings))
                        .spacing(12)
                        .width(316)
                        .into(),
                },
            });
        let (align, offset) = match self.panel {
            Some(Panel::Appearance | Panel::Search) => (
                Alignment::End,
                Padding {
                    top: 44.0,
                    right: 12.0,
                    bottom: 8.0,
                    ..Padding::ZERO
                },
            ),
            _ => (
                Alignment::Start,
                Padding {
                    top: 44.0,
                    left: if has_native_traffic_lights() {
                        112.0
                    } else {
                        128.0
                    },
                    ..Padding::ZERO
                },
            ),
        };
        screen = popover(screen, panel, align, offset, Message::ClosePanel);
        screen = self.note_layers(screen);
        screen = image_viewer(screen, self.image.clone(), Message::CloseImage);

        if has_native_traffic_lights() {
            screen
        } else {
            resize_frame(screen, Message::ResizeWindow)
        }
    }

    fn toolbar(&self, settings: &ReaderSettings, colors: Palette) -> Element<'_, Message> {
        let leading: Element<'_, Message> = if has_native_traffic_lights() {
            space().width(72).into()
        } else {
            container(traffic_lights(self.focused, Message::TrafficLight))
                .padding(Padding {
                    left: 18.0,
                    right: 14.0,
                    ..Padding::ZERO
                })
                .into()
        };
        let chapter = self
            .document()
            .and_then(|d| {
                d.contents_at(self.location)
                    .map(|i| d.contents[i].title.as_str())
            })
            .unwrap_or_default();
        let title = column![
            text(&self.book.title)
                .size(text_size::BODY)
                .font(ui_font_weight(font::Weight::Semibold))
                .color(colors.text),
            text(chapter)
                .size(text_size::FOOTNOTE + 1.0)
                .font(ui_font())
                .color(colors.secondary),
        ]
        .align_x(Alignment::Center)
        .spacing(1);

        let bar = row![
            leading,
            chrome_button(Icon::Library, colors, Message::ShowLibrary),
            chrome_button(Icon::List, colors, Message::TogglePanel(Panel::Contents)),
            container(title).center_x(Length::Fill).clip(true),
            (!self.is_comic()).then(|| chrome_button(
                Icon::Speaker,
                Palette {
                    secondary: if self.aloud.is_some() {
                        colors.text
                    } else {
                        colors.secondary
                    },
                    ..colors
                },
                Message::Aloud(AloudMessage::Toggle)
            )),
            (!self.is_comic()).then(|| chrome_button(
                Icon::Search,
                colors,
                Message::Notes(NotesMessage::OpenSearch)
            )),
            chrome_button(
                Icon::Bookmark,
                Palette {
                    secondary: if self.is_bookmarked(settings) {
                        notes::RIBBON
                    } else {
                        colors.secondary
                    },
                    ..colors
                },
                Message::Notes(NotesMessage::ToggleBookmark)
            ),
            text_button("Aa", colors, Message::TogglePanel(Panel::Appearance)),
            space().width(8),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .height(TOOLBAR);

        mouse_area(bar)
            .on_press(Message::Drag)
            .on_double_click(Message::ToggleMaximize)
            .into()
    }

    fn footer<'a>(&'a self, settings: &ReaderSettings, colors: Palette) -> Element<'a, Message> {
        let Some(doc) = self.document() else {
            return space().height(FOOTER).into();
        };
        let value = self.slider.unwrap_or_else(|| self.progress(settings));
        let label = if let Some(pdf) = &self.pdf {
            self.pdf_label(pdf)
        } else if let Some(preview) = self.slider {
            let at = doc.at_progress(preview);
            doc.contents_at(at)
                .map_or_else(|| percent(preview), |i| doc.contents[i].title.clone())
        } else {
            match self
                .page_numbers()
                .filter(|_| settings.mode == ReadingMode::Paged)
            {
                Some((page, total)) => {
                    let left = self.current().map_or(0, |l| {
                        l.pages.len().saturating_sub(l.page_of(self.location) + 1)
                    });
                    // A spread names both of its pages.
                    let pages = match self.first_shown_global(settings) {
                        Some(first) if self.spread(settings) && first + 1 < total => {
                            format!("Pages {}–{} of {total}", first + 1, first + 2)
                        }
                        _ => format!("Page {} of {total}", page + 1),
                    };
                    match left {
                        0 => pages,
                        1 => format!("{pages} · 1 page left in chapter"),
                        n => format!("{pages} · {n} pages left in chapter"),
                    }
                }
                None => percent(value),
            }
        };
        let track = colors.secondary;
        let bar = slider(0.0..=1.0, value, Message::Slide)
            .on_release(Message::SlideReleased)
            .step(0.0005_f32)
            .width(Length::Fixed(320.0))
            .style(move |theme: &Theme, _status| {
                let accent = tokens(theme).accent;
                slider::Style {
                    rail: slider::Rail {
                        backgrounds: (
                            Background::Color(accent),
                            Background::Color(Color { a: 0.35, ..track }),
                        ),
                        width: 3.0,
                        border: Border::default().rounded(2.0),
                    },
                    handle: slider::Handle {
                        shape: slider::HandleShape::Circle { radius: 6.0 },
                        background: Background::Color(Color::WHITE),
                        border_width: 0.5,
                        border_color: Color::from_rgba8(0, 0, 0, 0.25),
                    },
                }
            });
        // While reading aloud, its controls take the place of the slider.
        let (bar, label) = match self.aloud_bar(settings, colors) {
            Some((controls, note)) => (controls, note.map_or(label, str::to_owned)),
            None => (bar.into(), label),
        };
        container(
            column![
                bar,
                text(label)
                    .size(text_size::FOOTNOTE + 1.0)
                    .font(ui_font())
                    .color(colors.secondary),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .height(FOOTER)
        .into()
    }

    fn pages(&self, settings: &ReaderSettings, colors: Palette) -> Element<'_, Message> {
        let Some(layout) = self.current() else {
            return centered_note("Laying out pages…", colors);
        };
        let column = layout.column;
        let shown = self.shown_pages(settings);
        let page_at = |shown| self.page_slot(shown, column, colors);
        let mut pages = row![page_at(shown[0])].align_y(Alignment::Start);
        if self.spread(settings) {
            pages = pages.push(space().width(GUTTER)).push(page_at(shown[1]));
        }
        row![
            turn_zone(Icon::ChevronLeft, colors, Message::Previous),
            container(pages).center_y(Length::Fill).padding(Padding {
                top: 6.0,
                ..Padding::ZERO
            }),
            turn_zone(Icon::ChevronRight, colors, Message::Next),
        ]
        .height(Length::Fill)
        .into()
    }

    /// One page of a spread: page `index` of a chapter layout, or blank space.
    fn page_slot<'a>(
        &self,
        shown: Option<(&'a Arc<ChapterLayout>, usize)>,
        column: Size,
        colors: Palette,
    ) -> Element<'a, Message> {
        let content: Element<'a, Message> = match shown {
            Some((layout, index)) => self
                .interactive(page(layout, index), layout.chapter, colors)
                .into(),
            None => space().into(),
        };
        container(content)
            .width(column.width)
            .height(column.height)
            .into()
    }

    fn scrolling<'a>(
        &'a self,
        doc: &'a folio_layout::Book,
        settings: &ReaderSettings,
        colors: Palette,
    ) -> Element<'a, Message> {
        let Some(layout) = self.current() else {
            return centered_note("Laying out…", colors);
        };
        if self.continuous(settings) {
            // The whole book, section after section. Each section only draws
            // the part of it that is on screen.
            let sections = self
                .layouts
                .iter()
                .flatten()
                .map(|layout| -> Element<'a, Message> {
                    container(self.interactive(flow(layout), layout.chapter, colors))
                        .width(layout.column.width)
                        .into()
                });
            let content = Column::with_children(sections)
                .align_x(Alignment::Center)
                .spacing(SECTION_GAP)
                .padding(Padding {
                    top: SCROLL_TOP,
                    bottom: 48.0,
                    ..Padding::ZERO
                });
            return scrollable(container(content).center_x(Length::Fill))
                .id(SCROLL_ID)
                .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
                .height(Length::Fill)
                .into();
        }
        let chapter = self.location.chapter;
        let mut content = Column::new()
            .align_x(Alignment::Center)
            .spacing(24)
            .padding(Padding {
                top: 24.0,
                bottom: 48.0,
                ..Padding::ZERO
            });
        if chapter > 0 {
            content = content.push(nav_link("Previous Chapter", colors, Message::Previous));
        }
        content = content.push(
            container(self.interactive(flow(layout), layout.chapter, colors))
                .width(layout.column.width),
        );
        if chapter + 1 < doc.chapters.len() {
            content = content.push(nav_link("Next Chapter", colors, Message::Next));
        }
        scrollable(container(content).center_x(Length::Fill))
            .id(SCROLL_ID)
            .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
            .height(Length::Fill)
            .into()
    }

    fn contents_list<'a>(&'a self, doc: &'a folio_layout::Book) -> Element<'a, Message> {
        if doc.contents.is_empty() {
            return container(
                text("This book has no table of contents.")
                    .size(text_size::BODY)
                    .font(ui_font()),
            )
            .padding(8)
            .into();
        }
        let current = doc.contents_at(self.location);
        let entries = doc.contents.iter().enumerate().map(|(i, entry)| {
            let selected = current == Some(i);
            #[allow(clippy::cast_precision_loss)]
            let indent = 12.0 * entry.level.min(4) as f32;
            button(
                text(&entry.title)
                    .size(text_size::BODY)
                    .font(if selected {
                        ui_font_weight(font::Weight::Semibold)
                    } else {
                        ui_font()
                    })
                    .style(move |theme: &Theme| text::Style {
                        color: Some(if selected {
                            tokens(theme).accent
                        } else {
                            tokens(theme).label
                        }),
                    }),
            )
            .width(Length::Fill)
            .padding(Padding {
                top: 5.0,
                bottom: 5.0,
                left: 8.0 + indent,
                right: 8.0,
            })
            .on_press(match &self.pdf {
                Some(pdf) => {
                    Message::Pdf(PdfMessage::Jump(entry.locator.chapter, pdf.entry_top(i)))
                }
                None => Message::GoTo(entry.locator),
            })
            .style(borderless_button_style)
            .into()
        });
        container(
            scrollable(Column::with_children(entries).spacing(1).padding(Padding {
                right: 10.0,
                ..Padding::ZERO
            }))
            .height(Length::Shrink),
        )
        .max_height((self.size.height - 150.0).max(120.0))
        .into()
    }
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

fn centered_note<'a>(note: impl text::IntoFragment<'a>, colors: Palette) -> Element<'a, Message> {
    container(
        text(note)
            .size(text_size::BODY)
            .font(ui_font())
            .color(colors.secondary)
            .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .into()
}

fn chrome_button(glyph: Icon, colors: Palette, message: Message) -> Element<'static, Message> {
    button(container(icon(glyph, 18.0, colors.secondary)).center(Length::Fill))
        .width(32)
        .height(28)
        .padding(0)
        .on_press(message)
        .style(borderless_button_style)
        .into()
}

fn text_button(
    label: &'static str,
    colors: Palette,
    message: Message,
) -> Element<'static, Message> {
    button(
        container(
            text(label)
                .size(15)
                .font(ui_font_weight(font::Weight::Medium))
                .color(colors.secondary),
        )
        .center(Length::Fill),
    )
    .width(36)
    .height(28)
    .padding(0)
    .on_press(message)
    .style(borderless_button_style)
    .into()
}

fn nav_link(label: &'static str, colors: Palette, message: Message) -> Element<'static, Message> {
    button(
        text(label)
            .size(text_size::BODY)
            .font(ui_font())
            .color(colors.secondary),
    )
    .padding([6, 12])
    .on_press(message)
    .style(borderless_button_style)
    .into()
}

/// A tall, invisible page-turn area beside the page with a faint chevron.
fn turn_zone(glyph: Icon, colors: Palette, message: Message) -> Element<'static, Message> {
    let chevron = Color {
        a: 1.0,
        ..mix(colors.secondary, colors.background, 0.4)
    };
    button(container(icon(glyph, 22.0, chevron)).center(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(0)
        .on_press(message)
        .style(|_, _| button::Style::default())
        .into()
}

#[allow(clippy::too_many_lines)]
fn appearance_panel(settings: &ReaderSettings, dark_mode: bool) -> Element<'_, Message> {
    let swatch = |theme: ReaderTheme| -> Element<'_, Message> {
        let colors = palette(theme, dark_mode);
        let selected = settings.theme == theme;
        column![
            button(
                container(
                    text("Aa")
                        .size(15)
                        .font(Font::with_name("Georgia"))
                        .color(colors.text)
                )
                .center(Length::Fill)
            )
            .width(40)
            .height(40)
            .padding(0)
            .on_press(Message::SetTheme(theme))
            .style(move |t: &Theme, _| button::Style {
                background: Some(Background::Color(colors.background)),
                border: Border::default()
                    .rounded(20.0)
                    .width(if selected { 2.5 } else { 0.5 })
                    .color(if selected {
                        tokens(t).accent
                    } else {
                        Color::from_rgba8(0, 0, 0, 0.25)
                    }),
                ..button::Style::default()
            }),
            text(theme.label())
                .size(text_size::FOOTNOTE)
                .font(ui_font())
                .style(|t: &Theme| text::Style {
                    color: Some(tokens(t).secondary_label),
                }),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .into()
    };
    let themes = row(ReaderTheme::ALL.iter().map(|t| swatch(*t))).spacing(8);

    let size_button = |label: &'static str, size: f32, message: Message| {
        button(
            container(
                text(label)
                    .size(size)
                    .font(ui_font())
                    .style(|t: &Theme| text::Style {
                        color: Some(tokens(t).label),
                    }),
            )
            .center(Length::Fill),
        )
        .width(Length::Fill)
        .height(34)
        .padding(0)
        .on_press(message)
        .style(folio_aqua::controls::push_button_style)
    };
    let sizes = row![
        size_button("A", 13.0, Message::Smaller),
        size_button("A", 20.0, Message::Bigger),
    ]
    .spacing(8);

    let (current_font, _) = fonts::resolve(&settings.font);
    let font_list = fonts::available().iter().map(|&name| {
        let selected = name == current_font;
        let font = if name == fonts::SYSTEM_SERIF {
            Font {
                family: font::Family::Serif,
                ..Font::DEFAULT
            }
        } else {
            Font::with_name(name)
        };
        button(
            row![
                text(name)
                    .size(14)
                    .font(font)
                    .width(Length::Fill)
                    .style(|t: &Theme| text::Style {
                        color: Some(tokens(t).label),
                    }),
                text(if selected { "✓" } else { "" })
                    .size(text_size::BODY)
                    .font(ui_font())
                    .style(|t: &Theme| text::Style {
                        color: Some(tokens(t).accent),
                    }),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([5, 8])
        .on_press(Message::SetFont(name))
        .style(borderless_button_style)
        .into()
    });

    let spacing = row(LINE_SPACINGS.iter().map(|&(label, value)| {
        let selected = (settings.line_spacing - value).abs() < 0.01;
        button(
            container(text(label).size(text_size::CALLOUT).font(ui_font()).style(
                move |t: &Theme| text::Style {
                    color: Some(if selected {
                        Color::WHITE
                    } else {
                        tokens(t).label
                    }),
                },
            ))
            .center_x(Length::Fill),
        )
        .width(Length::Fill)
        .padding([5, 0])
        .on_press(Message::SetLineSpacing(value))
        .style(move |theme: &Theme, status| {
            if selected {
                folio_aqua::controls::accent_button_style(theme, status)
            } else {
                folio_aqua::controls::push_button_style(theme, status)
            }
        })
        .into()
    }))
    .spacing(6);

    let label = |s: &'static str| {
        text(s)
            .size(text_size::CALLOUT)
            .font(ui_font_weight(font::Weight::Semibold))
            .style(|t: &Theme| text::Style {
                color: Some(tokens(t).secondary_label),
            })
    };

    column![
        themes,
        sizes,
        label("Font"),
        scrollable(Column::with_children(font_list).spacing(1)).height(Length::Fixed(176.0)),
        label("Line Spacing"),
        spacing,
        switch("Justify Text", settings.justify, Message::SetJustify),
        switch(
            "Scrolling View",
            settings.mode == ReadingMode::Scroll,
            Message::SetScrolling
        ),
    ]
    // Offered only while scrolling view is on.
    .push((settings.mode == ReadingMode::Scroll).then(|| {
        switch(
            "Continuous Scrolling",
            settings.continuous,
            Message::SetContinuous,
        )
    }))
    .push(switch(
        "Two Pages When Wide",
        settings.two_pages,
        Message::SetTwoPages,
    ))
    .push(switch(
        "Fit Window Width",
        settings.fit_width,
        Message::SetFitWidth,
    ))
    .spacing(12)
    .width(316)
    .into()
}

/// Opens a web or email link with the system's default app, without waiting.
fn open_externally(url: String) {
    std::thread::spawn(move || {
        let mut command = if cfg!(target_os = "macos") {
            std::process::Command::new("open")
        } else if cfg!(windows) {
            // `start` would treat `&` in the URL as a command separator.
            let mut command = std::process::Command::new("rundll32");
            command.arg("url.dll,FileProtocolHandler");
            command
        } else {
            std::process::Command::new("xdg-open")
        };
        if let Err(e) = command.arg(&url).status() {
            tracing::warn!(error = %e, %url, "could not open link");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_theme_follows_appearance() {
        assert!(!palette(ReaderTheme::Auto, false).dark);
        assert!(palette(ReaderTheme::Auto, true).dark);
        assert_eq!(
            palette(ReaderTheme::Sepia, true),
            palette(ReaderTheme::Sepia, false)
        );
    }

    #[test]
    fn columns_fit_the_window() {
        let mut reader = Reader::new(sample_book());
        let mut settings = ReaderSettings::default();
        reader.size = Size::new(1200.0, 800.0);
        assert!(reader.spread(&settings));
        let column = reader.column(&settings);
        assert!(column.width * 2.0 + GUTTER < 1200.0);
        assert!(column.height < 800.0 - TOOLBAR);
        reader.size = Size::new(800.0, 800.0);
        assert!(!reader.spread(&settings));
        assert!(reader.column(&settings).width <= MAX_COLUMN);
        settings.mode = ReadingMode::Scroll;
        assert!(reader.column(&settings).height.is_infinite());
    }

    #[test]
    fn settings_changes_are_reported() {
        let mut reader = Reader::new(sample_book());
        let mut settings = ReaderSettings::default();
        let outcome = reader.update(Message::Bigger, &mut settings);
        assert!(outcome.settings_changed);
        assert!((settings.font_size - 21.0).abs() < f32::EPSILON);
        settings.font_size = *ReaderSettings::FONT_SIZES.end();
        assert!(
            !reader
                .update(Message::Bigger, &mut settings)
                .settings_changed
        );
        let outcome = reader.update(Message::Drag, &mut settings);
        assert!(matches!(outcome.window, Some(Message::Drag)));
    }

    #[test]
    fn saved_location_is_restored() {
        let mut book = sample_book();
        book.location = Some("epub:2/5/10".into());
        let reader = Reader::new(book);
        assert_eq!(
            reader.location,
            Locator {
                chapter: 2,
                block: 5,
                offset: 10
            }
        );
    }

    /// A reader showing a laid-out book whose chapters have these page counts.
    pub(super) fn laid_out(pages: &[usize]) -> (Reader, ReaderSettings) {
        laid_out_with(pages, ReaderSettings::default())
    }

    pub(super) fn laid_out_with(
        pages: &[usize],
        settings: ReaderSettings,
    ) -> (Reader, ReaderSettings) {
        let chapters = pages
            .iter()
            .enumerate()
            .map(|(i, &n)| {
                let html = format!(
                    "<html><body>{}</body></html>",
                    "<p style='page-break-before: always'>Page.</p>".repeat(n)
                );
                folio_layout::Chapter {
                    path: format!("c{i}.xhtml"),
                    linear: true,
                    content: folio_layout::content::build(
                        &folio_layout::dom::parse(&html),
                        &folio_layout::css::Stylesheet::default(),
                        &|h| (h.to_owned(), None),
                    ),
                    heading: None,
                }
            })
            .collect();
        let doc = Arc::new(folio_layout::Book::from_chapters(chapters));
        let mut reader = Reader::new(sample_book());
        reader.size = Size::new(1200.0, 800.0);
        let column = reader.column(&settings);
        let typography = Reader::typography(&settings);
        reader.layouts = (0..pages.len())
            .map(|c| Some(Arc::new(folio_layout::layout(&doc, c, &typography, column))))
            .collect();
        reader.document = Document::Ready(doc);
        (reader, settings)
    }

    #[test]
    fn spreads_pair_pages_across_sections() {
        // A one-page title section, then a three-page chapter.
        let (mut reader, settings) = laid_out(&[1, 3, 2]);
        assert!(reader.spread(&settings));
        assert_eq!(reader.layouts[1].as_ref().unwrap().pages.len(), 3);
        let spread = |r: &Reader| {
            let first = r.first_shown_global(&settings).unwrap();
            let chapter = |i| r.page_at_global(i).map(|(l, p)| (l.chapter, p));
            [chapter(first), chapter(first + 1)]
        };
        assert_eq!(spread(&reader), [Some((0, 0)), Some((1, 0))]);
        assert!(reader.next(&settings));
        assert_eq!(spread(&reader), [Some((1, 1)), Some((1, 2))]);
        assert!(reader.next(&settings));
        assert_eq!(spread(&reader), [Some((2, 0)), Some((2, 1))]);
        assert!(!reader.next(&settings), "the last spread");
        assert!(reader.previous(&settings));
        assert!(reader.previous(&settings));
        assert_eq!(spread(&reader), [Some((0, 0)), Some((1, 0))]);
        assert!(!reader.previous(&settings), "the first spread");
    }

    pub(super) fn scrolling() -> ReaderSettings {
        ReaderSettings {
            mode: ReadingMode::Scroll,
            ..ReaderSettings::default()
        }
    }

    #[test]
    fn continuous_scrolling_spans_every_section() {
        let (reader, settings) = laid_out_with(&[1, 3, 2], scrolling());
        assert!(reader.continuous(&settings));
        let tops = reader.section_tops();
        assert_eq!(tops.len(), 3);
        assert!((tops[0] - SCROLL_TOP).abs() < f32::EPSILON);
        let height = |c: usize| reader.layouts[c].as_ref().unwrap().height;
        assert!((tops[1] - (tops[0] + height(0) + SECTION_GAP)).abs() < 0.01);
        assert!((tops[2] - (tops[1] + height(1) + SECTION_GAP)).abs() < 0.01);

        // Positions and offsets convert both ways, across section boundaries.
        for chapter in 0..3 {
            let layout = reader.layouts[chapter].as_ref().unwrap();
            for item in &layout.items {
                let locator = Locator {
                    chapter,
                    block: item.block,
                    offset: 0,
                };
                let offset = reader.offset_of(locator, &settings).unwrap();
                assert_eq!(reader.locator_at_offset(offset, &settings), Some(locator));
            }
        }
        // Scrolling into the gap before a section counts as that section once
        // past the middle of the gap.
        assert_eq!(
            reader
                .locator_at_offset(tops[1] - SECTION_GAP / 4.0 - JUMP_MARGIN, &settings)
                .map(|l| l.chapter),
            Some(1)
        );
        assert_eq!(
            reader
                .locator_at_offset(tops[1] - SECTION_GAP * 0.75 - JUMP_MARGIN, &settings)
                .map(|l| l.chapter),
            Some(0)
        );
    }

    #[test]
    fn continuous_scrolling_waits_for_the_whole_book() {
        let (mut reader, settings) = laid_out_with(&[1, 3, 2], scrolling());
        reader.layouts[2] = None;
        assert!(
            !reader.continuous(&settings),
            "one section shows until all are ready"
        );
        let (reader, mut settings) = laid_out_with(&[1, 3], scrolling());
        settings.continuous = false;
        assert!(!reader.continuous(&settings), "turned off");
        settings.continuous = true;
        settings.mode = ReadingMode::Paged;
        assert!(!reader.continuous(&settings), "paged view");
    }

    #[test]
    fn switching_continuous_keeps_the_place() {
        let (mut reader, mut settings) = laid_out_with(&[2, 2], scrolling());
        reader.location = Locator {
            chapter: 1,
            block: 1,
            offset: 0,
        };
        reader.scroll_pending = false;
        let outcome = reader.update(Message::SetContinuous(false), &mut settings);
        assert!(!settings.continuous);
        assert!(outcome.settings_changed);
        assert!(
            outcome.task.is_some() && reader.scroll_pending,
            "scrolls back to the spot"
        );
        assert_eq!(reader.location.chapter, 1);
    }

    /// Presses the start of the text at `at`, on a page whose corner is `origin`.
    pub(super) fn press(reader: &Reader, at: Locator, page: usize, origin: Point) -> Press {
        let layout = reader.layouts[at.chapter].as_ref().unwrap();
        let y = layout.y_of(at) - layout.pages[page].top + 5.0;
        Press {
            at,
            link: None,
            image: false,
            clicks: 1,
            extend: false,
            position: Point::new(origin.x, origin.y + y),
            origin,
            viewport: iced::Rectangle::new(Point::new(0.0, TOOLBAR), reader.size),
            page,
        }
    }

    pub(super) fn at(chapter: usize, block: usize, offset: usize) -> Locator {
        Locator {
            chapter,
            block,
            offset,
        }
    }

    #[test]
    fn dragging_selects_across_the_pages_of_a_spread() {
        // The spread shows the title section on the left and chapter 1 on the right.
        let (mut reader, mut settings) = laid_out(&[1, 3]);
        let left = Point::new(90.0, 60.0);
        let right = left.x + reader.column(&settings).width + GUTTER;
        let start = press(&reader, at(0, 0, 0), 0, left);
        let y = start.position.y;
        reader.update(Message::Pointer(Pointer::Press(start)), &mut settings);
        assert_eq!(reader.selected_text(), None, "a click selects nothing");
        let drag = Message::Pointer(Pointer::Drag(Point::new(right + 400.0, y)));
        reader.update(drag, &mut settings);
        assert_eq!(reader.selected_text().as_deref(), Some("Page.\n\nPage."));
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        assert!(reader.drag.is_none());
        assert_eq!(reader.selected_text().as_deref(), Some("Page.\n\nPage."));

        // The same from right to left, ending above and left of the page.
        let origin = Point::new(right, left.y);
        let mut start = press(&reader, at(1, 0, 4), 0, origin);
        start.position.x += 30.0;
        reader.update(Message::Pointer(Pointer::Press(start)), &mut settings);
        let drag = Message::Pointer(Pointer::Drag(Point::new(2.0, 2.0)));
        reader.update(drag, &mut settings);
        assert_eq!(reader.selected_text().as_deref(), Some("Page.\n\nPage"));
    }

    #[test]
    fn dragging_selects_across_sections_when_scrolling() {
        let (mut reader, mut settings) = laid_out_with(&[1, 2, 1], scrolling());
        // Scrolled 10 px down: the section tops are where the view puts them.
        let tops = reader.section_tops();
        let origin = Point::new(200.0, TOOLBAR + tops[1]);
        let mut start = press(&reader, at(1, 0, 0), 0, origin);
        start.viewport.y = TOOLBAR + 10.0;
        reader.update(Message::Pointer(Pointer::Press(start)), &mut settings);
        assert!((reader.scroll_offset - 10.0).abs() < 1e-3);
        let y = TOOLBAR + tops[2] + 5.0 - 10.0;
        let drag = Message::Pointer(Pointer::Drag(Point::new(900.0, y)));
        reader.update(drag, &mut settings);
        assert_eq!(
            reader.selected_text().as_deref(),
            Some("Page.\n\nPage.\n\nPage.")
        );
        // Past the bottom edge the view scrolls, and keeps going on its own.
        assert_eq!(reader.drag_scroll(&settings), None);
        let below = Message::Pointer(Pointer::Drag(Point::new(300.0, reader.size.height)));
        assert!(reader.update(below, &mut settings).task.is_some());
        assert!(reader.drag_scroll(&settings).is_some_and(|dy| dy > 0.0));
        let above = Message::Pointer(Pointer::Drag(Point::new(300.0, 0.0)));
        reader.update(above, &mut settings);
        assert!(reader.drag_scroll(&settings).is_some_and(|dy| dy < 0.0));
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        assert_eq!(reader.drag_scroll(&settings), None);
    }

    #[test]
    fn links_follow_clicks_but_not_drags() {
        let (mut reader, mut settings) = laid_out(&[1, 3]);
        let origin = Point::new(90.0, 60.0);
        let mut link = press(&reader, at(0, 0, 0), 0, origin);
        link.link = Some(Link::Internal {
            path: "c1.xhtml".into(),
            fragment: None,
        });
        let from = link.position;
        reader.update(
            Message::Pointer(Pointer::Press(link.clone())),
            &mut settings,
        );
        let drag = Pointer::Drag(Point::new(from.x + 60.0, from.y));
        reader.update(Message::Pointer(drag), &mut settings);
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        assert_eq!(reader.location.chapter, 0, "selecting a link's text stays");
        assert!(reader.selected_text().is_some());

        reader.update(Message::Pointer(Pointer::Press(link)), &mut settings);
        // A hand that shakes a little still clicks.
        let drag = Pointer::Drag(Point::new(from.x + 1.0, from.y + 1.0));
        reader.update(Message::Pointer(drag), &mut settings);
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        assert_eq!(reader.location.chapter, 1);
    }

    #[test]
    fn clicks_select_words_and_extend() {
        let (mut reader, mut settings) = laid_out(&[2]);
        let origin = Point::new(90.0, 60.0);
        let mut double = press(&reader, at(0, 0, 1), 0, origin);
        double.clicks = 2;
        reader.update(Message::Pointer(Pointer::Press(double)), &mut settings);
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        assert_eq!(reader.selected_text().as_deref(), Some("Page"));
        // Shift-click extends it, here to the next page.
        let mut shift = press(&reader, at(0, 1, 2), 1, origin);
        shift.extend = true;
        reader.update(Message::Pointer(Pointer::Press(shift)), &mut settings);
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        assert_eq!(reader.selected_text().as_deref(), Some("Page.\n\nPa"));
        // A right-click inside keeps the selection; copying closes the menu.
        let menu = press(&reader, at(0, 0, 2), 0, origin);
        reader.update(Message::Pointer(Pointer::Menu(menu)), &mut settings);
        assert!(reader.notes.bar.is_some());
        assert_eq!(reader.selected_text().as_deref(), Some("Page.\n\nPa"));
        assert!(reader.update(Message::Copy, &mut settings).task.is_some());
        assert!(reader.notes.bar.is_none());
        reader.update(Message::ClearSelection, &mut settings);
        assert!(reader.update(Message::Copy, &mut settings).task.is_none());
        // ⌘A takes the whole section.
        reader.update(Message::SelectSection, &mut settings);
        assert_eq!(reader.selected_text().as_deref(), Some("Page.\n\nPage."));
    }

    #[test]
    fn scrolling_keys_scroll() {
        use keyboard::key::Named;
        let reader = Reader::new(sample_book());
        let settings = scrolling();
        let press = |key: keyboard::Key, modifiers: keyboard::Modifiers| {
            let event = keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers,
                text: None,
                repeat: false,
            };
            reader.shortcut(&event, &settings)
        };
        let named = |n| keyboard::Key::Named(n);
        let none = keyboard::Modifiers::empty();
        assert!(
            matches!(press(named(Named::Space), none), Some(Message::ScrollBy(dy)) if dy > 0.0)
        );
        assert!(matches!(
            press(named(Named::Space), keyboard::Modifiers::SHIFT),
            Some(Message::ScrollBy(dy)) if dy < 0.0
        ));
        assert!(
            matches!(press(named(Named::PageUp), none), Some(Message::ScrollBy(dy)) if dy < 0.0)
        );
        assert!(
            matches!(press(named(Named::ArrowDown), none), Some(Message::ScrollBy(dy)) if dy > 0.0)
        );
        assert!(matches!(
            press(named(Named::ArrowRight), none),
            Some(Message::Next)
        ));
        assert!(matches!(
            press(named(Named::ArrowLeft), none),
            Some(Message::Previous)
        ));
    }

    #[test]
    fn the_last_page_is_all_the_way() {
        let (mut reader, settings) = laid_out(&[2, 3]);
        assert!(reader.progress(&settings) < 0.5);
        while reader.next(&settings) {}
        // The last spread shows the last page on the left: 100%, not 80%.
        assert!((reader.progress(&settings) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn fit_width_fills_the_window() {
        let mut reader = Reader::new(sample_book());
        let mut settings = ReaderSettings {
            two_pages: false,
            ..ReaderSettings::default()
        };
        reader.size = Size::new(1800.0, 900.0);
        let pad = reader.padding();
        // Off: a comfortable reading width, whatever the window.
        assert!((reader.column(&settings).width - MAX_COLUMN).abs() < f32::EPSILON);

        // On: the window less its margins, in paged and scrolling views.
        settings.fit_width = true;
        assert!((reader.column(&settings).width - (1800.0 - 2.0 * pad).floor()).abs() < 1.0);
        settings.mode = ReadingMode::Scroll;
        assert!((reader.column(&settings).width - (1800.0 - 2.0 * pad).floor()).abs() < 1.0);

        // Two pages share the width.
        settings.mode = ReadingMode::Paged;
        settings.two_pages = true;
        assert!(reader.spread(&settings));
        let half = ((1800.0 - 2.0 * pad - GUTTER) / 2.0).floor();
        assert!((reader.column(&settings).width - half).abs() < 1.0);
        assert!(half > MAX_COLUMN, "wider than the usual cap");
    }

    #[test]
    fn fit_width_keeps_spreads_at_larger_sizes() {
        let mut reader = Reader::new(sample_book());
        let mut settings = ReaderSettings {
            font_size: 40.0,
            ..ReaderSettings::default()
        };
        reader.size = Size::new(2400.0, 1200.0);
        // Capped columns are too narrow for 40 px text…
        assert!(!reader.spread(&settings));
        // …but each half of a very wide window is not.
        settings.fit_width = true;
        assert!(reader.spread(&settings));
    }

    #[test]
    fn toggling_fit_width_lays_the_book_out_again() {
        let (mut reader, mut settings) = laid_out(&[2, 2]);
        reader.size = Size::new(1800.0, 900.0);
        reader.key = Some(LayoutKey {
            column: reader.column(&settings),
            typography: Reader::typography(&settings),
        });
        let outcome = reader.update(Message::SetFitWidth(true), &mut settings);
        assert!(settings.fit_width);
        assert!(outcome.settings_changed);
        assert!(
            outcome.task.is_some(),
            "a relayout for the new column width"
        );
        assert_ne!(reader.key.map(|k| k.column), None);
        assert!(reader.key.unwrap().column.width > MAX_COLUMN);
    }

    #[test]
    fn large_text_gets_one_page() {
        let mut reader = Reader::new(sample_book());
        let mut settings = ReaderSettings::default();
        reader.size = Size::new(1100.0, 780.0);
        assert!(
            reader.spread(&settings),
            "the default window at the default size"
        );
        settings.font_size = *ReaderSettings::FONT_SIZES.end();
        assert!(!reader.spread(&settings), "lines would be ~20 characters");
        reader.size = Size::new(2400.0, 1200.0);
        assert!(
            !reader.spread(&settings),
            "columns never grow past the maximum width"
        );
        settings.font_size = 24.0;
        assert!(reader.spread(&settings));
    }

    pub(super) fn sample_book() -> Book {
        Book {
            id: folio_core::BookId::new(),
            hash: String::new(),
            kind: folio_core::Kind::Epub,
            title: "Sample".into(),
            authors: Vec::new(),
            language: None,
            identifier: None,
            publisher: None,
            path: "/nowhere.epub".into(),
            managed: false,
            cover: None,
            added_at: time::OffsetDateTime::UNIX_EPOCH,
            last_opened_at: None,
            finished_at: None,
            want_to_read: false,
            progress: None,
            location: None,
        }
    }
}
