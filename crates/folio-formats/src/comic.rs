//! Comic book archives (CBZ): ZIP files of page images, in the order of their
//! names, with an optional `ComicInfo.xml` that names the comic and its writers and
//! says whether its pages read right to left.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::Path;

use zip::ZipArchive;

use crate::{Error, Metadata, xml};

/// Largest page read, in bytes.
const MAX_PAGE_BYTES: u64 = 200 * 1024 * 1024;
/// How much of a page is read to find its size.
const HEADER_BYTES: u64 = 512 * 1024;

const IMAGES: [&str; 7] = ["jpg", "jpeg", "png", "gif", "webp", "bmp", "jfif"];

/// What `ComicInfo.xml` says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    /// The issue's own title.
    pub title: Option<String>,
    /// The series.
    pub series: Option<String>,
    /// The issue number.
    pub number: Option<String>,
    /// Writers.
    pub writers: Vec<String>,
    /// Language tag.
    pub language: Option<String>,
    /// Whether pages read right to left, as manga do.
    pub right_to_left: bool,
}

impl Info {
    /// The title to show: the series and number, then the issue's own title.
    pub fn display_title(&self) -> Option<String> {
        let series = self.series.as_ref().map(|series| match &self.number {
            Some(number) => format!("{series} #{number}"),
            None => series.clone(),
        });
        match (series, &self.title) {
            (Some(series), Some(title))
                if *title != series && Some(title) != self.series.as_ref() =>
            {
                Some(format!("{series}: {title}"))
            }
            (Some(series), _) => Some(series),
            (None, title) => title.clone(),
        }
    }
}

/// An open comic.
pub struct Comic {
    zip: ZipArchive<BufReader<File>>,
    /// The archive paths of the pages, in reading order.
    pub pages: Vec<String>,
    /// What the comic says about itself.
    pub info: Info,
}

impl std::fmt::Debug for Comic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Comic")
            .field("pages", &self.pages.len())
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

impl Comic {
    /// Opens the comic at `path`.
    ///
    /// # Errors
    /// Fails if the file is not a ZIP archive or has no pages.
    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
        let names: Vec<String> = zip
            .file_names()
            .filter_map(Result::ok)
            .map(std::borrow::Cow::into_owned)
            .collect();
        let mut pages: Vec<String> = names.iter().filter(|n| is_page(n)).cloned().collect();
        pages.sort_by(|a, b| natural(a, b));
        if pages.is_empty() {
            return Err(Error::InvalidComic("it has no pages".into()));
        }
        let info = names
            .iter()
            .find(|n| {
                n.rsplit('/')
                    .next()
                    .is_some_and(|f| f.eq_ignore_ascii_case("ComicInfo.xml"))
            })
            .and_then(|name| {
                let bytes = read(&mut zip, name, MAX_PAGE_BYTES).ok()?;
                Some(parse_info(&String::from_utf8_lossy(&bytes)))
            })
            .unwrap_or_default();
        Ok(Self { zip, pages, info })
    }

    /// The bytes of a page image.
    ///
    /// # Errors
    /// Fails if the page is missing, too large or unreadable.
    pub fn page(&mut self, index: usize) -> Result<Vec<u8>, Error> {
        let name = self
            .pages
            .get(index)
            .ok_or_else(|| Error::InvalidComic(format!("there is no page {}", index + 1)))?
            .clone();
        read(&mut self.zip, &name, MAX_PAGE_BYTES)
    }

    /// A page's width and height in pixels, read from the start of its file.
    pub fn size(&mut self, index: usize) -> Option<(u32, u32)> {
        let name = self.pages.get(index)?.clone();
        let dimensions = |bytes: &[u8]| {
            image::ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()
        };
        let head = read(&mut self.zip, &name, HEADER_BYTES).ok()?;
        dimensions(&head).or_else(|| dimensions(&self.page(index).ok()?))
    }
}

/// Decoded pages kept for drawing, as one page is drawn at several sizes.
const DECODED: usize = 3;

/// A comic's pages for a viewer: one point is one pixel of the page image.
pub(crate) struct Pages {
    comic: Comic,
    sizes: Vec<(f32, f32)>,
    decoded: Vec<(usize, image::RgbaImage)>,
}

impl Pages {
    pub(crate) fn new(comic: Comic) -> Self {
        Self {
            comic,
            sizes: Vec::new(),
            decoded: Vec::new(),
        }
    }

    /// Every page's size; unreadable pages are shown as empty portrait pages.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn sizes(&mut self) -> Vec<(f32, f32)> {
        self.sizes = (0..self.comic.pages.len())
            .map(|i| {
                self.comic
                    .size(i)
                    .filter(|(w, h)| *w > 0 && *h > 0)
                    .map_or((1000.0, 1500.0), |(w, h)| (w as f32, h as f32))
            })
            .collect();
        self.sizes.clone()
    }

    pub(crate) fn right_to_left(&self) -> bool {
        self.comic.info.right_to_left
    }

    fn image(&mut self, page: usize) -> Option<&image::RgbaImage> {
        if let Some(at) = self.decoded.iter().position(|(p, _)| *p == page) {
            let entry = self.decoded.remove(at);
            self.decoded.push(entry);
        } else {
            let bytes = self.comic.page(page).ok()?;
            let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
            if self.decoded.len() >= DECODED {
                self.decoded.remove(0);
            }
            self.decoded.push((page, image));
        }
        self.decoded.last().map(|(_, image)| image)
    }
}

impl crate::pdf::Pages for Pages {
    fn count(&self) -> usize {
        self.comic.pages.len()
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    fn picture(&mut self, request: crate::pdf::Request) -> Option<crate::pdf::Picture> {
        use crate::pdf::{Area, MAX_PIXELS};
        let &(w, h) = self.sizes.get(request.page)?;
        let image = self.image(request.page)?;
        // The image may differ from the size read at first.
        let (iw, ih) = (image.width() as f32, image.height() as f32);
        let (sx, sy) = (iw / w, ih / h);
        let area = request.area.unwrap_or(Area {
            x: 0.0,
            y: 0.0,
            width: w,
            height: h,
        });
        let scale = request
            .scale
            .min(MAX_PIXELS / area.width.max(1.0))
            .min(MAX_PIXELS / area.height.max(1.0))
            .max(0.01);
        let left = (area.x * scale).floor().max(0.0);
        let top = (area.y * scale).floor().max(0.0);
        let right = ((area.x + area.width) * scale)
            .ceil()
            .min((w * scale).ceil());
        let bottom = ((area.y + area.height) * scale)
            .ceil()
            .min((h * scale).ceil());
        let (width, height) = ((right - left).max(1.0), (bottom - top).max(1.0));
        // The part of the image under the picture, in image pixels.
        let crop_x = (left / scale * sx).floor().clamp(0.0, iw - 1.0);
        let crop_y = (top / scale * sy).floor().clamp(0.0, ih - 1.0);
        let crop_w = (width / scale * sx).ceil().clamp(1.0, iw - crop_x);
        let crop_h = (height / scale * sy).ceil().clamp(1.0, ih - crop_y);
        let part = image::imageops::crop_imm(
            image,
            crop_x as u32,
            crop_y as u32,
            crop_w as u32,
            crop_h as u32,
        )
        .to_image();
        let filter = if (width as u32) < part.width() / 2 {
            image::imageops::FilterType::Triangle
        } else {
            image::imageops::FilterType::CatmullRom
        };
        let pixels = if (width as u32, height as u32) == part.dimensions() {
            part
        } else {
            image::imageops::resize(&part, width as u32, height as u32, filter)
        };
        Some(crate::pdf::Picture {
            page: request.page,
            scale,
            area: Area {
                x: left / scale,
                y: top / scale,
                width: width / scale,
                height: height / scale,
            },
            width: pixels.width(),
            height: pixels.height(),
            pixels: pixels.into_raw(),
        })
    }

    fn text(&mut self, _page: usize) -> crate::pdf::PageText {
        crate::pdf::PageText::default()
    }

    fn plain(&mut self, _page: usize) -> String {
        String::new()
    }
}

fn read(zip: &mut ZipArchive<BufReader<File>>, name: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let entry = zip.by_name(name)?;
    if entry.size() > MAX_PAGE_BYTES {
        return Err(Error::InvalidComic(format!("{name} is too large")));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(entry.size().min(limit)).unwrap_or(0));
    entry.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether an archive entry is a page: an image outside hidden and macOS folders.
fn is_page(name: &str) -> bool {
    if name.ends_with('/')
        || name
            .split('/')
            .any(|part| part.starts_with('.') || part == "__MACOSX")
    {
        return false;
    }
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| IMAGES.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Compares names as people do: "page2" before "page10", ignoring case.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        chars.next();
                    }
                    digits
                };
                let (x, y) = (number(&mut a), number(&mut b));
                let (tx, ty) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn parse_info(source: &str) -> Info {
    let Ok(root) = xml::parse(source.trim_start_matches('\u{feff}')) else {
        return Info::default();
    };
    let root = if root.name == "ComicInfo" {
        &root
    } else {
        match root.descendants("ComicInfo").first() {
            Some(info) => *info,
            None => &root,
        }
    };
    let field = |name: &str| root.child(name).and_then(xml::Element::trimmed_deep_text);
    let writers = field("Writer")
        .map(|w| {
            w.split([',', ';'])
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Info {
        title: field("Title"),
        series: field("Series"),
        number: field("Number"),
        writers,
        language: field("LanguageISO"),
        right_to_left: field("Manga").is_some_and(|m| m.eq_ignore_ascii_case("YesAndRightToLeft")),
    }
}

/// Title, writers and the first page as the cover.
pub fn read_metadata(path: &Path) -> Result<Metadata, Error> {
    let mut comic = Comic::open(path)?;
    let cover = comic.page(0).ok();
    Ok(Metadata {
        title: comic.info.display_title(),
        authors: comic.info.writers.clone(),
        language: comic.info.language.clone(),
        cover,
        ..Metadata::default()
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use super::*;

    /// Writes a comic of solid pages, `(name, width, height)`, and its info.
    pub(crate) fn write(path: &Path, pages: &[(&str, u32, u32)], info: Option<&str>) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (i, (name, width, height)) in pages.iter().enumerate() {
            let shade = u8::try_from(i * 40 % 250).unwrap();
            let image = image::RgbImage::from_pixel(*width, *height, image::Rgb([shade, 90, 160]));
            let mut bytes = Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes.get_ref()).unwrap();
        }
        if let Some(info) = info {
            zip.start_file("ComicInfo.xml", options).unwrap();
            zip.write_all(info.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn names_sort_naturally() {
        let mut names = vec!["p10.jpg", "p2.jpg", "P1.jpg", "p02b.jpg", "cover.jpg"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(
            names,
            ["cover.jpg", "P1.jpg", "p2.jpg", "p02b.jpg", "p10.jpg"]
        );
    }

    #[test]
    fn pages_info_and_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("issue.cbz");
        write(
            &path,
            &[
                ("pages/10.png", 30, 40),
                ("pages/2.png", 60, 40),
                ("pages/1.png", 30, 40),
                ("__MACOSX/pages/._1.png", 1, 1),
                (".hidden.png", 1, 1),
            ],
            Some(
                "<?xml version=\"1.0\"?><ComicInfo><Series>Night Owls</Series><Number>3</Number>\
                 <Writer>Ann Author, Bo Writer</Writer><LanguageISO>ja</LanguageISO>\
                 <Manga>YesAndRightToLeft</Manga></ComicInfo>",
            ),
        );
        let mut comic = Comic::open(&path).unwrap();
        assert_eq!(comic.pages, ["pages/1.png", "pages/2.png", "pages/10.png"]);
        assert_eq!(comic.size(1), Some((60, 40)));
        assert!(comic.info.right_to_left);
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(metadata.title.as_deref(), Some("Night Owls #3"));
        assert_eq!(metadata.authors, ["Ann Author", "Bo Writer"]);
        assert_eq!(metadata.language.as_deref(), Some("ja"));
        assert_eq!(
            image::load_from_memory(&metadata.cover.unwrap())
                .unwrap()
                .width(),
            30
        );
    }

    #[test]
    fn pages_are_drawn_at_any_size() {
        use crate::pdf::{Area, Pages as _, Request};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("issue.cbz");
        write(&path, &[("1.png", 200, 300), ("2.png", 300, 200)], None);
        let mut pages = Pages::new(Comic::open(&path).unwrap());
        assert_eq!(pages.sizes(), [(200.0, 300.0), (300.0, 200.0)]);
        let whole = pages
            .picture(Request {
                page: 0,
                scale: 0.5,
                area: None,
            })
            .unwrap();
        assert_eq!((whole.width, whole.height), (100, 150));
        assert_eq!(whole.pixels.len(), 100 * 150 * 4);
        let part = Area {
            x: 100.0,
            y: 50.0,
            width: 100.0,
            height: 100.0,
        };
        let zoomed = pages
            .picture(Request {
                page: 1,
                scale: 2.0,
                area: Some(part),
            })
            .unwrap();
        assert_eq!((zoomed.width, zoomed.height), (200, 200));
        assert_eq!(zoomed.area, part);
        assert!(
            pages
                .picture(Request {
                    page: 5,
                    scale: 1.0,
                    area: None
                })
                .is_none()
        );
        assert!(pages.text(0).text.is_empty());
    }

    #[test]
    fn archives_without_pages_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.cbz");
        write(&path, &[], Some("<ComicInfo/>"));
        assert!(matches!(Comic::open(&path), Err(Error::InvalidComic(_))));
    }
}
