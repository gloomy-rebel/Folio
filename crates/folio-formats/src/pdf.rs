//! PDF documents, read with PDFium, and comics, shown the same way.
//!
//! PDFium documents belong to one thread, so every open document has a worker
//! thread of its own: a [`Viewer`] tells it what is needed, most urgent first, and
//! it answers with [`Event`]s.

mod text;

use std::collections::VecDeque;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use pdfium_render::prelude::{
    PdfAction, PdfBitmap, PdfBitmapFormat, PdfDestination, PdfDestinationViewSettings, PdfDocument,
    PdfDocumentMetadataTagType, PdfPage, PdfRenderConfig, Pdfium, PdfiumError, PdfiumInternalError,
};

pub use text::{Area, PageText};

use crate::{Error, Metadata};

/// Why a PDF cannot be opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// PDFium could not be loaded.
    #[error("{0}")]
    Unavailable(String),
    /// The document needs a password, or a different one.
    #[error("this PDF is protected by a password")]
    Password,
    /// The file is not a readable PDF.
    #[error("this file is damaged or not a PDF ({0})")]
    Damaged(String),
}

/// Where a link or an outline entry leads.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A page, and how far down it in points.
    Page(usize, f32),
    /// A web or email address.
    Uri(String),
}

/// An entry of a document's outline.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineEntry {
    /// The title.
    pub title: String,
    /// Nesting depth, from 0.
    pub level: usize,
    /// The page it leads to.
    pub page: usize,
    /// How far down that page, in points.
    pub top: f32,
}

/// What is known about a document once it is open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    /// Width and height of every page in points, as displayed.
    pub sizes: Vec<(f32, f32)>,
    /// The outline, in order.
    pub outline: Vec<OutlineEntry>,
    /// Whether pages read right to left.
    pub right_to_left: bool,
}

/// A picture of a page or of a part of it.
#[derive(Clone, PartialEq)]
pub struct Picture {
    /// The page.
    pub page: usize,
    /// Pixels per point.
    pub scale: f32,
    /// The part of the page shown, in points.
    pub area: Area,
    /// Size in pixels.
    pub width: u32,
    /// Size in pixels.
    pub height: u32,
    /// RGBA pixels, row by row.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("page", &self.page)
            .field("scale", &self.scale)
            .field("area", &self.area)
            .finish_non_exhaustive()
    }
}

/// A picture to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Request {
    /// The page.
    pub page: usize,
    /// Pixels per point.
    pub scale: f32,
    /// The part of the page, in points; `None` for all of it.
    pub area: Option<Area>,
}

/// What a document's worker reports.
#[derive(Debug, Clone)]
pub enum Event {
    /// The document is open, or cannot be opened. Comes first.
    Opened(Result<Info, OpenError>),
    /// A requested picture.
    Picture(Request, Picture),
    /// The text of a requested page with the place of every character, and links.
    Text(usize, PageText),
    /// The plain text of a page; comes once for every page, in order, when there is
    /// nothing more urgent to do.
    Plain(usize, String),
}

/// What the worker has to do.
#[derive(Debug, Default)]
struct Wanted {
    pictures: VecDeque<Request>,
    texts: VecDeque<usize>,
    closed: bool,
}

type Shared = Arc<(Mutex<Wanted>, Condvar)>;

fn lock(shared: &Shared) -> MutexGuard<'_, Wanted> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An open document. Dropping it ends its worker.
#[derive(Debug)]
pub struct Viewer {
    shared: Shared,
}

impl Viewer {
    /// Opens `path` in the background. `report` is called on the worker's thread and
    /// returns whether anybody is still listening.
    pub fn open(
        path: PathBuf,
        password: Option<String>,
        report: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Self {
        Self::start(
            move || {
                let opened = open(&path, password.as_deref());
                drop(password);
                let document = Pdf(opened?);
                Ok((info(&document.0), Box::new(document) as Box<dyn Pages>))
            },
            report,
        )
    }

    /// Opens the comic at `path` in the background, as pages without text.
    pub fn comic(path: PathBuf, report: impl FnMut(Event) -> bool + Send + 'static) -> Self {
        Self::start(
            move || {
                let comic = crate::comic::Comic::open(&path)
                    .map_err(|e| OpenError::Damaged(e.to_string()))?;
                let mut pages = crate::comic::Pages::new(comic);
                let info = Info {
                    sizes: pages.sizes(),
                    outline: Vec::new(),
                    right_to_left: pages.right_to_left(),
                };
                Ok((info, Box::new(pages) as Box<dyn Pages>))
            },
            report,
        )
    }

    fn start(
        open: impl FnOnce() -> Result<(Info, Box<dyn Pages>), OpenError> + Send + 'static,
        mut report: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Self {
        let shared = Shared::default();
        let jobs = Arc::clone(&shared);
        std::thread::spawn(move || match open() {
            Ok((info, mut pages)) => {
                if report(Event::Opened(Ok(info))) {
                    work(pages.as_mut(), &jobs, &mut report);
                }
            }
            Err(error) => {
                report(Event::Opened(Err(error)));
            }
        });
        Self { shared }
    }

    /// Asks for pictures, most urgent first. Earlier requests that were not started
    /// are forgotten.
    pub fn want_pictures(&self, requests: Vec<Request>) {
        lock(&self.shared).pictures = requests.into();
        self.shared.1.notify_one();
    }

    /// Asks for the text and links of pages; earlier requests are forgotten.
    pub fn want_texts(&self, pages: Vec<usize>) {
        lock(&self.shared).texts = pages.into();
        self.shared.1.notify_one();
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        lock(&self.shared).closed = true;
        self.shared.1.notify_one();
    }
}

enum Job {
    Picture(Request),
    Text(usize),
    Plain(usize),
}

/// What a worker shows: the pages of a PDF or of a comic.
pub(crate) trait Pages {
    fn count(&self) -> usize;
    fn picture(&mut self, request: Request) -> Option<Picture>;
    fn text(&mut self, page: usize) -> PageText;
    fn plain(&mut self, page: usize) -> String;
}

struct Pdf(PdfDocument<'static>);

impl Pages for Pdf {
    fn count(&self) -> usize {
        page_count(&self.0)
    }

    fn picture(&mut self, request: Request) -> Option<Picture> {
        page(&self.0, request.page).and_then(|page| draw(&page, request).ok())
    }

    fn text(&mut self, index: usize) -> PageText {
        page(&self.0, index).map_or_else(PageText::default, |page| read_text(&self.0, &page))
    }

    fn plain(&mut self, index: usize) -> String {
        page(&self.0, index).map_or_else(String::new, |page| text::plain(&page))
    }
}

fn work(document: &mut dyn Pages, shared: &Shared, report: &mut impl FnMut(Event) -> bool) {
    let mut plain = 0..document.count();
    loop {
        let job = {
            let mut wanted = lock(shared);
            loop {
                if wanted.closed {
                    return;
                }
                if let Some(request) = wanted.pictures.pop_front() {
                    break Job::Picture(request);
                }
                if let Some(page) = wanted.texts.pop_front() {
                    break Job::Text(page);
                }
                if let Some(page) = plain.next() {
                    break Job::Plain(page);
                }
                wanted = shared
                    .1
                    .wait(wanted)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let event = match job {
            Job::Picture(request) => document
                .picture(request)
                .map(|picture| Event::Picture(request, picture)),
            Job::Text(index) => Some(Event::Text(index, document.text(index))),
            Job::Plain(index) => Some(Event::Plain(index, document.plain(index))),
        };
        if event.is_some_and(|event| !report(event)) {
            return;
        }
    }
}

/// The PDFium library, loaded once.
fn engine() -> Result<&'static Pdfium, OpenError> {
    static ENGINE: OnceLock<Result<Pdfium, String>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let path = locate().ok_or("PDF support is not installed: PDFium is missing.")?;
            let bindings = Pdfium::bind_to_library(&path).map_err(|e| {
                format!(
                    "PDF support could not be started. On a Mac it needs macOS 13 or later. ({e})"
                )
            })?;
            Ok(Pdfium::new(bindings))
        })
        .as_ref()
        .map_err(|e| OpenError::Unavailable(e.clone()))
}

/// Whether PDFs can be opened on this computer.
pub fn available() -> bool {
    engine().is_ok()
}

/// Finds PDFium: where `FOLIO_PDFIUM` says, inside the app bundle, next to the
/// program, or in the build folder it was built in. Never in system folders, where
/// another version could be.
fn locate() -> Option<PathBuf> {
    let name = PathBuf::from(Pdfium::pdfium_platform_library_name());
    if let Some(path) = std::env::var_os("FOLIO_PDFIUM") {
        let path = PathBuf::from(path);
        return Some(if path.is_dir() { path.join(name) } else { path });
    }
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let folder = program.parent()?;
    let build = folder
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|n| n == "target"))
        .map(|target| target.join("pdfium").join(&name));
    [
        Some(folder.join("../Frameworks").join(&name)),
        Some(folder.join(&name)),
        build,
    ]
    .into_iter()
    .flatten()
    .find(|path| path.is_file())
}

fn open(path: &Path, password: Option<&str>) -> Result<PdfDocument<'static>, OpenError> {
    engine()?
        .load_pdf_from_file(path, password)
        .map_err(|error| match error {
            PdfiumError::PdfiumLibraryInternalError(
                PdfiumInternalError::PasswordError | PdfiumInternalError::SecurityError,
            ) => OpenError::Password,
            error => OpenError::Damaged(format!("{error:?}")),
        })
}

fn page_count(document: &PdfDocument<'_>) -> usize {
    usize::try_from(document.pages().len()).unwrap_or(0)
}

fn page<'a>(document: &PdfDocument<'a>, index: usize) -> Option<PdfPage<'a>> {
    document.pages().get(i32::try_from(index).ok()?).ok()
}

fn info(document: &PdfDocument<'_>) -> Info {
    let sizes: Vec<(f32, f32)> = (0..page_count(document))
        .map(|index| {
            // Pages without a usable size are shown as empty letter pages.
            i32::try_from(index)
                .ok()
                .and_then(|i| document.pages().page_size(i).ok())
                .map(|size| (size.width().value, size.height().value))
                .filter(|(w, h)| *w >= 1.0 && *h >= 1.0)
                .unwrap_or((612.0, 792.0))
        })
        .collect();
    Info {
        outline: outline(document, &sizes),
        sizes,
        right_to_left: false,
    }
}

/// Most outline entries read, and how deep: damaged outlines can be endless.
const OUTLINE_LIMIT: usize = 5_000;
const OUTLINE_DEPTH: usize = 12;

fn outline(document: &PdfDocument<'_>, sizes: &[(f32, f32)]) -> Vec<OutlineEntry> {
    let mut entries = Vec::new();
    // Depth first: an entry, its children, then the entry after it.
    let mut waiting: Vec<_> = document
        .bookmarks()
        .root()
        .map(|b| (b, 0))
        .into_iter()
        .collect();
    while let Some((bookmark, level)) = waiting.pop() {
        if entries.len() >= OUTLINE_LIMIT {
            break;
        }
        let target = bookmark
            .destination()
            .and_then(|d| destination(&d, sizes))
            .or_else(|| bookmark.action().and_then(|a| action(&a, sizes)));
        if let (Some(title), Some(Target::Page(page, top))) = (bookmark.title(), target) {
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            if !title.is_empty() {
                entries.push(OutlineEntry {
                    title,
                    level,
                    page,
                    top,
                });
            }
        }
        if let Some(next) = bookmark.next_sibling() {
            waiting.push((next, level));
        }
        if level < OUTLINE_DEPTH
            && let Some(child) = bookmark.first_child()
        {
            waiting.push((child, level + 1));
        }
        if waiting.len() > OUTLINE_LIMIT {
            break;
        }
    }
    entries
}

fn destination(destination: &PdfDestination<'_>, sizes: &[(f32, f32)]) -> Option<Target> {
    use PdfDestinationViewSettings as View;
    let page = usize::try_from(destination.page_index().ok()?).ok()?;
    let (_, height) = sizes.get(page)?;
    let y = match destination.view_settings() {
        Ok(
            View::SpecificCoordinatesAndZoom(_, Some(y), _)
            | View::FitPageHorizontallyToWindow(Some(y))
            | View::FitBoundsHorizontallyToWindow(Some(y)),
        ) => Some(y.value),
        _ => None,
    };
    // PDF measures up from the bottom.
    Some(Target::Page(
        page,
        y.map_or(0.0, |y| (height - y).clamp(0.0, *height)),
    ))
}

fn action(action: &PdfAction<'_>, sizes: &[(f32, f32)]) -> Option<Target> {
    if let Some(local) = action.as_local_destination_action() {
        return destination(&local.destination().ok()?, sizes);
    }
    Some(Target::Uri(action.as_uri_action()?.uri().ok()?))
}

/// Text with the place of every character, and the links of the page.
fn read_text(document: &PdfDocument<'_>, page: &PdfPage<'_>) -> PageText {
    let mut text = text::placed(page);
    let place = text::Placement::of(page);
    let sizes: Vec<(f32, f32)> = document
        .pages()
        .page_sizes()
        .map(|all| {
            all.iter()
                .map(|s| (s.width().value, s.height().value))
                .collect()
        })
        .unwrap_or_default();
    text.links = page
        .links()
        .iter()
        .filter_map(|link| {
            let target = link
                .destination()
                .and_then(|d| destination(&d, &sizes))
                .or_else(|| link.action().and_then(|a| action(&a, &sizes)))?;
            Some((place.area(&link.rect().ok()?), target))
        })
        .collect();
    text
}

/// Largest picture drawn, in pixels on either side.
pub(crate) const MAX_PIXELS: f32 = 12_000.0;

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn draw(page: &PdfPage<'_>, request: Request) -> Result<Picture, PdfiumError> {
    let (w, h) = (page.width().value, page.height().value);
    let whole = Area {
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
    };
    let area = request.area.unwrap_or(whole);
    let scale = request
        .scale
        .min(MAX_PIXELS / area.width.max(1.0))
        .min(MAX_PIXELS / area.height.max(1.0))
        .max(0.01);
    // Whole pixels, so neighbouring areas and repeated drawings line up.
    let left = (area.x * scale).floor().max(0.0);
    let top = (area.y * scale).floor().max(0.0);
    let right = ((area.x + area.width) * scale)
        .ceil()
        .min((w * scale).ceil());
    let bottom = ((area.y + area.height) * scale)
        .ceil()
        .min((h * scale).ceil());
    let (width, height) = ((right - left).max(1.0), (bottom - top).max(1.0));
    let mut bitmap = PdfBitmap::empty(width as i32, height as i32, PdfBitmapFormat::BGRA)?;
    let config = PdfRenderConfig::new()
        .scale_page_by_factor(scale)
        .set_origin(-left as i32, -top as i32);
    page.render_into_bitmap_with_config(&mut bitmap, &config)?;
    Ok(Picture {
        page: request.page,
        scale,
        area: Area {
            x: left / scale,
            y: top / scale,
            width: width / scale,
            height: height / scale,
        },
        width: width as u32,
        height: height as u32,
        pixels: bitmap.as_rgba_bytes(),
    })
}

/// Title, authors and a cover made from the first page.
pub fn read_metadata(path: &Path) -> Result<Metadata, Error> {
    let document = open(path, None)?;
    let tag = |kind| {
        document
            .metadata()
            .get(kind)
            .map(|t| t.value().split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|v| !v.is_empty())
    };
    let cover = page(&document, 0).and_then(|page| {
        #[allow(clippy::cast_precision_loss)]
        let scale = (2.0 * crate::cover::THUMBNAIL_WIDTH as f32) / page.width().value.max(1.0);
        let request = Request {
            page: 0,
            scale: scale.min(8.0),
            area: None,
        };
        let picture = draw(&page, request).ok()?;
        let image = image::RgbaImage::from_raw(picture.width, picture.height, picture.pixels)?;
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(png.into_inner())
    });
    Ok(Metadata {
        title: tag(PdfDocumentMetadataTagType::Title).filter(|t| is_title(t)),
        authors: tag(PdfDocumentMetadataTagType::Author)
            .map(|a| split_authors(&a))
            .unwrap_or_default(),
        cover,
        ..Metadata::default()
    })
}

/// Whether a PDF's title was written by a person. Many programs store a file name
/// or a placeholder instead, which is worse than the name of the PDF itself.
fn is_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    let file_name = [
        ".doc", ".docx", ".tex", ".dvi", ".indd", ".qxd", ".rtf", ".odt", ".ppt", ".pptx", ".xls",
        ".xlsx", ".pdf", ".ps", ".txt",
    ]
    .iter()
    .any(|ending| lower.ends_with(ending));
    !file_name
        && !lower.starts_with("microsoft ")
        && !matches!(
            lower.as_str(),
            "untitled" | "title" | "book title" | "document" | "unknown" | "none"
        )
        && lower.chars().any(char::is_alphabetic)
}

/// Splits "Ann Author; Bo Writer" and "Ann Author and Bo Writer". Commas are left
/// alone: "Author, Ann" is one person.
fn split_authors(authors: &str) -> Vec<String> {
    authors
        .split([';', '&'])
        .flat_map(|part| part.split(" and "))
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod sample;
#[cfg(test)]
mod tests;
