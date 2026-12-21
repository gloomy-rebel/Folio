//! PDF documents in a reader window: how pages are arranged, the camera that looks
//! at them, the pictures and text held for them, and the widget that draws it all.
//!
//! Pages keep their size in points. The *sheet* is all pages shown, laid out in
//! points; the camera is the point of the sheet at the view's top-left corner and
//! `scale` the pixels per point.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use folio_aqua::controls::{accent_button, accent_button_style, push_button, push_button_style};
use folio_aqua::theme::{ui_font, ui_font_weight};
use folio_aqua::tokens::text_size;
use folio_core::{PdfLayout, ReaderSettings};
use folio_formats::pdf::{
    self, Area, Event, OpenError, PageText, Picture, Request, Target, Viewer,
};
use folio_layout::content::Link;
use folio_layout::widget::{Flag, Mark, MarkStyle, Pointer, Press};
use folio_layout::{Book, Contents, Locator};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad, Renderer as _};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{Shell, image, mouse};
use iced::futures::channel::mpsc;
use iced::widget::{
    Column, Row, button, column, container, row, scrollable, space, text, text_input,
};
use iced::{
    Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Shadow, Size, Task,
    Theme, Vector, font, keyboard,
};

use super::{Document, Edit, FOOTER, Message, Outcome, Reader, TOOLBAR, palette};

/// Room around the pages and between them, in points.
const MARGIN: f32 = 14.0;
const GAP: f32 = 12.0;
/// Zoom limits in pixels per point.
const SCALES: std::ops::RangeInclusive<f32> = 0.1..=12.0;
/// Zoom step of the keys and buttons.
const ZOOM_STEP: f32 = 1.2;
/// Pages are drawn whole up to this many pixels, and in parts when zoomed further.
const WHOLE_PAGE_PIXELS: f32 = 16_000_000.0;
/// Most memory used for pictures of pages.
const PICTURE_BYTES: usize = 256 * 1024 * 1024;
/// Pages around the visible ones whose text is kept.
const TEXT_REACH: usize = 4;
/// Thumbnail width, and the height of a row of them.
const THUMB_WIDTH: f32 = 118.0;
const THUMB_ROW: f32 = 188.0;
const THUMBS_ID: &str = "pdf-thumbnails";
const PASSWORD_ID: &str = "pdf-password";

/// How large pages are shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    /// As wide as the window.
    Width,
    /// The whole page in the window.
    Page,
    /// Fixed, in pixels per point.
    Scale(f32),
}

/// A place in a document, as stored in the library.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    page: usize,
    /// How far down the page, from 0 to 1.
    down: f32,
    zoom: Zoom,
    /// The reading direction chosen for a comic: right to left or not.
    right_to_left: Option<bool>,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "pdf:{}/{:.4}/", self.page, self.down)?;
        match self.zoom {
            Zoom::Width => f.write_str("width"),
            Zoom::Page => f.write_str("page"),
            Zoom::Scale(scale) => write!(f, "{scale:.4}"),
        }?;
        match self.right_to_left {
            Some(true) => f.write_str("/rtl"),
            Some(false) => f.write_str("/ltr"),
            None => Ok(()),
        }
    }
}

impl FromStr for Place {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let mut parts = s.strip_prefix("pdf:").ok_or(())?.split('/');
        let mut next = || parts.next().ok_or(());
        let finite = |s: &str| s.parse().ok().filter(|v: &f32| v.is_finite()).ok_or(());
        Ok(Self {
            page: next()?.parse().map_err(|_| ())?,
            down: finite(next()?)?.clamp(-0.2, 1.0),
            zoom: match next()? {
                "width" => Zoom::Width,
                "page" => Zoom::Page,
                scale => Zoom::Scale(finite(scale)?.clamp(*SCALES.start(), *SCALES.end())),
            },
            right_to_left: match parts.next() {
                Some("rtl") => Some(true),
                Some("ltr") => Some(false),
                _ => None,
            },
        })
    }
}

/// PDF messages.
#[derive(Debug, Clone)]
pub enum PdfMessage {
    /// The worker of the document opened with this ticket has something.
    Worker(u64, Work),
    /// Something happened on the pages.
    Canvas(Action),
    /// Screen pixels per logical pixel.
    PixelRatio(f32),
    SetZoom(Zoom),
    /// Zooms by a factor around the middle of the view.
    ZoomBy(f32),
    SetLayout(PdfLayout),
    /// Reads a comic right to left (`true`) or left to right.
    SetDirection(bool),
    /// Goes to a page, so many points down.
    Jump(usize, f32),
    /// The thumbnails were scrolled to this offset.
    Thumbnails(f32),
    Password(String),
    Unlock,
}

/// What a worker reports, with pictures ready for drawing.
#[derive(Debug, Clone)]
pub enum Work {
    Opened(Result<pdf::Info, OpenError>),
    Picture(Request, Tile),
    Text(usize, PageText),
    Plain(usize, String),
}

/// What the pointer does on the pages. Positions are relative to the view.
#[derive(Debug, Clone, Copy)]
pub enum Action {
    Press { at: Point, clicks: u8, extend: bool },
    Drag(Point),
    Release,
    Menu(Point),
    Pan(Vector),
    Zoom { factor: f32, at: Point },
}

/// A picture of a page or a part of it.
#[derive(Debug, Clone)]
pub struct Tile {
    page: usize,
    scale: f32,
    area: Area,
    whole: bool,
    handle: image::Handle,
    bytes: usize,
    /// When it was on screen last.
    used: u64,
}

impl Tile {
    fn new(request: Request, picture: Picture) -> Self {
        Self {
            page: picture.page,
            scale: request.scale,
            area: picture.area,
            whole: request.area.is_none(),
            bytes: picture.pixels.len(),
            handle: image::Handle::from_rgba(picture.width, picture.height, picture.pixels),
            used: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Opening,
    /// Waiting for the password; `true` after a wrong one.
    Locked(bool),
    Open,
}

/// The view of an open PDF.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)] // independent of each other
pub struct PdfView {
    viewer: Option<Viewer>,
    /// The pages are those of a comic.
    comic: bool,
    /// The direction the document asks for, and the one chosen instead.
    right_to_left: bool,
    direction: Option<bool>,
    /// The first page of every spread of two pages.
    spreads: Vec<usize>,
    ticket: u64,
    state: State,
    password: String,
    /// Page sizes in points.
    sizes: Vec<Size>,
    /// How far down its page each entry of the contents leads.
    tops: Vec<f32>,
    layout: PdfLayout,
    zoom: Zoom,
    /// First page shown when pages are not below each other, else the one gone to last.
    shown: usize,
    /// The pages on the sheet, top to bottom, and the sheet's size.
    rows: Vec<(usize, Rectangle)>,
    sheet: Size,
    camera: Point,
    scale: f32,
    view: Size,
    pixel_ratio: f32,
    tiles: Vec<Tile>,
    thumbnails: HashMap<usize, Tile>,
    thumbnails_shown: Option<f32>,
    /// Text of the pages around the view.
    texts: HashMap<usize, PageText>,
    /// How many pages, from the first, the document has the text of.
    known: usize,
    asked: Vec<Request>,
    asked_texts: Vec<usize>,
    clock: u64,
    /// A text position to scroll to once its page's text is known.
    seek: Option<(usize, usize)>,
    /// Where to start once the document is open.
    start: Option<Place>,
    /// The reader moved in the document.
    touched: bool,
    /// What the pointer was pressed on.
    pressed_on_text: bool,
    pressed_target: Option<(usize, f32)>,
}

impl PdfView {
    pub(super) fn new(location: Option<&str>, comic: bool) -> Self {
        let start: Option<Place> = location.and_then(|l| l.parse().ok());
        let fitted = if comic { Zoom::Page } else { Zoom::Width };
        Self {
            viewer: None,
            comic,
            right_to_left: false,
            direction: start.and_then(|s| s.right_to_left),
            spreads: Vec::new(),
            ticket: 0,
            state: State::Opening,
            password: String::new(),
            sizes: Vec::new(),
            tops: Vec::new(),
            layout: PdfLayout::default(),
            zoom: start.map_or(fitted, |s| s.zoom),
            shown: 0,
            rows: Vec::new(),
            sheet: Size::ZERO,
            camera: Point::ORIGIN,
            scale: 1.0,
            view: Size::new(1.0, 1.0),
            pixel_ratio: 1.0,
            tiles: Vec::new(),
            thumbnails: HashMap::new(),
            thumbnails_shown: None,
            texts: HashMap::new(),
            known: 0,
            asked: Vec::new(),
            asked_texts: Vec::new(),
            clock: 0,
            seek: None,
            start,
            touched: false,
            pressed_on_text: false,
            pressed_target: None,
        }
    }

    /// Opens the file on a worker thread.
    pub(super) fn open(&mut self, path: std::path::PathBuf) -> Task<Message> {
        self.ticket += 1;
        let ticket = self.ticket;
        let password = std::mem::take(&mut self.password);
        self.state = State::Opening;
        let (sender, receiver) = mpsc::unbounded();
        let password = (!password.is_empty()).then_some(password);
        let report = move |event| {
            let work = match event {
                Event::Opened(result) => Work::Opened(result),
                Event::Picture(request, picture) => {
                    Work::Picture(request, Tile::new(request, picture))
                }
                Event::Text(page, text) => Work::Text(page, text),
                Event::Plain(page, text) => Work::Plain(page, text),
            };
            sender.unbounded_send(work).is_ok()
        };
        self.viewer = Some(if self.comic {
            Viewer::comic(path, report)
        } else {
            Viewer::open(path, password, report)
        });
        Task::run(receiver, move |work| {
            Message::Pdf(PdfMessage::Worker(ticket, work))
        })
    }

    fn is_open(&self) -> bool {
        self.state == State::Open && !self.sizes.is_empty()
    }

    /// Whether the pages are those of a comic.
    pub(super) fn is_comic(&self) -> bool {
        self.comic
    }

    pub(super) fn layout(&self) -> PdfLayout {
        self.layout
    }

    /// Whether pages follow each other from right to left.
    pub(super) fn reads_right_to_left(&self) -> bool {
        self.direction.unwrap_or(self.right_to_left)
    }

    /// The layout the settings ask for.
    pub(super) fn wanted_layout(&self, settings: &ReaderSettings) -> PdfLayout {
        if self.comic {
            settings.comic_layout
        } else {
            settings.pdf_layout
        }
    }

    /// Spreads start after the cover; a wide page stands alone.
    fn find_spreads(&mut self) {
        let wide = |p: usize| self.sizes[p].width > self.sizes[p].height * 1.1;
        let mut spreads = Vec::new();
        let mut page = 0;
        while page < self.sizes.len() {
            spreads.push(page);
            page += if page == 0 || wide(page) || page + 1 >= self.sizes.len() || wide(page + 1) {
                1
            } else {
                2
            };
        }
        self.spreads = spreads;
    }

    /// The pages shown together with `page`.
    fn together(&self, page: usize) -> Range<usize> {
        let last = self.sizes.len();
        match self.layout {
            PdfLayout::Continuous => 0..last,
            PdfLayout::Single => page..(page + 1).min(last),
            // The first page stands alone, like a cover: 1, 2–3, 4–5…
            PdfLayout::Double => {
                let at = self.spreads.partition_point(|s| *s <= page).max(1) - 1;
                let first = self.spreads.get(at).copied().unwrap_or(page).min(page);
                let end = self.spreads.get(at + 1).copied().unwrap_or(first + 1);
                first..end.min(last).max(first + 1).min(last)
            }
        }
    }

    /// Lays the shown pages out on the sheet.
    fn arrange(&mut self) {
        let pages = self.together(self.shown);
        self.shown = pages.start;
        let size = |p: usize| self.sizes[p];
        self.rows.clear();
        if self.layout == PdfLayout::Continuous {
            let width = pages.clone().map(|p| size(p).width).fold(0.0, f32::max);
            let mut y = MARGIN;
            for p in pages {
                let x = MARGIN + (width - size(p).width) / 2.0;
                self.rows
                    .push((p, Rectangle::new(Point::new(x, y), size(p))));
                y += size(p).height + GAP;
            }
            self.sheet = Size::new(width + 2.0 * MARGIN, y - GAP + MARGIN);
        } else {
            let height = pages.clone().map(|p| size(p).height).fold(0.0, f32::max);
            let mut x = MARGIN;
            let pages: Vec<usize> = if self.reads_right_to_left() {
                pages.rev().collect()
            } else {
                pages.collect()
            };
            for p in pages {
                let y = MARGIN + (height - size(p).height) / 2.0;
                self.rows
                    .push((p, Rectangle::new(Point::new(x, y), size(p))));
                x += size(p).width + GAP / 4.0;
            }
            self.sheet = Size::new(x - GAP / 4.0 + MARGIN, height + 2.0 * MARGIN);
        }
    }

    /// Sets the scale the zoom asks for.
    fn fit(&mut self) {
        let width = self.view.width / self.sheet.width.max(1.0);
        let scale = match self.zoom {
            Zoom::Width => width,
            Zoom::Page => {
                let height = match self.layout {
                    PdfLayout::Continuous => self
                        .sizes
                        .get(self.shown)
                        .map_or(self.sheet.height, |s| s.height + 2.0 * GAP),
                    _ => self.sheet.height,
                };
                width.min(self.view.height / height.max(1.0))
            }
            Zoom::Scale(scale) => scale,
        };
        self.scale = scale.clamp(*SCALES.start(), *SCALES.end());
    }

    /// Keeps the camera on the sheet, and centres a sheet smaller than the view.
    fn hold(&mut self) {
        let along = |at: f32, sheet: f32, view: f32| {
            let view = view / self.scale;
            if sheet <= view {
                (sheet - view) / 2.0
            } else {
                at.clamp(0.0, sheet - view)
            }
        };
        self.camera = Point::new(
            along(self.camera.x, self.sheet.width, self.view.width),
            along(self.camera.y, self.sheet.height, self.view.height),
        );
    }

    /// The sheet's rows on screen, as a range of `rows`.
    fn visible(&self) -> Range<usize> {
        let (top, bottom) = (self.camera.y, self.camera.y + self.view.height / self.scale);
        if self.layout != PdfLayout::Continuous {
            return 0..self.rows.len();
        }
        let first = self.rows.partition_point(|(_, r)| r.y + r.height < top);
        let last = self.rows.partition_point(|(_, r)| r.y <= bottom);
        first..last.max(first)
    }

    /// The page being read: the one a third down the view.
    pub(super) fn page(&self) -> usize {
        if self.layout != PdfLayout::Continuous {
            return self.shown;
        }
        let y = self.camera.y + self.view.height / self.scale * 0.3;
        let row = self.rows.partition_point(|(_, r)| r.y <= y).max(1) - 1;
        self.rows.get(row).map_or(0, |(page, _)| *page)
    }

    /// Where the view's top edge is.
    fn place(&self) -> Place {
        let row = if self.layout == PdfLayout::Continuous {
            let y = self.camera.y + 1.0;
            self.rows
                .partition_point(|(_, r)| r.y + r.height < y)
                .min(self.rows.len().saturating_sub(1))
        } else {
            0
        };
        let (page, down) = self
            .rows
            .get(row)
            .map_or((0, 0.0), |(p, r)| (*p, (self.camera.y - r.y) / r.height));
        Place {
            page,
            down: down.clamp(-0.2, 1.0),
            zoom: self.zoom,
            right_to_left: self.direction,
        }
    }

    /// The place to store: the one to start at while the document is not open yet.
    pub(super) fn location(&self) -> Option<String> {
        if self.is_open() {
            Some(self.place().to_string())
        } else {
            self.start.map(|s| s.to_string())
        }
    }

    fn restore(&mut self, place: Place) {
        self.show(place.page);
        if let Some((_, r)) = self.rows.iter().find(|(p, _)| *p == place.page) {
            self.camera.y = r.y + place.down * r.height;
        }
        self.hold();
    }

    /// Brings a page onto the sheet.
    fn show(&mut self, page: usize) {
        self.shown = page.min(self.sizes.len().saturating_sub(1));
        if self.layout != PdfLayout::Continuous {
            self.arrange();
        }
        self.fit();
    }

    /// Goes to a page, `down` points from its top.
    pub(super) fn jump(&mut self, page: usize, down: f32) {
        if !self.is_open() {
            return;
        }
        self.seek = None;
        self.touched = true;
        let page = page.min(self.sizes.len() - 1);
        self.show(page);
        if let Some((_, r)) = self.rows.iter().find(|(p, _)| *p == page) {
            let room = if down > 0.0 { 36.0 } else { GAP / 2.0 };
            self.camera.y = r.y + down - room;
        }
        self.hold();
    }

    /// Goes to a text position: its page now, its line once that is known.
    pub(super) fn go_to(&mut self, at: Locator) {
        let line = self.line(at.chapter, at.offset);
        self.jump(at.chapter, line.unwrap_or(0.0));
        if line.is_none() && at.offset > 0 {
            self.seek = Some((at.chapter, at.offset));
        }
    }

    /// Where the text on screen starts.
    pub(super) fn top(&self) -> Locator {
        let place = self.place();
        if place.down <= 0.02 {
            return Locator::chapter(place.page);
        }
        self.locator_at(Point::new(0.0, 4.0))
            .unwrap_or(Locator::chapter(place.page))
    }

    /// Whether a text position is on screen, well above the bottom edge.
    pub(super) fn shows(&self, at: Locator) -> bool {
        let visible = self.rows.get(self.visible()).unwrap_or_default();
        let Some((_, r)) = visible.iter().find(|(page, _)| *page == at.chapter) else {
            return false;
        };
        let Some(line) = self.line(at.chapter, at.offset) else {
            // Its line is not known yet, but its page is there.
            return true;
        };
        let y = self.on_view(*r).y + line * self.scale;
        // A page shown whole has nothing further down to go to.
        let bottom = self.on_view(*r).y + r.height * self.scale;
        y >= -1.0 && (y <= self.view.height * 0.88 || bottom <= self.view.height + 1.0)
    }

    /// The side of the view a click turns the page to: right (`true`) or left.
    fn side_clicked(&self, x: f32) -> Option<bool> {
        let part = x / self.view.width.max(1.0);
        (!(0.35..=0.65).contains(&part)).then_some(part > 0.5)
    }

    /// Whether the text of every page has arrived.
    pub(super) fn knows_all_text(&self) -> bool {
        self.known >= self.sizes.len()
    }

    /// How far down its page the line with a text offset is.
    fn line(&self, page: usize, offset: usize) -> Option<f32> {
        let places = &self.texts.get(&page)?.places;
        let next = places.partition_point(|(o, _)| (*o as usize) < offset);
        places.get(next).or(places.last()).map(|(_, a)| a.y)
    }

    /// Re-arranges the pages after a change, keeping the place.
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let place = self.place();
        change(self);
        if self.is_open() {
            self.shown = place.page;
            self.arrange();
            self.restore(place);
        }
    }

    pub(super) fn resize(&mut self, window: Size) {
        let view = Size::new(
            window.width.max(1.0),
            (window.height - TOOLBAR - FOOTER).max(1.0),
        );
        if view != self.view {
            self.change(|v| v.view = view);
        }
    }

    pub(super) fn set_layout(&mut self, layout: PdfLayout) {
        if layout != self.layout {
            self.change(|v| v.layout = layout);
        }
    }

    fn set_direction(&mut self, right_to_left: bool) {
        self.touched = true;
        self.change(|v| v.direction = Some(right_to_left));
    }

    /// Zooms, keeping what is under `at` in place.
    fn zoom_by(&mut self, factor: f32, at: Point) {
        let under = self.camera + Vector::new(at.x, at.y) * (1.0 / self.scale);
        let scale = (self.scale * factor).clamp(*SCALES.start(), *SCALES.end());
        self.zoom = Zoom::Scale(scale);
        self.scale = scale;
        self.camera = under - Vector::new(at.x, at.y) * (1.0 / scale);
        self.hold();
    }

    fn set_zoom(&mut self, zoom: Zoom) {
        self.change(|v| v.zoom = zoom);
    }

    /// Moves the view by pixels. Returns whether it could.
    pub(super) fn pan(&mut self, by: Vector) -> bool {
        let before = self.camera;
        self.camera += by * (1.0 / self.scale);
        self.hold();
        let moved = self.camera != before;
        self.touched |= moved;
        moved
    }

    /// Goes to the next (`true`) or previous page or spread.
    pub(super) fn turn(&mut self, forward: bool) -> bool {
        if !self.is_open() {
            return false;
        }
        let (page, last) = (self.page(), self.sizes.len() - 1);
        let target = if self.layout == PdfLayout::Continuous {
            if forward {
                page + 1
            } else {
                page.wrapping_sub(1)
            }
        } else {
            let shown = self.together(self.shown);
            if forward {
                shown.end
            } else {
                shown.start.wrapping_sub(1)
            }
        };
        if target > last {
            return false;
        }
        self.jump(target, 0.0);
        true
    }

    /// Scrolls by a screen or a few lines; with one page at a time, the end of a page
    /// leads to the next one.
    pub(super) fn scroll(&mut self, dy: f32) {
        let before = self.camera.y;
        self.pan(Vector::new(0.0, dy));
        // Only the margin was left: that is the end of the page.
        if (self.camera.y - before).abs() < MARGIN
            && self.layout != PdfLayout::Continuous
            && self.turn(dy > 0.0)
            && dy < 0.0
        {
            self.camera.y = self.sheet.height;
            self.hold();
        }
    }

    /// Reading progress; 1 once the end of the last page has been reached.
    pub(super) fn progress(&self) -> f32 {
        if !self.is_open() {
            return 0.0;
        }
        let last = self
            .rows
            .last()
            .is_some_and(|(p, _)| p + 1 == self.sizes.len());
        let bottom = self.camera.y + self.view.height / self.scale;
        if self.touched && last && bottom >= self.sheet.height - MARGIN - 1.0 {
            return 1.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let progress = self.page() as f32 / self.sizes.len() as f32;
        progress
    }

    /// The page a slider position stands for.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub(super) fn page_at(&self, progress: f32) -> usize {
        let last = self.sizes.len().saturating_sub(1);
        ((progress * self.sizes.len() as f32) as usize).min(last)
    }

    /// First and last visible page.
    pub(super) fn visible_pages(&self) -> Option<(usize, usize)> {
        let rows = self.rows.get(self.visible())?;
        Some((rows.first()?.0, rows.last()?.0))
    }

    /// A page rectangle in the view.
    fn on_view(&self, r: Rectangle) -> Rectangle {
        Rectangle::new(
            Point::ORIGIN + (r.position() - self.camera) * self.scale,
            r.size() * self.scale,
        )
    }

    /// The page nearest to a point of the view, and the point on it in points.
    fn hit(&self, at: Point) -> Option<(usize, Point)> {
        let at = self.camera + Vector::new(at.x, at.y) * (1.0 / self.scale);
        let distance = |r: &Rectangle| {
            let dx = (r.x - at.x).max(at.x - r.x - r.width).max(0.0);
            let dy = (r.y - at.y).max(at.y - r.y - r.height).max(0.0);
            dx + dy
        };
        self.rows[self.visible()]
            .iter()
            .min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)))
            .map(|(page, r)| (*page, Point::new(at.x - r.x, at.y - r.y)))
    }

    /// The text position nearest to a point of the view.
    pub(super) fn locator_at(&self, at: Point) -> Option<Locator> {
        let (page, point) = self.hit(at)?;
        Some(Locator {
            chapter: page,
            block: 0,
            offset: self
                .texts
                .get(&page)
                .map_or(0, |t| t.position_at(point.x, point.y)),
        })
    }

    fn is_on_text(&self, at: Point) -> bool {
        self.hit(at)
            .and_then(|(page, p)| Some(self.texts.get(&page)?.is_on_text(p.x, p.y)))
            .unwrap_or(false)
    }

    fn link_at(&self, at: Point) -> Option<&Target> {
        let (page, p) = self.hit(at)?;
        self.texts.get(&page)?.link_at(p.x, p.y)
    }

    fn thumbnail_scale(&self, page: usize) -> f32 {
        let size = self.sizes[page];
        self.pixel_ratio * (THUMB_WIDTH / size.width).min((THUMB_ROW - 34.0) / size.height)
    }

    /// Pages whose thumbnails are on screen.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn thumbnails_visible(&self, window: f32) -> Range<usize> {
        let Some(offset) = self.thumbnails_shown else {
            return 0..0;
        };
        let first = (offset / THUMB_ROW).max(0.0) as usize * 2;
        let rows = (window / THUMB_ROW).ceil() as usize + 1;
        let last = self.sizes.len();
        first.min(last)..(first + rows * 2).min(last)
    }

    /// Asks the worker for the pictures and texts missing on screen, nearest first,
    /// and lets go of those far away.
    fn ask(&mut self) {
        if !self.is_open() {
            return;
        }
        self.clock += 1;
        let clock = self.clock;
        let visible = self.visible();
        let fine = self.scale * self.pixel_ratio;
        let screen = Rectangle::new(self.camera, self.view * (1.0 / self.scale));
        let around = visible.start.saturating_sub(1)..(visible.end + 1).min(self.rows.len());
        let mut wanted = Vec::new();
        for row in visible
            .clone()
            .chain(around.filter(|r| !visible.contains(r)))
        {
            let (page, r) = self.rows[row];
            let whole = r.width * r.height * fine * fine <= WHOLE_PAGE_PIXELS;
            let Some(part) = r.intersection(&screen).or(whole.then_some(r)) else {
                continue;
            };
            let needed = Area {
                x: part.x - r.x,
                y: part.y - r.y,
                width: part.width,
                height: part.height,
            };
            let mut found = false;
            for tile in self.tiles.iter_mut().filter(|t| t.page == page) {
                tile.used = clock;
                found |= (tile.scale / fine - 1.0).abs() < 0.005 && covers(tile.area, needed, 1.0);
            }
            if !found {
                wanted.push(Request {
                    page,
                    scale: fine,
                    area: (!whole).then(|| grown(needed, r.size())),
                });
            }
        }
        for page in self.thumbnails_visible(900.0) {
            if let Some(tile) = self.thumbnails.get_mut(&page) {
                tile.used = clock;
            } else {
                wanted.push(Request {
                    page,
                    scale: self.thumbnail_scale(page),
                    area: None,
                });
            }
        }
        let pages: Vec<usize> = self.rows[visible].iter().map(|(p, _)| *p).collect();
        if let (Some(first), Some(last)) = (pages.first(), pages.last()) {
            let near = first.saturating_sub(TEXT_REACH)..=last + TEXT_REACH;
            self.texts.retain(|page, _| near.contains(page));
        }
        let texts: Vec<usize> = pages
            .into_iter()
            .filter(|p| !self.texts.contains_key(p))
            .collect();
        if let Some(viewer) = &self.viewer {
            if wanted != self.asked {
                viewer.want_pictures(wanted.clone());
                self.asked = wanted;
            }
            if texts != self.asked_texts {
                viewer.want_texts(texts.clone());
                self.asked_texts = texts;
            }
        }
        self.forget();
    }

    /// Drops the pictures not seen for longest until the rest fits in memory.
    fn forget(&mut self) {
        let total = |v: &Self| -> usize {
            v.tiles
                .iter()
                .chain(v.thumbnails.values())
                .map(|t| t.bytes)
                .sum()
        };
        let mut bytes = total(self);
        while bytes > PICTURE_BYTES {
            let tile = (0..self.tiles.len())
                .min_by_key(|i| self.tiles[*i].used)
                .filter(|i| self.tiles[*i].used < self.clock);
            let thumbnail = self
                .thumbnails
                .iter()
                .min_by_key(|(_, t)| t.used)
                .filter(|(_, t)| t.used < self.clock)
                .map(|(page, t)| (*page, t.used));
            match (tile, thumbnail) {
                (Some(i), t) if t.is_none_or(|(_, used)| self.tiles[i].used <= used) => {
                    bytes -= self.tiles.remove(i).bytes;
                }
                (_, Some((page, _))) => {
                    bytes -= self.thumbnails.remove(&page).map_or(0, |t| t.bytes);
                }
                _ => break,
            }
        }
    }

    /// Takes a finished picture.
    fn drawn(&mut self, request: Request, mut tile: Tile) {
        self.asked.retain(|r| *r != request);
        tile.used = self.clock;
        if tile.whole
            && self
                .sizes
                .get(tile.page)
                .is_some_and(|_| (tile.scale - self.thumbnail_scale(tile.page)).abs() < 1e-6)
        {
            self.thumbnails.insert(tile.page, tile);
            return;
        }
        // A sharper picture replaces the others of its page; a part keeps the whole
        // page below it and the part next to it.
        let mut parts = 0;
        self.tiles.reverse();
        self.tiles.retain(|t| {
            if t.page != tile.page {
                return true;
            }
            if tile.whole {
                return false;
            }
            parts += usize::from(!t.whole);
            t.whole || ((t.scale - tile.scale).abs() < 1e-6 && parts < 3)
        });
        self.tiles.reverse();
        self.tiles.push(tile);
    }
}

/// Whether `area` contains `needed`, up to `slack` points.
fn covers(area: Area, needed: Area, slack: f32) -> bool {
    area.x <= needed.x + slack
        && area.y <= needed.y + slack
        && area.x + area.width >= needed.x + needed.width - slack
        && area.y + area.height >= needed.y + needed.height - slack
}

/// `area` with a margin around it for small movements, inside a page of `size`.
fn grown(area: Area, size: Size) -> Area {
    let (dx, dy) = (area.width * 0.25, area.height * 0.25);
    let (x, y) = ((area.x - dx).max(0.0), (area.y - dy).max(0.0));
    Area {
        x,
        y,
        width: (area.x + area.width + dx).min(size.width) - x,
        height: (area.y + area.height + dy).min(size.height) - y,
    }
}

impl Reader {
    /// Handles what is different for PDFs. Returns messages that are not.
    #[allow(clippy::too_many_lines)] // one arm per message
    pub(super) fn update_pdf(
        &mut self,
        message: Message,
        settings: &mut ReaderSettings,
        outcome: &mut Outcome,
    ) -> Option<Message> {
        let Some(pdf) = &mut self.pdf else {
            return Some(message);
        };
        match message {
            Message::Resized(size) => {
                self.size = size;
                pdf.resize(size);
            }
            Message::Next => {
                pdf.turn(true);
            }
            Message::Previous => {
                pdf.turn(false);
            }
            Message::ScrollBy(dy) => pdf.scroll(dy),
            Message::Bigger => pdf.zoom_by(ZOOM_STEP, pdf.view_center()),
            Message::Smaller => pdf.zoom_by(1.0 / ZOOM_STEP, pdf.view_center()),
            Message::SlideReleased => {
                if let Some(value) = self.slider.take() {
                    pdf.jump(pdf.page_at(value), 0.0);
                }
            }
            Message::DragScroll => {
                if let Some(dy) = self.drag_scroll(settings)
                    && self
                        .pdf
                        .as_mut()
                        .is_some_and(|pdf| pdf.pan(Vector::new(0.0, dy)))
                {
                    self.extend_selection(settings);
                    outcome.task = Some(Task::perform(
                        crate::app::blocking(|| std::thread::sleep(super::DRAG_SCROLL_STEP)),
                        |()| Message::DragScroll,
                    ));
                } else if let Some(drag) = &mut self.drag {
                    drag.scrolling = false;
                }
            }
            Message::Pdf(message) => match message {
                PdfMessage::Worker(ticket, work) => {
                    if ticket == pdf.ticket {
                        self.pdf_work(work, settings, outcome);
                    }
                }
                PdfMessage::Canvas(action) => outcome.task = self.pdf_action(action, settings),
                PdfMessage::PixelRatio(ratio) => pdf.pixel_ratio = ratio.max(0.5),
                PdfMessage::SetZoom(zoom) => pdf.set_zoom(zoom),
                PdfMessage::ZoomBy(factor) => pdf.zoom_by(factor, pdf.view_center()),
                PdfMessage::SetLayout(layout) => {
                    if pdf.comic {
                        settings.comic_layout = layout;
                    } else {
                        settings.pdf_layout = layout;
                    }
                    outcome.settings_changed = true;
                }
                PdfMessage::SetDirection(right_to_left) => pdf.set_direction(right_to_left),
                PdfMessage::Jump(page, down) => {
                    self.panel = None;
                    pdf.jump(page, down);
                }
                PdfMessage::Thumbnails(offset) => pdf.thumbnails_shown = Some(offset),
                PdfMessage::Password(password) => pdf.password = password,
                PdfMessage::Unlock => outcome.task = Some(pdf.open(self.book.path.clone())),
            },
            other => return Some(other),
        }
        None
    }

    fn pdf_work(&mut self, work: Work, settings: &ReaderSettings, outcome: &mut Outcome) {
        let Some(pdf) = &mut self.pdf else { return };
        match work {
            Work::Opened(Ok(info)) => {
                pdf.state = State::Open;
                pdf.sizes = info.sizes.iter().map(|(w, h)| Size::new(*w, *h)).collect();
                pdf.tops = info.outline.iter().map(|e| e.top).collect();
                pdf.right_to_left = info.right_to_left;
                pdf.layout = pdf.wanted_layout(settings);
                pdf.find_spreads();
                let contents = info
                    .outline
                    .into_iter()
                    .map(|entry| Contents {
                        title: entry.title,
                        locator: Locator::chapter(entry.page),
                        level: entry.level,
                    })
                    .collect();
                let doc = Book::paged(self.book.title.clone(), pdf.sizes.len(), contents);
                self.document = Document::Ready(std::sync::Arc::new(doc));
                if pdf.sizes.is_empty() {
                    self.document = Document::Failed("It has no pages.".into());
                    return;
                }
                let start = pdf.start.take().unwrap_or(Place {
                    page: 0,
                    down: -0.02,
                    zoom: pdf.zoom,
                    right_to_left: pdf.direction,
                });
                pdf.resize(self.size);
                pdf.arrange();
                pdf.restore(start);
            }
            Work::Opened(Err(OpenError::Password)) => {
                let wrong = pdf.ticket > 1;
                pdf.state = State::Locked(wrong);
                outcome.task = Some(iced::widget::operation::focus(PASSWORD_ID));
            }
            Work::Opened(Err(error)) => self.document = Document::Failed(error.to_string()),
            Work::Picture(request, tile) => pdf.drawn(request, tile),
            Work::Text(page, text) => {
                pdf.asked_texts.retain(|p| *p != page);
                pdf.texts.insert(page, text);
                if let Some((wanted, offset)) = pdf.seek
                    && wanted == page
                    && let Some(line) = pdf.line(page, offset)
                {
                    pdf.jump(page, line);
                }
            }
            Work::Plain(page, text) => {
                let Document::Ready(doc) = &mut self.document else {
                    return;
                };
                let doc = std::sync::Arc::make_mut(doc);
                doc.set_page_text(page, text);
                self.notes.place_page(doc, page);
                if page + 1 == doc.chapters.len() {
                    // Everything is known: find what is not where it was, and
                    // complete a search that was faster than the text.
                    let moved = self.notes.place(doc);
                    outcome
                        .edits
                        .extend(moved.into_iter().map(|a| Edit::Save(Box::new(a))));
                    outcome.task = self.repeat_search();
                }
                if let Some(pdf) = &mut self.pdf {
                    pdf.known = page + 1;
                }
                self.text_arrived(settings, outcome);
            }
        }
    }

    fn pdf_action(&mut self, action: Action, settings: &ReaderSettings) -> Option<Task<Message>> {
        let pdf = self.pdf.as_mut()?;
        let in_window = |p: Point| p + Vector::new(0.0, TOOLBAR);
        let (at, clicks, extend, menu) = match action {
            Action::Pan(by) => {
                pdf.pan(by);
                self.notes.bar = None;
                self.extend_selection(settings);
                return None;
            }
            Action::Zoom { factor, at } => {
                pdf.zoom_by(factor, at);
                self.notes.bar = None;
                return None;
            }
            Action::Drag(p) => return self.pointer(Pointer::Drag(in_window(p)), settings),
            Action::Release => {
                let target = pdf.pressed_target.take();
                let on_text = pdf.pressed_on_text;
                let clicked = self
                    .drag
                    .as_ref()
                    .is_some_and(crate::selection::Drag::is_click);
                if clicked && let Some((page, down)) = target {
                    self.drag = None;
                    self.pdf.as_mut()?.jump(page, down);
                    return None;
                }
                if clicked && !on_text && self.drag.as_ref()?.press.link.is_none() {
                    let at = self.drag.take()?.press.position;
                    if pdf.comic
                        && let Some(right) = pdf.side_clicked(at.x)
                    {
                        pdf.turn(right != pdf.reads_right_to_left());
                    }
                    return None;
                }
                return self.pointer(Pointer::Release, settings);
            }
            Action::Press { at, clicks, extend } => (at, clicks, extend, false),
            Action::Menu(at) => (at, 1, false, true),
        };
        let position = pdf.locator_at(at)?;
        pdf.pressed_on_text = pdf.is_on_text(at);
        let mut link = None;
        pdf.pressed_target = None;
        match pdf.link_at(at).cloned() {
            Some(Target::Page(page, down)) => pdf.pressed_target = Some((page, down)),
            Some(Target::Uri(uri)) => link = Some(Link::External(uri)),
            None => {}
        }
        if menu && !pdf.pressed_on_text {
            return None;
        }
        let press = Press {
            at: position,
            link,
            image: false,
            clicks,
            extend,
            position: in_window(at),
            origin: Point::ORIGIN,
            viewport: Rectangle::with_size(pdf.view),
            page: position.chapter,
        };
        self.pointer(
            if menu {
                Pointer::Menu(press)
            } else {
                Pointer::Press(press)
            },
            settings,
        )
    }

    /// Brings the PDF up to date after any message: its place and what it needs.
    pub(super) fn refresh_pdf(&mut self, settings: &ReaderSettings) {
        if let Some(pdf) = &mut self.pdf
            && pdf.is_open()
        {
            pdf.set_layout(pdf.wanted_layout(settings));
            let pages = self.panel == Some(super::Panel::Contents) && self.notes.shows_pages();
            if !pages {
                pdf.thumbnails_shown = None;
            } else if pdf.thumbnails_shown.is_none() {
                pdf.thumbnails_shown = Some(pdf.thumbnail_offset());
            }
            self.location = Locator::chapter(pdf.page());
            pdf.ask();
        }
    }

    /// The document's pages, or the password question.
    pub(super) fn pdf_body<'a>(&'a self, pdf: &'a PdfView) -> Option<Element<'a, Message>> {
        if let State::Locked(wrong) = pdf.state {
            return Some(password_question(&pdf.password, wrong));
        }
        if !pdf.is_open() {
            return None;
        }
        // Pages are paper: marks look as on a light page in every theme.
        let paper = palette(folio_core::ReaderTheme::White, false);
        let pages = pdf.rows[pdf.visible()]
            .iter()
            .map(|(page, _)| (*page, self.marks_on(*page, paper)))
            .collect();
        Some(Element::new(Canvas { pdf, pages }))
    }

    /// The view settings of a PDF.
    pub(super) fn pdf_panel<'a>(
        &self,
        pdf: &PdfView,
        settings: &ReaderSettings,
    ) -> Element<'a, Message> {
        let label = |s: &'static str| {
            text(s)
                .size(text_size::CALLOUT)
                .font(ui_font_weight(font::Weight::Semibold))
        };
        let choice = |name: &'static str, selected: bool, message: PdfMessage| {
            button(
                text(name)
                    .size(text_size::CALLOUT + 1.0)
                    .font(ui_font())
                    .center()
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding([5, 2])
            .on_press(Message::Pdf(message))
            .style(move |theme: &Theme, status| {
                if selected {
                    accent_button_style(theme, status)
                } else {
                    push_button_style(theme, status)
                }
            })
        };
        let layout = |name, value| {
            choice(
                name,
                pdf.wanted_layout(settings) == value,
                PdfMessage::SetLayout(value),
            )
        };
        let rtl = pdf.reads_right_to_left();
        let direction = pdf.is_comic().then(|| {
            column![
                label("Reading"),
                row![
                    choice("Left to Right", !rtl, PdfMessage::SetDirection(false)),
                    choice("Right to Left", rtl, PdfMessage::SetDirection(true)),
                ]
                .spacing(6),
            ]
            .spacing(10)
        });
        let zoom = |name, value: Zoom| choice(name, pdf.zoom == value, PdfMessage::SetZoom(value));
        column![
            label("Pages"),
            row![
                layout("Continuous", PdfLayout::Continuous),
                layout("Single", PdfLayout::Single),
                layout("Two Pages", PdfLayout::Double),
            ]
            .spacing(6),
            label("Zoom"),
            row![
                zoom("Fit Width", Zoom::Width),
                zoom("Fit Page", Zoom::Page),
                zoom("100%", Zoom::Scale(1.0)),
            ]
            .spacing(6),
            row![
                push_button("−", Some(Message::Pdf(PdfMessage::ZoomBy(1.0 / ZOOM_STEP)))),
                container(
                    text(format!("{:.0}%", pdf.scale * 100.0))
                        .size(text_size::BODY)
                        .font(ui_font())
                )
                .center_x(Length::Fill),
                push_button("+", Some(Message::Pdf(PdfMessage::ZoomBy(ZOOM_STEP)))),
            ]
            .align_y(Alignment::Center),
        ]
        .push(direction)
        .push(self.aloud_settings(settings))
        .spacing(10)
        .width(300)
        .into()
    }

    /// The thumbnails of all pages, two in a row. Only those on screen are built, as
    /// documents can have thousands.
    pub(super) fn thumbnails<'a>(&'a self, pdf: &'a PdfView) -> Element<'a, Message> {
        let height = (self.size.height - 170.0).max(160.0);
        let range = pdf.thumbnails_visible(height);
        let rows = pdf.sizes.len().div_ceil(2);
        #[allow(clippy::cast_precision_loss)]
        let space_of = |rows: usize| space().height(rows as f32 * THUMB_ROW);
        let current = pdf.page();
        let mut list = Column::new().push(space_of(range.start / 2));
        for first in range.clone().step_by(2) {
            let cells = (first..first + 2).map(|page| -> Element<'a, Message> {
                if page >= pdf.sizes.len() {
                    return space().width(Length::Fill).into();
                }
                let size = pdf.sizes[page] * (pdf.thumbnail_scale(page) / pdf.pixel_ratio);
                let picture: Element<'a, Message> = match pdf.thumbnails.get(&page) {
                    Some(tile) => iced::widget::image(tile.handle.clone())
                        .width(size.width)
                        .height(size.height)
                        .into(),
                    None => space().width(size.width).height(size.height).into(),
                };
                let paper =
                    container(picture)
                        .padding(3)
                        .style(move |theme: &Theme| container::Style {
                            // The frame of the current page.
                            background: (page == current)
                                .then(|| folio_aqua::theme::tokens(theme).accent.into()),
                            ..container::Style::default()
                        });
                let cell = column![
                    paper,
                    text(page + 1)
                        .size(text_size::FOOTNOTE + 1.0)
                        .font(ui_font()),
                ]
                .spacing(4)
                .align_x(Alignment::Center);
                button(
                    container(cell)
                        .center_x(Length::Fill)
                        .align_bottom(THUMB_ROW - 6.0),
                )
                .width(Length::Fill)
                .padding(0)
                .on_press(Message::Pdf(PdfMessage::Jump(page, 0.0)))
                .style(|theme: &Theme, _| button::Style {
                    text_color: folio_aqua::theme::tokens(theme).secondary_label,
                    ..button::Style::default()
                })
                .into()
            });
            list = list.push(Row::with_children(cells).height(THUMB_ROW));
        }
        list = list.push(space_of(rows.saturating_sub(range.end.div_ceil(2))));
        scrollable(list.padding(Padding {
            right: 10.0,
            ..Padding::ZERO
        }))
        .id(THUMBS_ID)
        .on_scroll(|v| Message::Pdf(PdfMessage::Thumbnails(v.absolute_offset().y)))
        .height(height)
        .into()
    }

    /// Scrolls the thumbnails to the current page.
    pub(super) fn scroll_thumbnails(&self) -> Option<Task<Message>> {
        let y = self.pdf.as_ref()?.thumbnail_offset();
        Some(iced::widget::operation::scroll_to(
            THUMBS_ID,
            scrollable::AbsoluteOffset { x: 0.0, y },
        ))
    }

    /// The footer's text.
    pub(super) fn pdf_label(&self, pdf: &PdfView) -> String {
        let total = pdf.sizes.len();
        if let Some(value) = self.slider {
            return format!("Page {} of {total}", pdf.page_at(value) + 1);
        }
        let pages = pdf.together(pdf.page());
        let pages = if pdf.layout == PdfLayout::Double && pages.len() == 2 {
            format!("Pages {}–{} of {total}", pages.start + 1, pages.end)
        } else {
            format!("Page {} of {total}", pdf.page() + 1)
        };
        format!("{pages} · {:.0}%", pdf.scale * 100.0)
    }
}

impl PdfView {
    fn view_center(&self) -> Point {
        Point::new(self.view.width / 2.0, self.view.height / 2.0)
    }

    pub(super) fn entry_top(&self, entry: usize) -> f32 {
        self.tops.get(entry).copied().unwrap_or(0.0)
    }

    #[allow(clippy::cast_precision_loss)]
    fn thumbnail_offset(&self) -> f32 {
        ((self.page() / 2) as f32 * THUMB_ROW - THUMB_ROW).max(0.0)
    }
}

fn password_question(password: &str, wrong: bool) -> Element<'_, Message> {
    let note = if wrong {
        "That password does not open it. Please try again."
    } else {
        "Enter its password to read it. Folio does not store it."
    };
    let unlock = (!password.is_empty()).then_some(Message::Pdf(PdfMessage::Unlock));
    container(
        column![
            text("This PDF is locked")
                .size(text_size::TITLE)
                .font(ui_font_weight(font::Weight::Semibold)),
            text(note).size(text_size::BODY).font(ui_font()),
            text_input("Password", password)
                .id(PASSWORD_ID)
                .secure(true)
                .on_input(|p| Message::Pdf(PdfMessage::Password(p)))
                .on_submit_maybe(unlock.clone())
                .font(ui_font())
                .size(text_size::BODY + 1.0)
                .width(260),
            accent_button("Open", unlock),
        ]
        .spacing(14)
        .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .into()
}

/// The colour that looks like `color` on white paper but covers print as little as
/// possible: marks lie above the picture of the page, text included.
fn ink(color: Color) -> Color {
    let on_paper = |c: f32| 1.0 - color.a * (1.0 - c);
    let [r, g, b] = [color.r, color.g, color.b].map(on_paper);
    let a = 1.0 - r.min(g).min(b);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let pure = |c: f32| ((c - 1.0 + a) / a).clamp(0.0, 1.0);
    Color::from_rgba(pure(r), pure(g), pure(b), a)
}

/// What is marked on a page, and the signs in its margin.
type Marks = (Vec<Mark>, Vec<Flag>);

/// Draws the pages on screen with their marks.
struct Canvas<'a> {
    pdf: &'a PdfView,
    /// Marks and margin signs of each visible page.
    pages: Vec<(usize, Marks)>,
}

#[derive(Debug, Default)]
struct CanvasState {
    pressed: bool,
    last_click: Option<mouse::Click>,
    modifiers: keyboard::Modifiers,
}

impl CanvasState {
    /// What turning the wheel at `at` does: scroll, or zoom with the command key.
    fn wheel(&self, delta: mouse::ScrollDelta, at: Point) -> Action {
        let by = match delta {
            mouse::ScrollDelta::Lines { x, y } => Vector::new(x, y) * 50.0,
            mouse::ScrollDelta::Pixels { x, y } => Vector::new(x, y),
        };
        if self.modifiers.command() {
            Action::Zoom {
                factor: (by.y * 0.006).exp(),
                at,
            }
        } else {
            Action::Pan(by * -1.0)
        }
    }
}

impl Canvas<'_> {
    fn draw_marks(&self, renderer: &mut iced::Renderer, origin: Vector) {
        let pdf = self.pdf;
        for (page, (marks, flags)) in &self.pages {
            let Some((_, r)) = pdf.rows.iter().find(|(p, _)| p == page) else {
                continue;
            };
            let place = |a: &Area| {
                let on_sheet = Rectangle::new(
                    Point::new(r.x + a.x, r.y + a.y),
                    Size::new(a.width, a.height),
                );
                pdf.on_view(on_sheet) + origin
            };
            let mut fill = |bounds: Rectangle, color: Color, radius: f32| {
                renderer.fill_quad(
                    Quad {
                        bounds,
                        border: Border::default().rounded(radius),
                        ..Quad::default()
                    },
                    color,
                );
            };
            let text = pdf.texts.get(page);
            for mark in marks {
                let here = |at: Locator| match at.chapter.cmp(page) {
                    std::cmp::Ordering::Less => 0,
                    std::cmp::Ordering::Equal => at.offset,
                    std::cmp::Ordering::Greater => usize::MAX,
                };
                for area in text
                    .map(|t| t.areas(here(mark.start), here(mark.end)))
                    .unwrap_or_default()
                {
                    let mut bounds = place(&area);
                    if mark.style == MarkStyle::Underline {
                        bounds.y += bounds.height - 1.0;
                        bounds.height = 2.0;
                    }
                    fill(bounds, ink(mark.color), 0.0);
                }
            }
            let paper = pdf.on_view(*r) + origin;
            for flag in flags.iter().filter(|f| f.at.chapter == *page) {
                if flag.ribbon {
                    let at = Point::new(paper.x + paper.width - 26.0, paper.y - 2.0);
                    fill(Rectangle::new(at, Size::new(12.0, 28.0)), flag.color, 2.5);
                } else if let Some(line) = pdf.line(*page, flag.at.offset) {
                    let y = paper.y + line * pdf.scale + 1.0;
                    let at = Point::new(paper.x + 6.0, y);
                    fill(Rectangle::new(at, Size::new(10.0, 10.0)), flag.color, 2.5);
                }
            }
        }
    }
}

impl Widget<Message, Theme, iced::Renderer> for Canvas<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<CanvasState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(CanvasState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::image::Renderer as _;
        let bounds = layout.bounds();
        let origin = Vector::new(bounds.x, bounds.y);
        let pdf = self.pdf;
        renderer.with_layer(bounds, |renderer| {
            for (page, r) in &pdf.rows[pdf.visible()] {
                renderer.fill_quad(
                    Quad {
                        bounds: pdf.on_view(*r) + origin,
                        shadow: Shadow {
                            color: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                            offset: Vector::new(0.0, 1.0),
                            blur_radius: 6.0,
                        },
                        ..Quad::default()
                    },
                    Color::WHITE,
                );
                let tiles = pdf.tiles.iter().filter(|t| t.page == *page);
                let has_whole = tiles.clone().any(|t| t.whole);
                let thumbnail = pdf.thumbnails.get(page).filter(|_| !has_whole);
                for tile in thumbnail.into_iter().chain(tiles) {
                    let a = tile.area;
                    let on_sheet = Rectangle::new(
                        Point::new(r.x + a.x, r.y + a.y),
                        Size::new(a.width, a.height),
                    );
                    renderer.draw_image(
                        image::Image::new(tile.handle.clone()),
                        pdf.on_view(on_sheet) + origin,
                        bounds,
                    );
                }
            }
        });
        renderer.with_layer(bounds, |renderer| {
            self.draw_marks(renderer, origin);
            // Where the view is on a sheet taller than the window.
            let shown = pdf.view.height / pdf.scale / pdf.sheet.height.max(1.0);
            if shown < 0.999 {
                let height = (bounds.height * shown).max(28.0);
                let room = bounds.height - height;
                let at = pdf.camera.y / (pdf.sheet.height - pdf.view.height / pdf.scale);
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new(
                                bounds.x + bounds.width - 9.0,
                                bounds.y + room * at.clamp(0.0, 1.0),
                            ),
                            Size::new(6.0, height),
                        ),
                        border: Border::default().rounded(3.0),
                        ..Quad::default()
                    },
                    Color::from_rgba(0.5, 0.5, 0.5, 0.6),
                );
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        use iced::Event;
        let state = tree.state.downcast_mut::<CanvasState>();
        let bounds = layout.bounds();
        let mut publish = |action| shell.publish(Message::Pdf(PdfMessage::Canvas(action)));
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                return;
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.pressed => {
                publish(Action::Drag(*position - Vector::new(bounds.x, bounds.y)));
                return;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                publish(Action::Release);
                return;
            }
            _ => {}
        }
        let Some(at) = cursor.position_in(bounds) else {
            return;
        };
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                publish(state.wheel(*delta, at));
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
                state.last_click = Some(click);
                state.pressed = true;
                publish(Action::Press {
                    at,
                    clicks: match click.kind() {
                        mouse::click::Kind::Single => 1,
                        mouse::click::Kind::Double => 2,
                        mouse::click::Kind::Triple => 3,
                    },
                    extend: state.modifiers.shift(),
                });
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                publish(Action::Menu(at));
            }
            _ => return,
        }
        shell.capture_event();
    }

    fn mouse_interaction(
        &self,
        _tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        match cursor.position_in(layout.bounds()) {
            Some(at) if self.pdf.link_at(at).is_some() => mouse::Interaction::Pointer,
            Some(at) if self.pdf.is_on_text(at) => mouse::Interaction::Text,
            _ => mouse::Interaction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(pages: &[(f32, f32)], layout: PdfLayout) -> PdfView {
        let mut pdf = PdfView::new(None, false);
        pdf.state = State::Open;
        pdf.sizes = pages.iter().map(|(w, h)| Size::new(*w, *h)).collect();
        pdf.layout = layout;
        pdf.find_spreads();
        pdf.resize(Size::new(1000.0, 700.0 + TOOLBAR + FOOTER));
        pdf.arrange();
        pdf.restore(Place {
            page: 0,
            down: 0.0,
            zoom: Zoom::Width,
            right_to_left: None,
        });
        pdf
    }

    fn tile(page: usize, scale: f32, bytes: usize, whole: bool) -> Tile {
        Tile {
            page,
            scale,
            area: Area {
                x: 0.0,
                y: 0.0,
                width: 600.0,
                height: 800.0,
            },
            whole,
            handle: image::Handle::from_rgba(1, 1, vec![0; 4]),
            bytes,
            used: 0,
        }
    }

    /// A reader showing a PDF whose pages say "Line one / Line two", with characters
    /// 10 points wide and lines 20 points apart, starting at (50, 100).
    fn reader(pages: usize) -> (Reader, ReaderSettings) {
        let mut book = super::super::tests::sample_book();
        book.kind = folio_core::Kind::Pdf;
        let mut reader = Reader::new(book);
        let mut settings = ReaderSettings::default();
        reader.size = Size::new(1000.0, 700.0 + TOOLBAR + FOOTER);
        let mut send = |work| {
            let message = Message::Pdf(PdfMessage::Worker(0, work));
            reader.update(message, &mut settings)
        };
        send(Work::Opened(Ok(pdf::Info {
            sizes: vec![(600.0, 800.0); pages],
            outline: vec![pdf::OutlineEntry {
                title: "Part two".into(),
                level: 0,
                page: 1,
                top: 400.0,
            }],
            right_to_left: false,
        })));
        let text = "Line one\nLine two";
        for page in 0..pages {
            let mut placed = PageText {
                text: text.into(),
                ..PageText::default()
            };
            let (mut x, mut y) = (50.0, 100.0);
            for (i, c) in text.char_indices() {
                if c == '\n' {
                    (x, y) = (50.0, y + 20.0);
                    continue;
                }
                let area = Area {
                    x,
                    y,
                    width: 10.0,
                    height: 12.0,
                };
                placed.places.push((u32::try_from(i).unwrap(), area));
                x += 10.0;
            }
            let link = Area {
                x: 300.0,
                y: 300.0,
                width: 100.0,
                height: 20.0,
            };
            placed.links.push((link, Target::Page(pages - 1, 200.0)));
            send(Work::Text(page, placed));
            send(Work::Plain(page, text.into()));
        }
        (reader, settings)
    }

    /// Where a point of a page is in the view.
    fn on_view(reader: &Reader, page: usize, x: f32, y: f32) -> Point {
        let pdf = reader.pdf.as_ref().unwrap();
        let (_, r) = pdf.rows.iter().find(|(p, _)| *p == page).unwrap();
        let r = Rectangle::new(Point::new(r.x + x, r.y + y), Size::ZERO);
        pdf.on_view(r).position()
    }

    fn act(reader: &mut Reader, settings: &mut ReaderSettings, action: Action) -> Outcome {
        reader.update(Message::Pdf(PdfMessage::Canvas(action)), settings)
    }

    fn click(at: Point, clicks: u8) -> Action {
        Action::Press {
            at,
            clicks,
            extend: false,
        }
    }

    #[test]
    fn text_is_selected_and_marked_like_in_books() {
        use super::super::notes::NotesMessage;
        use folio_core::{MarkColor, MarkKind};
        let (mut reader, mut settings) = reader(3);
        let start = on_view(&reader, 0, 101.0, 105.0);
        act(&mut reader, &mut settings, click(start, 1));
        let end = on_view(&reader, 0, 89.0, 125.0);
        act(&mut reader, &mut settings, Action::Drag(end));
        act(&mut reader, &mut settings, Action::Release);
        assert_eq!(reader.selected_text().as_deref(), Some("one\nLine"));
        let yellow = NotesMessage::Mark(MarkKind::Highlight, MarkColor::Yellow);
        let outcome = reader.update(Message::Notes(yellow), &mut settings);
        assert!(matches!(&outcome.edits[..], [Edit::Save(a)] if a.text == "one\nLine"));
        let (marks, _) = reader.marks_on(0, palette(folio_core::ReaderTheme::White, false));
        assert_eq!(marks.len(), 1);

        // A double click takes a word, a triple click a line.
        let at = on_view(&reader, 0, 115.0, 125.0);
        act(&mut reader, &mut settings, click(at, 2));
        assert_eq!(reader.selected_text().as_deref(), Some("two"));
        act(&mut reader, &mut settings, Action::Release);
        act(&mut reader, &mut settings, click(at, 3));
        assert_eq!(reader.selected_text().as_deref(), Some("Line two"));
        act(&mut reader, &mut settings, Action::Release);
        // A click beside the text clears the selection and opens nothing.
        let margin = on_view(&reader, 0, 500.0, 600.0);
        act(&mut reader, &mut settings, click(margin, 1));
        act(&mut reader, &mut settings, Action::Release);
        assert_eq!(reader.selected_text(), None);
    }

    #[test]
    fn reading_aloud_waits_for_the_text() {
        use super::super::aloud::{AloudMessage, Speech};
        let (mut reader, mut settings) = reader(3);
        let mut act = |reader: &mut Reader, message| {
            reader.update(Message::Aloud(message), &mut settings).speech
        };
        let words = Some(Speech::Say("Line one Line two".into()));
        assert_eq!(act(&mut reader, AloudMessage::Toggle), words);
        // The text of the next page has not arrived yet.
        reader.pdf.as_mut().unwrap().known = 1;
        let Document::Ready(doc) = &mut reader.document else {
            unreachable!()
        };
        let doc = std::sync::Arc::make_mut(doc);
        doc.set_page_text(1, String::new());
        doc.set_page_text(2, String::new());
        assert_eq!(act(&mut reader, AloudMessage::Ended), Some(Speech::Silence));
        assert!(reader.is_reading_aloud(), "it goes on by itself");
        let mut settings = ReaderSettings::default();
        let mut arrive = |page, text: &str| {
            let work = Work::Plain(page, text.into());
            let message = Message::Pdf(PdfMessage::Worker(0, work));
            reader.update(message, &mut settings).speech
        };
        assert_eq!(arrive(1, ""), Some(Speech::Silence), "a page without text");
        assert_eq!(arrive(2, "The end."), Some(Speech::Say("The end.".into())));
        assert_eq!(reader.pdf.as_ref().unwrap().page(), 2, "its page is shown");
    }

    #[test]
    fn links_outline_and_search_go_to_their_places() {
        let (mut reader, mut settings) = reader(5);
        let at = on_view(&reader, 0, 350.0, 310.0);
        act(&mut reader, &mut settings, click(at, 1));
        act(&mut reader, &mut settings, Action::Release);
        assert_eq!(reader.location.chapter, 4);
        reader.update(Message::Pdf(PdfMessage::Jump(1, 400.0)), &mut settings);
        assert_eq!(reader.location.chapter, 1);
        assert!(on_view(&reader, 1, 0.0, 400.0).y < 100.0);

        // A page whose text is not at hand yet is shown first, its line after that.
        let pdf = reader.pdf.as_mut().unwrap();
        let text = pdf.texts.remove(&3).unwrap();
        let before = text.places.last().unwrap().1.y;
        let target = Locator {
            chapter: 3,
            block: 0,
            offset: 12,
        };
        reader.update(Message::GoTo(target), &mut settings);
        assert!(reader.pdf.as_ref().unwrap().seek.is_some());
        let work = PdfMessage::Worker(0, Work::Text(3, text));
        reader.update(Message::Pdf(work), &mut settings);
        assert!(reader.pdf.as_ref().unwrap().seek.is_none());
        assert!(
            (on_view(&reader, 3, 0.0, before).y - 36.0 * reader.pdf.unwrap().scale).abs() < 1.0
        );
    }

    #[test]
    fn locked_documents_ask_until_the_password_fits() {
        let mut book = super::super::tests::sample_book();
        book.kind = folio_core::Kind::Pdf;
        book.location = Some("pdf:2/0.5000/width".into());
        let mut reader = Reader::new(book);
        let mut settings = ReaderSettings::default();
        let locked = || PdfMessage::Worker(0, Work::Opened(Err(OpenError::Password)));
        let outcome = reader.update(Message::Pdf(locked()), &mut settings);
        assert!(outcome.task.is_some(), "the password field is focused");
        assert_eq!(reader.pdf.as_ref().unwrap().state, State::Locked(false));
        // Closing it unread keeps the stored place.
        assert_eq!(
            reader.stored_location().as_deref(),
            Some("pdf:2/0.5000/width")
        );
        let typed = PdfMessage::Password("secret".into());
        reader.update(Message::Pdf(typed), &mut settings);
        reader.update(Message::Pdf(PdfMessage::Unlock), &mut settings);
        let pdf = reader.pdf.as_ref().unwrap();
        assert!(pdf.password.is_empty(), "it is not kept");
        assert_eq!((&pdf.state, pdf.ticket), (&State::Opening, 1));
        // An answer to an earlier attempt is ignored.
        reader.update(Message::Pdf(locked()), &mut settings);
        assert_eq!(reader.pdf.unwrap().state, State::Opening);
    }

    #[test]
    fn the_wheel_zooms_with_the_command_key() {
        let mut state = CanvasState::default();
        let up = mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 };
        let down = mouse::ScrollDelta::Pixels { x: 0.0, y: -50.0 };
        assert!(matches!(state.wheel(up, Point::ORIGIN), Action::Pan(by) if by.y < 0.0));
        state.modifiers = keyboard::Modifiers::COMMAND;
        let factor = |action| match action {
            Action::Zoom { factor, .. } => factor,
            _ => 0.0,
        };
        let (closer, away) = (
            factor(state.wheel(up, Point::ORIGIN)),
            factor(state.wheel(down, Point::ORIGIN)),
        );
        assert!(closer > 1.0 && away > 0.0);
        assert!(
            (closer * away - 1.0).abs() < 1e-5,
            "both ways by the same step"
        );
    }

    #[test]
    fn marks_leave_print_readable() {
        let mark = Color::from_rgba(1.0, 0.8, 0.3, 0.5);
        let ink = ink(mark);
        let over = |c: Color, paper: f32| [c.r, c.g, c.b].map(|v| paper * (1.0 - c.a) + v * c.a);
        for (a, b) in over(mark, 1.0).into_iter().zip(over(ink, 1.0)) {
            assert!((a - b).abs() < 1e-5, "the same on paper");
        }
        let light = |c: Color| over(c, 0.0).iter().sum::<f32>();
        assert!(light(ink) < light(mark) * 0.6, "print stays darker");
    }

    #[test]
    fn wide_pages_stand_alone_in_spreads() {
        let (tall, wide) = ((600.0, 800.0), (1200.0, 800.0));
        let pdf = view(
            &[tall, tall, tall, wide, tall, tall, tall],
            PdfLayout::Double,
        );
        assert_eq!(pdf.spreads, [0, 1, 3, 4, 6]);
        assert_eq!(pdf.together(2), 1..3);
        assert_eq!(pdf.together(3), 3..4);
        assert_eq!(pdf.together(5), 4..6);
        assert_eq!(pdf.together(6), 6..7);
    }

    #[test]
    fn comics_can_read_right_to_left() {
        let mut pdf = view(&[(600.0, 800.0); 5], PdfLayout::Double);
        pdf.comic = true;
        pdf.jump(1, 0.0);
        let x = |pdf: &PdfView, page| pdf.rows.iter().find(|(p, _)| *p == page).unwrap().1.x;
        assert!(x(&pdf, 1) < x(&pdf, 2));
        pdf.right_to_left = true;
        pdf.jump(1, 0.0);
        assert!(x(&pdf, 1) > x(&pdf, 2), "the first page is on the right");
        pdf.set_direction(false);
        assert!(x(&pdf, 1) < x(&pdf, 2));
        let stored: Place = pdf.location().unwrap().parse().unwrap();
        assert_eq!(stored.right_to_left, Some(false));
        assert!(!PdfView::new(pdf.location().as_deref(), true).reads_right_to_left());
    }

    #[test]
    fn clicking_a_side_turns_a_comic() {
        let (mut reader, mut settings) = reader(4);
        reader.pdf.as_mut().unwrap().comic = true;
        settings.comic_layout = PdfLayout::Single;
        reader.refresh_pdf(&settings);
        let mut click_at = |reader: &mut Reader, x: f32| {
            act(reader, &mut settings, click(Point::new(x, 650.0), 1));
            act(reader, &mut settings, Action::Release);
            reader.pdf.as_ref().unwrap().page()
        };
        assert_eq!(click_at(&mut reader, 950.0), 1);
        assert_eq!(click_at(&mut reader, 500.0), 1, "the middle does nothing");
        assert_eq!(click_at(&mut reader, 950.0), 2);
        assert_eq!(click_at(&mut reader, 50.0), 1);
        reader.pdf.as_mut().unwrap().set_direction(true);
        assert_eq!(click_at(&mut reader, 50.0), 2);
    }

    #[test]
    fn places_round_trip() {
        for zoom in [Zoom::Width, Zoom::Page, Zoom::Scale(1.25)] {
            for right_to_left in [None, Some(true), Some(false)] {
                let place = Place {
                    page: 12,
                    down: 0.5,
                    zoom,
                    right_to_left,
                };
                assert_eq!(place.to_string().parse(), Ok(place));
            }
        }
        assert_eq!(
            "pdf:3/0.0000/page"
                .parse::<Place>()
                .map(|p| p.right_to_left),
            Ok(None),
            "places stored by Folio 0.9 still read"
        );
        for bad in [
            "epub:1/2/3",
            "pdf:",
            "pdf:1/x/width",
            "pdf:1/NaN/page",
            "pdf:1/0.5",
        ] {
            assert!(bad.parse::<Place>().is_err(), "{bad}");
        }
    }

    #[test]
    fn pages_fit_the_window() {
        let mut pdf = view(&[(600.0, 800.0), (800.0, 600.0)], PdfLayout::Continuous);
        assert!(
            (pdf.scale - 1000.0 / 828.0).abs() < 1e-4,
            "the widest page fits"
        );
        pdf.set_zoom(Zoom::Page);
        assert!((800.0 + 2.0 * GAP) * pdf.scale <= 700.1);
        let pdf = view(&[(600.0, 800.0)], PdfLayout::Single);
        assert_eq!(pdf.rows.len(), 1);
        // The narrower direction is centred.
        let mut pdf = pdf;
        pdf.set_zoom(Zoom::Page);
        let r = pdf.on_view(pdf.rows[0].1);
        assert!((r.center_x() - 500.0).abs() < 0.1 && (r.center_y() - 350.0).abs() < 0.1);
    }

    #[test]
    fn fit_page_follows_the_page_gone_to() {
        let mut pdf = view(
            &[(600.0, 800.0), (800.0, 600.0), (600.0, 800.0)],
            PdfLayout::Continuous,
        );
        pdf.set_zoom(Zoom::Page);
        let tall = pdf.scale;
        pdf.jump(1, 0.0);
        assert!(pdf.scale > tall, "a lower page can be larger");
        pdf.jump(2, 0.0);
        assert!((pdf.scale - tall).abs() < 1e-5);
        let r = pdf.on_view(pdf.rows[2].1);
        assert!(r.y >= 0.0 && r.y + r.height <= pdf.view.height);
    }

    #[test]
    fn two_pages_start_after_the_cover() {
        let mut pdf = view(&[(600.0, 800.0); 6], PdfLayout::Double);
        let shown = |pdf: &PdfView| pdf.rows.iter().map(|(p, _)| *p).collect::<Vec<_>>();
        let mut seen = vec![shown(&pdf)];
        while pdf.turn(true) {
            seen.push(shown(&pdf));
        }
        assert_eq!(seen, [vec![0], vec![1, 2], vec![3, 4], vec![5]]);
        assert!(pdf.turn(false));
        assert_eq!(shown(&pdf), [3, 4]);
        pdf.jump(2, 0.0);
        assert_eq!((shown(&pdf), pdf.page()), (vec![1, 2], 1));
    }

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer() {
        let mut pdf = view(&[(600.0, 800.0); 5], PdfLayout::Continuous);
        pdf.jump(2, 300.0);
        let at = Point::new(420.0, 250.0);
        let before = pdf.hit(at).unwrap();
        pdf.zoom_by(2.5, at);
        let after = pdf.hit(at).unwrap();
        assert_eq!(before.0, after.0);
        assert!(before.1.distance(after.1) < 0.01);
        pdf.zoom_by(1000.0, at);
        assert!((pdf.scale - *SCALES.end()).abs() < f32::EPSILON);
    }

    #[test]
    fn the_place_survives_changes() {
        let mut pdf = view(&[(600.0, 800.0); 9], PdfLayout::Continuous);
        pdf.jump(4, 200.0);
        let place = pdf.place();
        pdf.resize(Size::new(1500.0, 900.0));
        assert_eq!(pdf.place().page, 4);
        assert!((pdf.place().down - place.down).abs() < 0.001);
        pdf.set_layout(PdfLayout::Double);
        assert_eq!(pdf.shown, 3, "pages 4 and 5 are a spread");
        pdf.set_layout(PdfLayout::Single);
        pdf.set_layout(PdfLayout::Continuous);
        assert!(pdf.page() == 3 || pdf.page() == 4);
        let stored: Place = pdf.location().unwrap().parse().unwrap();
        let mut again = view(&[(600.0, 800.0); 9], PdfLayout::Continuous);
        again.resize(Size::new(1500.0, 900.0));
        again.restore(stored);
        assert!((again.camera.y - pdf.camera.y).abs() < 0.2);
    }

    #[test]
    fn progress_ends_at_the_last_page() {
        let mut pdf = view(&[(600.0, 800.0)], PdfLayout::Single);
        pdf.set_zoom(Zoom::Page);
        assert!(
            pdf.progress() < 1.0,
            "opening a document does not finish it"
        );
        let mut pdf = view(&[(600.0, 800.0); 4], PdfLayout::Continuous);
        assert!(pdf.progress().abs() < f32::EPSILON);
        while pdf.pan(Vector::new(0.0, 500.0)) {}
        assert!((pdf.progress() - 1.0).abs() < f32::EPSILON);
        assert!(pdf.pan(Vector::new(0.0, -2000.0)));
        assert!(pdf.progress() < 1.0);
        assert_eq!(
            (pdf.page_at(0.0), pdf.page_at(0.5), pdf.page_at(1.0)),
            (0, 2, 3)
        );
    }

    #[test]
    fn scrolling_a_single_page_leads_to_the_next() {
        let mut pdf = view(&[(600.0, 800.0); 3], PdfLayout::Single);
        let mut steps = 0;
        while pdf.shown == 0 {
            pdf.scroll(400.0);
            steps += 1;
        }
        assert!(steps > 1, "first to the end of the page");
        assert!(pdf.camera.y.abs() < MARGIN, "then to the top of the next");
        pdf.scroll(-400.0);
        assert_eq!(pdf.shown, 0);
        assert!(pdf.camera.y > 0.0, "back to the end of the page before");
    }

    #[test]
    fn pictures_stay_within_their_memory() {
        let mut pdf = view(&[(600.0, 800.0); 100], PdfLayout::Continuous);
        pdf.clock = 1000;
        for page in 0..100_usize {
            let mut t = tile(page, 2.0, 20 * 1024 * 1024, true);
            t.used = page as u64;
            pdf.tiles.push(t);
        }
        pdf.forget();
        let bytes: usize = pdf.tiles.iter().map(|t| t.bytes).sum();
        assert!(bytes <= PICTURE_BYTES);
        assert!(
            pdf.tiles.iter().all(|t| t.page >= 88),
            "the oldest went first"
        );
        // What is on screen stays, however large.
        for t in &mut pdf.tiles {
            (t.used, t.bytes) = (pdf.clock, PICTURE_BYTES);
        }
        let count = pdf.tiles.len();
        pdf.forget();
        assert_eq!(pdf.tiles.len(), count);
    }

    #[test]
    fn sharper_pictures_replace_others() {
        let mut pdf = view(&[(600.0, 800.0); 3], PdfLayout::Continuous);
        let request = |scale, area| Request {
            page: 0,
            scale,
            area,
        };
        pdf.drawn(request(1.0, None), tile(0, 1.0, 4, true));
        pdf.drawn(request(2.0, None), tile(0, 2.0, 4, true));
        assert_eq!(pdf.tiles.len(), 1);
        // Parts are drawn over the whole page, and old zooms go.
        let part = Some(tile(0, 9.0, 4, false).area);
        for scale in [8.0, 9.0, 9.0, 9.0, 9.0] {
            pdf.drawn(request(scale, part), tile(0, scale, 4, false));
        }
        let scales: Vec<f32> = pdf.tiles.iter().map(|t| t.scale).collect();
        assert_eq!(scales, [2.0, 9.0, 9.0, 9.0]);
    }
}
