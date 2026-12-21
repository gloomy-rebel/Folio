//! Importing files into the library: hashing, metadata, copying and covers.
//!
//! Everything here is blocking I/O meant to run off the UI thread; the
//! resulting [`Book`]s are inserted into the [`Library`](crate::Library) afterwards.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;

use crate::audiobook;
use crate::model::{Audio, Book, BookId, Kind, title_from_file_name};
use crate::paths::AppPaths;

/// Put before the hash of a file that is a part of an audiobook.
pub const PART: &str = "part:";

/// What happened to each file of an import batch.
#[derive(Debug, Clone, Default)]
pub struct ImportReport {
    /// Books ready to insert into the library.
    pub books: Vec<Book>,
    /// Files and chapters of the audiobooks among them.
    pub audio: HashMap<BookId, Audio>,
    /// Files whose contents are already in the library (or earlier in the batch).
    pub duplicates: Vec<PathBuf>,
    /// Files that could not be imported, with a reason.
    pub failures: Vec<(PathBuf, String)>,
}

impl ImportReport {
    /// A short human summary such as "Added 3 books · 1 already in library".
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        match self.books.len() {
            0 => {}
            1 => parts.push(String::from("Added 1 item")),
            n => parts.push(format!("Added {n} items")),
        }
        if !self.duplicates.is_empty() {
            parts.push(format!("{} already in library", self.duplicates.len()));
        }
        if !self.failures.is_empty() {
            parts.push(format!("{} could not be added", self.failures.len()));
        }
        if parts.is_empty() {
            String::from("Nothing to add")
        } else {
            parts.join(" · ")
        }
    }
}

/// Expands folders recursively and keeps supported files.
///
/// Hidden entries found inside folders are skipped; paths given explicitly are not.
pub fn collect_files(inputs: &[PathBuf]) -> Vec<PathBuf> {
    fn hidden(path: &Path) -> bool {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
    }

    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = inputs.iter().rev().cloned().collect();
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&path) {
                let mut children: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| !hidden(p))
                    .collect();
                children.sort();
                stack.extend(children.into_iter().rev());
            }
        } else if Kind::from_path(&path).is_some() {
            out.push(path);
        }
    }
    out
}

/// BLAKE3 hash of a file's contents, hex-encoded.
pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(File::open(path)?)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Imports every supported file under `inputs`.
///
/// `known_hashes` are the hashes already in the library; when `copy` is set,
/// files are copied into the managed library folder.
#[allow(clippy::implicit_hasher)]
pub fn import(
    inputs: &[PathBuf],
    known_hashes: &HashSet<String>,
    paths: &AppPaths,
    copy: bool,
) -> ImportReport {
    let mut report = ImportReport::default();
    if let Err(e) = paths.ensure() {
        report.failures = inputs.iter().map(|p| (p.clone(), e.to_string())).collect();
        return report;
    }

    let mut seen = known_hashes.clone();
    let (books, files) = audiobook::group(collect_files(inputs));
    for parts in books {
        import_parts(parts, &mut seen, paths, copy, &mut report);
    }
    for path in files {
        let hash = match hash_file(&path) {
            Ok(hash) => hash,
            Err(e) => {
                report.failures.push((path, e.to_string()));
                continue;
            }
        };
        if seen.contains(&format!("{PART}{hash}")) || !seen.insert(hash.clone()) {
            report.duplicates.push(path);
            continue;
        }
        match import_one(&path, hash, paths, copy) {
            Ok(book) => {
                if book.kind == Kind::Audiobook {
                    report.audio.insert(book.id, audiobook::inspect(&book));
                }
                report.books.push(book);
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "import failed");
                report.failures.push((path, e));
            }
        }
    }
    report
}

/// Imports the files of one audiobook.
fn import_parts(
    parts: audiobook::Parts,
    seen: &mut HashSet<String>,
    paths: &AppPaths,
    copy: bool,
    report: &mut ImportReport,
) {
    let folder = parts.folder.clone();
    let mut hashes = Vec::new();
    for file in &parts.files {
        match hash_file(&file.path) {
            Ok(hash) => hashes.push(hash),
            // A book with a hole in it is no use.
            Err(e) => {
                report.failures.push((file.path.clone(), e.to_string()));
                return;
            }
        }
    }
    let hash = blake3::hash(hashes.join(" ").as_bytes())
        .to_hex()
        .to_string();
    let parts_known = hashes.iter().all(|h| seen.contains(&format!("{PART}{h}")));
    if parts_known || !seen.insert(hash.clone()) {
        report.duplicates.push(folder);
        return;
    }
    seen.extend(hashes.iter().map(|h| format!("{PART}{h}")));

    let id = BookId::new();
    let (stored, files) = if copy {
        let dir = paths.library_dir().join(id.0.to_string());
        match copy_parts(&parts, &dir) {
            Ok(files) => (dir, files),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                report.failures.push((folder, e.to_string()));
                return;
            }
        }
    } else {
        let full = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let files = parts.files.iter().map(|f| full(&f.path)).collect();
        (full(&folder), files)
    };
    let cover = store_cover(id, parts.cover().as_deref(), &folder, paths);
    report.audio.insert(id, parts.audio(files, hashes));
    report.books.push(Book {
        id,
        hash,
        kind: Kind::Audiobook,
        title: parts.title(),
        authors: parts.authors(),
        language: None,
        identifier: None,
        publisher: None,
        path: stored,
        managed: copy,
        cover,
        added_at: OffsetDateTime::now_utc(),
        last_opened_at: None,
        finished_at: None,
        want_to_read: false,
        progress: None,
        location: None,
    });
}

fn copy_parts(parts: &audiobook::Parts, dir: &Path) -> io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut files = Vec::new();
    for (i, file) in parts.files.iter().enumerate() {
        let ext = file
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let dest = dir.join(format!("{:03}.{ext}", i + 1));
        std::fs::copy(&file.path, &dest)?;
        files.push(dest);
    }
    Ok(files)
}

fn import_one(path: &Path, hash: String, paths: &AppPaths, copy: bool) -> Result<Book, String> {
    let kind = Kind::from_path(path).ok_or("unsupported file type")?;
    let metadata = match folio_formats::read_metadata(path) {
        Ok(metadata) => metadata,
        // An EPUB or comic we cannot open is unusable; other kinds fall back to the
        // file name.
        Err(e) if matches!(kind, Kind::Epub | Kind::Comic) => return Err(e.to_string()),
        Err(e) => {
            tracing::info!(path = %path.display(), error = %e, "no metadata, using file name");
            folio_formats::Metadata::default()
        }
    };

    let id = BookId::new();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let stored = if copy {
        let dest = paths.library_dir().join(format!("{}.{ext}", id.0));
        std::fs::copy(path, &dest).map_err(|e| e.to_string())?;
        dest
    } else {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    };

    let cover = store_cover(id, metadata.cover.as_deref(), path, paths);

    Ok(Book {
        id,
        hash,
        kind,
        title: metadata.title.unwrap_or_else(|| title_from_file_name(path)),
        authors: metadata.authors,
        language: metadata.language,
        identifier: metadata.identifier,
        publisher: metadata.publisher,
        path: stored,
        managed: copy,
        cover,
        added_at: OffsetDateTime::now_utc(),
        last_opened_at: None,
        finished_at: None,
        want_to_read: false,
        progress: None,
        location: None,
    })
}

/// Writes a cover thumbnail and returns its path.
fn store_cover(id: BookId, cover: Option<&[u8]>, path: &Path, paths: &AppPaths) -> Option<PathBuf> {
    let thumb = folio_formats::cover::thumbnail(cover?)
        .inspect_err(|e| tracing::info!(path = %path.display(), error = %e, "cover skipped"))
        .ok()?;
    let dest = paths.covers_dir().join(format!("{}.jpg", id.0));
    std::fs::write(&dest, thumb).ok()?;
    Some(dest)
}

/// Reads title, authors and cover of a book that is already in the library. `None` if
/// that is still not possible, such as for a locked PDF.
pub fn describe(mut book: Book, paths: &AppPaths) -> Option<Book> {
    let metadata = folio_formats::read_metadata(&book.path)
        .inspect_err(|e| tracing::info!(book = %book.title, error = %e, "not described"))
        .ok()?;
    book.cover = store_cover(book.id, metadata.cover.as_deref(), &book.path, paths);
    if let Some(title) = metadata.title {
        book.title = title;
    }
    if !metadata.authors.is_empty() {
        book.authors = metadata.authors;
    }
    Some(book)
}

/// Deletes the files Folio owns for a removed book: its cover and, if it was
/// copied into the library, the book file. Files referenced in place are kept.
pub fn delete_owned_files(book: &Book, paths: &AppPaths) {
    let library_dir = paths.library_dir();
    if book.managed && book.path.starts_with(&library_dir) {
        // The parts of an audiobook are in a folder of their own, named after its id.
        if book.path == library_dir.join(book.id.0.to_string()) {
            let _ = std::fs::remove_dir_all(&book.path);
        } else {
            let _ = std::fs::remove_file(&book.path);
        }
    }
    if let Some(cover) = &book.cover
        && cover.starts_with(paths.covers_dir())
    {
        let _ = std::fs::remove_file(cover);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    fn write_epub(path: &Path, title: &str, with_cover: bool) {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("mimetype", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"application/epub+zip").unwrap();
        zip.start_file("META-INF/container.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(
            br#"<container><rootfiles><rootfile full-path="content.opf"/></rootfiles></container>"#,
        )
        .unwrap();
        zip.start_file("content.opf", SimpleFileOptions::default())
            .unwrap();
        let manifest = if with_cover {
            r#"<item id="c" href="c.png" media-type="image/png" properties="cover-image"/>"#
        } else {
            ""
        };
        write!(
            zip,
            r#"<package version="3.0"><metadata><dc:title xmlns:dc="dc">{title}</dc:title><dc:creator xmlns:dc="dc">Ann Author</dc:creator></metadata><manifest>{manifest}</manifest></package>"#
        )
        .unwrap();
        if with_cover {
            let img = image_png();
            zip.start_file("c.png", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&img).unwrap();
        }
        std::fs::write(path, zip.finish().unwrap().into_inner()).unwrap();
    }

    fn image_png() -> Vec<u8> {
        // 1×1 red PNG.
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ]
    }

    #[test]
    fn imports_copies_dedupes_and_reports() {
        let src = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let paths = AppPaths::rooted(root.path());

        let nested = src.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        write_epub(&src.path().join("a.epub"), "Alpha", true);
        std::fs::copy(src.path().join("a.epub"), nested.join("copy.epub")).unwrap();
        write_epub(&nested.join("b.epub"), "Beta", false);
        std::fs::write(src.path().join("broken.epub"), b"not a zip").unwrap();
        std::fs::write(src.path().join("notes.docx"), b"ignored").unwrap();
        std::fs::write(src.path().join("a_story.txt"), b"Once upon a time.").unwrap();
        std::fs::write(src.path().join("empty.cbz"), b"not a comic").unwrap();
        std::fs::write(src.path().join(".hidden.epub"), b"ignored").unwrap();
        std::fs::write(src.path().join("my_scan.pdf"), b"%PDF-1.7").unwrap();

        let report = import(&[src.path().to_path_buf()], &HashSet::new(), &paths, true);

        let mut titles: Vec<_> = report.books.iter().map(|b| b.title.as_str()).collect();
        titles.sort_unstable();
        assert_eq!(titles, ["Alpha", "Beta", "a story", "my scan"]);
        assert_eq!(report.duplicates.len(), 1);
        assert_eq!(report.failures.len(), 2, "the broken EPUB and comic");
        assert_eq!(
            report.summary(),
            "Added 4 items · 1 already in library · 2 could not be added"
        );

        let alpha = report.books.iter().find(|b| b.title == "Alpha").unwrap();
        assert!(alpha.path.starts_with(paths.library_dir()) && alpha.path.exists());
        assert!(alpha.cover.as_ref().is_some_and(|c| c.exists()));
        assert_eq!(alpha.authors, ["Ann Author"]);

        delete_owned_files(alpha, &paths);
        assert!(!alpha.path.exists());
        assert!(!alpha.cover.as_ref().unwrap().exists());
    }

    #[test]
    fn known_hashes_are_skipped_and_references_kept_in_place() {
        let src = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let paths = AppPaths::rooted(root.path());
        let file = src.path().join("x.epub");
        write_epub(&file, "X", false);

        let known = HashSet::from([hash_file(&file).unwrap()]);
        assert_eq!(
            import(std::slice::from_ref(&file), &known, &paths, false)
                .duplicates
                .len(),
            1
        );

        let report = import(std::slice::from_ref(&file), &HashSet::new(), &paths, false);
        let book = &report.books[0];
        assert!(!book.managed);
        delete_owned_files(book, &paths);
        assert!(
            file.exists(),
            "files referenced in place must never be deleted"
        );
    }
}
