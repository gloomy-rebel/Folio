//! A whole book loaded for reading: chapters as blocks, images and contents. EPUBs
//! and plain-text files are read this way.

use std::collections::HashMap;
use std::fmt;
use std::io::Cursor;
use std::path::Path;
use std::str::FromStr;

use folio_formats::epub::{self, Archive};
use iced::advanced::image;

use crate::content::{self, Block, BlockKind, Content, Link};
use crate::css::Stylesheet;
use crate::dom::{self, Element};

/// Why a book could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file is not a readable EPUB.
    #[error(transparent)]
    Format(#[from] folio_formats::Error),
}

/// A position in a book that survives changes of typography and window size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Locator {
    /// Chapter (spine) index.
    pub chapter: usize,
    /// Block index inside the chapter.
    pub block: usize,
    /// Byte offset inside the block's text.
    pub offset: usize,
}

impl Locator {
    /// The start of a chapter.
    pub const fn chapter(chapter: usize) -> Self {
        Self {
            chapter,
            block: 0,
            offset: 0,
        }
    }
}

impl fmt::Display for Locator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "epub:{}/{}/{}", self.chapter, self.block, self.offset)
    }
}

impl FromStr for Locator {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let mut parts = s.strip_prefix("epub:").ok_or(())?.split('/');
        let mut next = || parts.next().and_then(|p| p.parse().ok()).ok_or(());
        Ok(Self {
            chapter: next()?,
            block: next()?,
            offset: next()?,
        })
    }
}

/// A decoded image and its intrinsic size.
#[derive(Debug, Clone)]
pub struct Picture {
    /// Handle for drawing.
    pub handle: image::Handle,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// A chapter (one document of the reading order).
#[derive(Debug, Clone)]
pub struct Chapter {
    /// Archive path.
    pub path: String,
    /// Whether the chapter is part of the main reading order.
    pub linear: bool,
    /// Styled blocks and anchors.
    pub content: Content,
    /// The chapter's first heading, if any.
    pub heading: Option<String>,
}

impl Chapter {
    /// Total length of the chapter's blocks, used for progress.
    pub fn len(&self) -> usize {
        self.content.blocks.iter().map(content::Block::len).sum()
    }

    /// Whether the chapter has no content.
    pub fn is_empty(&self) -> bool {
        self.content.blocks.is_empty()
    }
}

/// A table of contents entry resolved to a position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    /// Label.
    pub title: String,
    /// Target position.
    pub locator: Locator,
    /// Nesting depth.
    pub level: usize,
}

/// A book ready for layout.
#[derive(Debug, Clone)]
pub struct Book {
    /// Title from the package, if any.
    pub title: Option<String>,
    /// Chapters in reading order.
    pub chapters: Vec<Chapter>,
    /// Table of contents.
    pub contents: Vec<Contents>,
    /// Images by archive path.
    pub pictures: HashMap<String, Picture>,
    /// Whether pages progress right to left.
    pub right_to_left: bool,
    /// Whether chapters are the fixed pages of a document such as a PDF.
    pub paged: bool,
    /// Cumulative chapter lengths, for progress.
    offsets: Vec<usize>,
}

impl Book {
    /// Opens and parses the EPUB or text file at `path`.
    ///
    /// # Errors
    /// Fails if the file is not a readable EPUB or text file.
    pub fn open(path: &Path) -> Result<Self, Error> {
        if folio_formats::Kind::from_path(path) == Some(folio_formats::Kind::Text) {
            return Ok(Self::text(&folio_formats::text::read(path)?));
        }
        let mut archive = Archive::open(path)?;
        let package = archive.package.clone();
        let mut sheets: HashMap<String, Stylesheet> = HashMap::new();
        let mut chapters = Vec::with_capacity(package.spine.len());

        for item in &package.spine {
            let text = match archive.read_text(&item.path) {
                Ok(text) => text,
                Err(error) => {
                    tracing::warn!(path = item.path, %error, "skipping unreadable chapter");
                    continue;
                }
            };
            let root = dom::parse(&text);
            let sheet = stylesheet(&root, &item.path, &mut archive, &mut sheets);
            let base = item.path.clone();
            let content = content::build(&root, &sheet, &|href| epub::resolve(&base, href));
            let heading = content.blocks.iter().find_map(|b| match &b.kind {
                BlockKind::Text { heading: true, .. } => Some(b.text().replace('\n', " ")),
                _ => None,
            });
            chapters.push(Chapter {
                path: item.path.clone(),
                linear: item.linear,
                content,
                heading,
            });
        }

        let mut pictures = HashMap::new();
        for chapter in &chapters {
            for block in &chapter.content.blocks {
                if let BlockKind::Image { path, .. } = &block.kind
                    && !pictures.contains_key(path)
                    && let Some(picture) = picture(&mut archive, path)
                {
                    pictures.insert(path.clone(), picture);
                }
            }
        }

        let mut book = Self {
            title: package.title.clone(),
            chapters,
            contents: Vec::new(),
            pictures,
            right_to_left: package.right_to_left,
            paged: false,
            offsets: Vec::new(),
        };
        book.offsets = std::iter::once(0)
            .chain(book.chapters.iter().scan(0, |total, c| {
                *total += c.len();
                Some(*total)
            }))
            .collect();
        book.contents = package
            .toc
            .iter()
            .filter_map(|entry| {
                let locator = book.locate(&entry.path, entry.fragment.as_deref())?;
                Some(Contents {
                    title: entry.title.clone(),
                    locator,
                    level: entry.level,
                })
            })
            .collect();
        if book.contents.is_empty() {
            book.contents = book
                .chapters
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    Some(Contents {
                        title: c.heading.clone()?,
                        locator: Locator::chapter(i),
                        level: 0,
                    })
                })
                .collect();
        }
        Ok(book)
    }

    /// A plain text, each chapter a section with its heading in the contents.
    pub fn text(text: &folio_formats::text::Text) -> Self {
        let chapters = text
            .chapters
            .iter()
            .enumerate()
            .map(|(i, chapter)| {
                let mut html = String::from("<html><body>");
                if let Some(heading) = &chapter.heading {
                    html.push_str("<h2>");
                    html.push_str(&escape(heading));
                    html.push_str("</h2>");
                }
                for paragraph in &chapter.paragraphs {
                    html.push_str("<p>");
                    html.push_str(&escape(paragraph).replace('\n', "<br/>"));
                    html.push_str("</p>");
                }
                html.push_str("</body></html>");
                let path = format!("text-{i}");
                let content = content::build(&dom::parse(&html), &Stylesheet::default(), &|href| {
                    (href.to_owned(), None)
                });
                Chapter {
                    path,
                    linear: true,
                    content,
                    heading: chapter.heading.clone(),
                }
            })
            .collect();
        let mut book = Self::from_chapters(chapters);
        book.title.clone_from(&text.title);
        book.contents = book
            .chapters
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                Some(Contents {
                    title: c.heading.clone()?,
                    locator: Locator::chapter(i),
                    level: 0,
                })
            })
            .collect();
        book
    }

    /// Builds a book from already parsed chapters (for tests and previews).
    pub fn from_chapters(chapters: Vec<Chapter>) -> Self {
        let offsets = std::iter::once(0)
            .chain(chapters.iter().scan(0, |total, c| {
                *total += c.len();
                Some(*total)
            }))
            .collect();
        Self {
            title: None,
            chapters,
            contents: Vec::new(),
            pictures: HashMap::new(),
            right_to_left: false,
            paged: false,
            offsets,
        }
    }

    /// A document of `pages` fixed pages. Each is a chapter with one block, whose text
    /// is set when it is known: text selection, search and notes work as in any book.
    pub fn paged(title: String, pages: usize, contents: Vec<Contents>) -> Self {
        let mut book = Self::from_chapters(
            (0..pages)
                .map(|page| Chapter {
                    path: format!("page-{page}"),
                    linear: true,
                    content: Content {
                        blocks: vec![Block::page(String::new())],
                        ..Content::default()
                    },
                    heading: None,
                })
                .collect(),
        );
        book.title = Some(title);
        book.contents = contents;
        book.paged = true;
        book
    }

    /// Sets the text of a page.
    pub fn set_page_text(&mut self, page: usize, text: String) {
        if let Some(chapter) = self.chapters.get_mut(page) {
            chapter.content.blocks = vec![Block::page(text)];
        }
    }

    /// The position of a document (and optional fragment) inside the book.
    pub fn locate(&self, path: &str, fragment: Option<&str>) -> Option<Locator> {
        let chapter = self.chapters.iter().position(|c| c.path == path)?;
        let block = fragment
            .and_then(|f| self.chapters[chapter].content.anchors.get(f).copied())
            .unwrap_or(0);
        Some(Locator {
            chapter,
            block,
            offset: 0,
        })
    }

    /// Where an internal link points, or `None` for external links.
    pub fn resolve(&self, link: &Link) -> Option<Locator> {
        match link {
            Link::Internal { path, fragment } => self.locate(path, fragment.as_deref()),
            Link::External(_) => None,
        }
    }

    /// Reading progress at `locator`, from 0 to 1.
    #[allow(clippy::cast_precision_loss)]
    pub fn progress(&self, locator: Locator) -> f32 {
        let total = self.offsets.last().copied().unwrap_or(0);
        if total == 0 {
            return 0.0;
        }
        let Some(chapter) = self.chapters.get(locator.chapter) else {
            return 1.0;
        };
        let within: usize = chapter
            .content
            .blocks
            .iter()
            .take(locator.block)
            .map(content::Block::len)
            .sum::<usize>()
            + locator.offset;
        ((self.offsets[locator.chapter] + within) as f32 / total as f32).clamp(0.0, 1.0)
    }

    /// The position at a fraction of the book.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn at_progress(&self, progress: f32) -> Locator {
        let total = self.offsets.last().copied().unwrap_or(0);
        let target = (progress.clamp(0.0, 1.0) * total as f32) as usize;
        let chapter = self
            .offsets
            .iter()
            .rposition(|&o| o <= target)
            .unwrap_or(0)
            .min(self.chapters.len().saturating_sub(1));
        let mut rest = target.saturating_sub(self.offsets[chapter]);
        let Some(blocks) = self.chapters.get(chapter).map(|c| &c.content.blocks) else {
            return Locator::default();
        };
        for (i, block) in blocks.iter().enumerate() {
            if rest < block.len() {
                return Locator {
                    chapter,
                    block: i,
                    offset: rest,
                };
            }
            rest -= block.len();
        }
        Locator {
            chapter,
            block: blocks.len().saturating_sub(1),
            offset: 0,
        }
    }

    /// The table of contents entry that contains `locator`, if any.
    pub fn contents_at(&self, locator: Locator) -> Option<usize> {
        self.contents.iter().rposition(|c| c.locator <= locator)
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn stylesheet(
    root: &Element,
    base: &str,
    archive: &mut Archive<std::io::BufReader<std::fs::File>>,
    cache: &mut HashMap<String, Stylesheet>,
) -> Stylesheet {
    let mut sheet = Stylesheet::default();
    let Some(head) = root.find("head") else {
        return sheet;
    };
    for element in head.elements() {
        match element.name.as_str() {
            "link"
                if element
                    .attr("rel")
                    .is_some_and(|r| r.to_ascii_lowercase().contains("stylesheet")) =>
            {
                let Some(href) = element.attr("href") else {
                    continue;
                };
                let (path, _) = epub::resolve(base, href);
                let parsed = cache
                    .entry(path.clone())
                    .or_insert_with(|| {
                        archive
                            .read_text(&path)
                            .map(|css| Stylesheet::parse(&css))
                            .unwrap_or_default()
                    })
                    .clone();
                sheet.extend(parsed);
            }
            "style" => sheet.extend(Stylesheet::parse(&element.text())),
            _ => {}
        }
    }
    sheet
}

fn picture<R: std::io::Read + std::io::Seek>(
    archive: &mut Archive<R>,
    path: &str,
) -> Option<Picture> {
    let bytes = archive.read(path).ok()?;
    let (width, height) = ::image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    Some(Picture {
        handle: image::Handle::from_bytes(bytes),
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(path: &str, html: &str) -> Chapter {
        let root = dom::parse(html);
        let content = content::build(&root, &Stylesheet::default(), &|href| {
            epub::resolve(path, href)
        });
        Chapter {
            path: path.into(),
            linear: true,
            content,
            heading: None,
        }
    }

    #[test]
    fn locators_round_trip() {
        let l = Locator {
            chapter: 3,
            block: 14,
            offset: 159,
        };
        assert_eq!(l.to_string().parse::<Locator>(), Ok(l));
        assert!("3/1/2".parse::<Locator>().is_err());
    }

    #[test]
    fn text_files_become_books() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("poems.txt");
        std::fs::write(
            &path,
            "Before.\n\nCHAPTER I.\n\nFish & <chips>.\n\nTyger Tyger,\nburning bright\n",
        )
        .unwrap();
        let book = Book::open(&path).unwrap();
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(
            book.contents,
            [Contents {
                title: "CHAPTER I.".into(),
                locator: Locator::chapter(1),
                level: 0
            }]
        );
        let texts: Vec<String> = book.chapters[1]
            .content
            .blocks
            .iter()
            .map(content::Block::text)
            .collect();
        assert_eq!(
            texts,
            [
                "CHAPTER I.",
                "Fish & <chips>.",
                "Tyger Tyger,\nburning bright"
            ]
        );
    }

    #[test]
    fn progress_and_links() {
        let book = Book::from_chapters(vec![
            chapter("a.xhtml", "<html><body><p>0123456789</p></body></html>"),
            chapter(
                "b.xhtml",
                "<html><body><p>01234</p><p id='x'>56789</p></body></html>",
            ),
        ]);
        assert!((book.progress(Locator::chapter(1)) - 0.5).abs() < 1e-6);
        let mid = Locator {
            chapter: 1,
            block: 1,
            offset: 0,
        };
        assert!((book.progress(mid) - 0.75).abs() < 1e-6);
        assert_eq!(book.at_progress(0.75), mid);
        assert_eq!(book.at_progress(0.0), Locator::chapter(0));
        assert_eq!(
            book.resolve(&Link::Internal {
                path: "b.xhtml".into(),
                fragment: Some("x".into())
            }),
            Some(mid)
        );
        assert_eq!(book.resolve(&Link::External("https://x".into())), None);
    }
}
