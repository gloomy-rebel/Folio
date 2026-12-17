//! EPUB 2 and 3: metadata, covers, reading order and table of contents.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use zip::ZipArchive;

use crate::xml::{self, Element};
use crate::{Error, Metadata};

/// Largest entry we are willing to read into memory (cover images, package documents).
const MAX_ENTRY_BYTES: u64 = 32 * 1024 * 1024;

fn read_entry<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>, Error> {
    let entry = archive
        .by_name(name)
        .map_err(|_| Error::InvalidEpub(format!("missing {name}")))?;
    if entry.size() > MAX_ENTRY_BYTES {
        return Err(Error::InvalidEpub(format!("{name} is too large")));
    }
    let mut buf = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry.take(MAX_ENTRY_BYTES).read_to_end(&mut buf)?;
    Ok(buf)
}

fn read_text<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Result<String, Error> {
    let bytes = read_entry(archive, name)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

/// Resolves `href` relative to the directory of `base` inside the archive.
pub(crate) fn resolve_href(base: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or_default();
    let href = percent_decode(href);
    let mut parts: Vec<&str> = match base.rfind('/') {
        Some(i) => base[..i].split('/').collect(),
        None => Vec::new(),
    };
    for segment in href.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Finds the package document path from `META-INF/container.xml`.
fn rootfile<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<String, Error> {
    let container = xml::parse(&read_text(archive, "META-INF/container.xml")?)?;
    container
        .descendants("rootfile")
        .into_iter()
        .find(|r| {
            r.attr("media-type")
                .is_none_or(|m| m == "application/oebps-package+xml")
        })
        .and_then(|r| r.attr("full-path"))
        .map(str::to_owned)
        .ok_or_else(|| Error::InvalidEpub("container.xml has no rootfile".into()))
}

/// Returns the manifest href of the cover image, trying EPUB 3, EPUB 2 and heuristics.
fn cover_href(package: &Element) -> Option<String> {
    let manifest = package.child("manifest")?;
    let items: Vec<&Element> = manifest.children_named("item").collect();
    let is_image = |item: &&&Element| {
        item.attr("media-type")
            .is_some_and(|m| m.starts_with("image/"))
    };

    // EPUB 3: <item properties="cover-image">
    if let Some(item) = items.iter().find(|i| {
        i.attr("properties")
            .is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image"))
    }) {
        return item.attr("href").map(str::to_owned);
    }

    // EPUB 2: <meta name="cover" content="item-id">
    if let Some(id) = package
        .child("metadata")
        .into_iter()
        .flat_map(|m| m.descendants("meta"))
        .find(|m| m.attr("name") == Some("cover"))
        .and_then(|m| m.attr("content"))
        && let Some(item) = items
            .iter()
            .filter(is_image)
            .find(|i| i.attr("id") == Some(id) || i.attr("href") == Some(id))
    {
        return item.attr("href").map(str::to_owned);
    }

    // Heuristic: an image whose id or href mentions "cover".
    items
        .iter()
        .filter(is_image)
        .find(|i| {
            [i.attr("id"), i.attr("href")]
                .into_iter()
                .flatten()
                .any(|s| s.to_ascii_lowercase().contains("cover"))
        })
        .and_then(|i| i.attr("href"))
        .map(str::to_owned)
}

/// Reads metadata (title, authors, language, identifier, publisher, cover) from an EPUB.
pub fn read_metadata<R: Read + Seek>(reader: R) -> Result<Metadata, Error> {
    let mut archive = ZipArchive::new(reader)?;
    let opf_path = rootfile(&mut archive)?;
    let package = xml::parse(&read_text(&mut archive, &opf_path)?)?;
    let meta = package
        .child("metadata")
        .ok_or_else(|| Error::InvalidEpub("package has no metadata".into()))?;

    let first_text = |name: &str| meta.descendants(name).iter().find_map(|e| e.trimmed_text());

    // EPUB 3 marks roles with <meta refines="#id" property="role">; EPUB 2 with opf:role.
    let role_of = |creator: &Element| -> Option<String> {
        if let Some(role) = creator.attr("role") {
            return Some(role.to_owned());
        }
        let id = creator.attr("id")?;
        meta.descendants("meta")
            .into_iter()
            .find(|m| {
                m.attr("property") == Some("role")
                    && m.attr("refines").map(|r| r.trim_start_matches('#')) == Some(id)
            })
            .and_then(Element::trimmed_text)
    };
    let creators = meta.descendants("creator");
    let mut authors: Vec<String> = creators
        .iter()
        .filter(|c| role_of(c).is_none_or(|r| r == "aut"))
        .filter_map(|c| c.trimmed_text())
        .collect();
    if authors.is_empty() {
        authors = creators.iter().filter_map(|c| c.trimmed_text()).collect();
    }
    authors.dedup();

    let cover = match cover_href(&package) {
        Some(href) => read_entry(&mut archive, &resolve_href(&opf_path, &href)).ok(),
        None => None,
    };

    Ok(Metadata {
        title: first_text("title"),
        authors,
        language: first_text("language"),
        identifier: first_text("identifier"),
        publisher: first_text("publisher"),
        cover,
    })
}

/// One entry of a book's table of contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    /// The label shown to the reader.
    pub title: String,
    /// Archive path of the target document.
    pub path: String,
    /// Fragment identifier inside the target document, without `#`.
    pub fragment: Option<String>,
    /// Nesting depth, starting at 0.
    pub level: usize,
}

/// A document in the reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineItem {
    /// Archive path of the document.
    pub path: String,
    /// Whether the document belongs to the primary reading order.
    pub linear: bool,
}

/// The parts of an EPUB package needed to read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Package {
    /// Archive path of the package (OPF) document.
    pub opf_path: String,
    /// Book title, if any.
    pub title: Option<String>,
    /// Book language, if any.
    pub language: Option<String>,
    /// Reading order.
    pub spine: Vec<SpineItem>,
    /// Table of contents, flattened in reading order.
    pub toc: Vec<TocEntry>,
    /// Whether pages progress right to left.
    pub right_to_left: bool,
    /// Media type of each manifest item, by archive path.
    pub media_types: HashMap<String, String>,
}

/// An open EPUB file.
pub struct Archive<R> {
    zip: ZipArchive<R>,
    /// The parsed package.
    pub package: Package,
}

impl<R> std::fmt::Debug for Archive<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Archive")
            .field("package", &self.package)
            .finish_non_exhaustive()
    }
}

impl Archive<BufReader<File>> {
    /// Opens the EPUB at `path`.
    ///
    /// # Errors
    /// Fails if the file cannot be read or is not a valid EPUB.
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::new(BufReader::new(File::open(path)?))
    }
}

impl<R: Read + Seek> Archive<R> {
    /// Reads the package from an EPUB stream.
    ///
    /// # Errors
    /// Fails if the stream is not a valid EPUB or has no reading order.
    pub fn new(reader: R) -> Result<Self, Error> {
        let mut zip = ZipArchive::new(reader)?;
        let opf_path = rootfile(&mut zip)?;
        let opf = xml::parse(&read_text(&mut zip, &opf_path)?)?;
        let mut package = parse_package(&opf, &opf_path);
        if package.spine.is_empty() {
            return Err(Error::InvalidEpub("the reading order is empty".into()));
        }
        package.toc = read_toc(&mut zip, &opf, &opf_path).unwrap_or_default();
        Ok(Self { zip, package })
    }

    /// Reads a file from the archive by its path.
    ///
    /// # Errors
    /// Fails if the file is missing, too large or unreadable.
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, Error> {
        read_entry(&mut self.zip, path)
    }

    /// Reads a text file (UTF-8, BOM stripped) from the archive.
    ///
    /// # Errors
    /// Fails if the file is missing, too large or unreadable.
    pub fn read_text(&mut self, path: &str) -> Result<String, Error> {
        read_text(&mut self.zip, path)
    }
}

/// Resolves `href` (which may carry a `#fragment`) against the document at `base`.
pub fn resolve(base: &str, href: &str) -> (String, Option<String>) {
    let fragment = href
        .split_once('#')
        .map(|(_, f)| percent_decode(f))
        .filter(|f| !f.is_empty());
    let path = if href.starts_with('#') {
        base.to_owned()
    } else {
        resolve_href(base, href)
    };
    (path, fragment)
}

fn parse_package(opf: &Element, opf_path: &str) -> Package {
    let mut items: HashMap<&str, &Element> = HashMap::new();
    let mut media_types = HashMap::new();
    if let Some(manifest) = opf.child("manifest") {
        for item in manifest.children_named("item") {
            if let Some(id) = item.attr("id") {
                items.insert(id, item);
            }
            if let (Some(href), Some(media)) = (item.attr("href"), item.attr("media-type")) {
                media_types.insert(resolve_href(opf_path, href), media.to_owned());
            }
        }
    }
    let spine_element = opf.child("spine");
    let spine = spine_element
        .into_iter()
        .flat_map(|s| s.children_named("itemref"))
        .filter_map(|itemref| {
            let item = items.get(itemref.attr("idref")?)?;
            Some(SpineItem {
                path: resolve_href(opf_path, item.attr("href")?),
                linear: itemref.attr("linear") != Some("no"),
            })
        })
        .collect();
    let metadata = opf.child("metadata");
    let first = |name: &str| {
        metadata.and_then(|m| m.descendants(name).iter().find_map(|e| e.trimmed_text()))
    };
    Package {
        opf_path: opf_path.to_owned(),
        title: first("title"),
        language: first("language"),
        spine,
        toc: Vec::new(),
        right_to_left: spine_element.and_then(|s| s.attr("page-progression-direction"))
            == Some("rtl"),
        media_types,
    }
}

/// Reads the EPUB 3 navigation document, falling back to the EPUB 2 NCX.
fn read_toc<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    opf: &Element,
    opf_path: &str,
) -> Option<Vec<TocEntry>> {
    let manifest = opf.child("manifest")?;
    let nav = manifest.children_named("item").find(|i| {
        i.attr("properties")
            .is_some_and(|p| p.split_whitespace().any(|p| p == "nav"))
    });
    if let Some(href) = nav.and_then(|n| n.attr("href")) {
        let path = resolve_href(opf_path, href);
        if let Ok(doc) = read_text(zip, &path).and_then(|t| xml::parse(&t)) {
            let entries = nav_entries(&doc, &path);
            if !entries.is_empty() {
                return Some(entries);
            }
        }
    }
    let ncx_id = opf.child("spine").and_then(|s| s.attr("toc"));
    let ncx = manifest.children_named("item").find(|i| {
        ncx_id.is_some_and(|id| i.attr("id") == Some(id))
            || i.attr("media-type") == Some("application/x-dtbncx+xml")
    })?;
    let path = resolve_href(opf_path, ncx.attr("href")?);
    let doc = xml::parse(&read_text(zip, &path).ok()?).ok()?;
    let mut entries = Vec::new();
    if let Some(map) = doc.child("navMap") {
        ncx_points(map, &path, 0, &mut entries);
    }
    Some(entries)
}

fn nav_entries(doc: &Element, path: &str) -> Vec<TocEntry> {
    let navs = doc.descendants("nav");
    let Some(nav) = navs
        .iter()
        .find(|n| {
            n.attr("type")
                .is_some_and(|t| t.split_whitespace().any(|t| t == "toc"))
        })
        .or_else(|| navs.first())
    else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    if let Some(list) = nav.descendants("ol").first() {
        nav_list(list, path, 0, &mut entries);
    }
    entries
}

fn nav_list(list: &Element, path: &str, level: usize, out: &mut Vec<TocEntry>) {
    for li in list.children_named("li") {
        let label = li
            .children
            .iter()
            .find(|c| c.name == "a" || c.name == "span");
        if let Some(label) = label
            && let Some(title) = label.trimmed_deep_text()
        {
            let (target, fragment) = match label.attr("href") {
                Some(href) => resolve(path, href),
                None => (String::new(), None),
            };
            if !target.is_empty() {
                out.push(TocEntry {
                    title,
                    path: target,
                    fragment,
                    level,
                });
            }
        }
        if let Some(sub) = li.child("ol") {
            nav_list(sub, path, level + 1, out);
        }
    }
}

fn ncx_points(parent: &Element, path: &str, level: usize, out: &mut Vec<TocEntry>) {
    for point in parent.children_named("navPoint") {
        let title = point.child("navLabel").and_then(Element::trimmed_deep_text);
        let src = point.child("content").and_then(|c| c.attr("src"));
        if let (Some(title), Some(src)) = (title, src) {
            let (target, fragment) = resolve(path, src);
            out.push(TocEntry {
                title,
                path: target,
                fragment,
                level,
            });
        }
        ncx_points(point, path, level + 1, out);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    /// Builds an in-memory EPUB from (path, contents) pairs.
    pub(crate) fn build_epub(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("mimetype", stored).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    pub(crate) const CONTAINER: &[u8] = br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

    #[test]
    fn reads_epub3_metadata_and_cover() {
        let opf = br##"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:1234</dc:identifier>
    <dc:title>Frankenstein</dc:title>
    <dc:creator id="c1">Mary Shelley</dc:creator>
    <meta refines="#c1" property="role" scheme="marc:relators">aut</meta>
    <dc:creator id="c2">Some Illustrator</dc:creator>
    <meta refines="#c2" property="role" scheme="marc:relators">ill</meta>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="c" href="images/cover%20art.jpg" media-type="image/jpeg" properties="cover-image"/>
  </manifest>
</package>"##;
        let epub = build_epub(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf),
            ("OEBPS/images/cover art.jpg", b"JPEGDATA"),
        ]);

        let m = read_metadata(Cursor::new(epub)).unwrap();
        assert_eq!(m.title.as_deref(), Some("Frankenstein"));
        assert_eq!(m.authors, vec!["Mary Shelley".to_owned()]);
        assert_eq!(m.language.as_deref(), Some("en"));
        assert_eq!(m.identifier.as_deref(), Some("urn:uuid:1234"));
        assert_eq!(m.cover.as_deref(), Some(&b"JPEGDATA"[..]));
    }

    #[test]
    fn reads_epub2_cover_meta() {
        let opf = br#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>Walden</dc:title>
    <dc:creator opf:role="aut">Henry David Thoreau</dc:creator>
    <meta name="cover" content="cov"/>
  </metadata>
  <manifest><item id="cov" href="../cover.png" media-type="image/png"/></manifest>
</package>"#;
        let epub = build_epub(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf),
            ("cover.png", b"PNGDATA"),
        ]);

        let m = read_metadata(Cursor::new(epub)).unwrap();
        assert_eq!(m.title.as_deref(), Some("Walden"));
        assert_eq!(m.authors, vec!["Henry David Thoreau".to_owned()]);
        assert_eq!(m.cover.as_deref(), Some(&b"PNGDATA"[..]));
    }

    #[test]
    fn missing_container_is_invalid() {
        let epub = build_epub(&[("OEBPS/content.opf", b"<package/>")]);
        assert!(matches!(
            read_metadata(Cursor::new(epub)),
            Err(Error::InvalidEpub(_))
        ));
    }

    #[test]
    fn resolves_relative_hrefs() {
        assert_eq!(
            resolve_href("OEBPS/content.opf", "img/a.png"),
            "OEBPS/img/a.png"
        );
        assert_eq!(resolve_href("OEBPS/content.opf", "../a.png#x"), "a.png");
        assert_eq!(resolve_href("content.opf", "./a%20b.png"), "a b.png");
    }

    #[test]
    fn reads_spine_and_nav_toc() {
        let opf = br#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="c1" href="text/one.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/two%20b.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine page-progression-direction="rtl"><itemref idref="c1"/><itemref idref="c2" linear="no"/></spine>
</package>"#;
        let nav = br#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
  <nav epub:type="landmarks"><ol><li><a href="text/two%20b.xhtml">Wrong</a></li></ol></nav>
  <nav epub:type="toc"><ol>
    <li><a href="text/one.xhtml">Part <em>One</em></a>
      <ol><li><a href="text/two%20b.xhtml#s2">Section</a></li></ol></li>
  </ol></nav></body></html>"#;
        let data = build_epub(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf),
            ("OEBPS/nav.xhtml", nav),
            ("OEBPS/text/one.xhtml", b"<html/>"),
        ]);
        let mut epub = Archive::new(Cursor::new(data)).unwrap();
        let p = &epub.package;
        assert_eq!(p.title.as_deref(), Some("T"));
        assert!(p.right_to_left);
        assert_eq!(p.spine.len(), 2);
        assert_eq!(p.spine[1].path, "OEBPS/text/two b.xhtml");
        assert!(!p.spine[1].linear);
        assert_eq!(
            p.toc,
            vec![
                TocEntry {
                    title: "Part One".into(),
                    path: "OEBPS/text/one.xhtml".into(),
                    fragment: None,
                    level: 0
                },
                TocEntry {
                    title: "Section".into(),
                    path: "OEBPS/text/two b.xhtml".into(),
                    fragment: Some("s2".into()),
                    level: 1
                },
            ]
        );
        assert_eq!(epub.read_text("OEBPS/text/one.xhtml").unwrap(), "<html/>");
    }

    #[test]
    fn falls_back_to_ncx() {
        let opf = br#"<package version="2.0"><metadata/>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="c1" href="one.html" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="c1"/></spine></package>"#;
        let ncx = br#"<ncx><navMap>
  <navPoint id="a"><navLabel><text>Chapter 1</text></navLabel><content src="one.html#top"/>
    <navPoint id="b"><navLabel><text>Inner</text></navLabel><content src="one.html#in"/></navPoint>
  </navPoint></navMap></ncx>"#;
        let data = build_epub(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf),
            ("OEBPS/toc.ncx", ncx),
        ]);
        let epub = Archive::new(Cursor::new(data)).unwrap();
        let toc = &epub.package.toc;
        assert_eq!(toc.len(), 2);
        assert_eq!(toc[0].title, "Chapter 1");
        assert_eq!(toc[0].fragment.as_deref(), Some("top"));
        assert_eq!(toc[1].level, 1);
    }

    #[test]
    fn resolves_fragments() {
        assert_eq!(
            resolve("a/b.xhtml", "#n1"),
            ("a/b.xhtml".into(), Some("n1".into()))
        );
        assert_eq!(
            resolve("a/b.xhtml", "../c.xhtml#x"),
            ("c.xhtml".into(), Some("x".into()))
        );
        assert_eq!(resolve("a/b.xhtml", "c.xhtml#"), ("a/c.xhtml".into(), None));
    }
}
