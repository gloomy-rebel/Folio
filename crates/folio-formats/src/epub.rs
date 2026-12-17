//! EPUB 2 and 3 metadata and cover extraction.

use std::io::{Read, Seek};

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
}
