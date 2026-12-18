//! Recognising the files of one audiobook, and their chapters.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use folio_formats::audio::{self, Recording};

use crate::model::{Audio, AudioChapter, AudioTrack, Book, Kind, title_from_file_name};

/// File names of covers kept next to the sound.
const COVERS: [&str; 6] = [
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
];

/// A file of an audiobook in several parts.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) path: PathBuf,
    recording: Recording,
}

/// The files of one audiobook, in the order they play.
#[derive(Debug)]
pub(crate) struct Parts {
    /// The folder they are in, above those for discs.
    pub(crate) folder: PathBuf,
    pub(crate) files: Vec<Part>,
}

/// A piece of a file name: numbers sort by value, so that 10 comes after 9.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Number(u64),
    Text(String),
}

fn pieces(name: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for c in name.to_lowercase().chars() {
        match (pieces.last_mut(), c.to_digit(10)) {
            (Some(Piece::Number(n)), Some(digit)) => {
                *n = n.saturating_mul(10).saturating_add(digit.into());
            }
            (_, Some(digit)) => pieces.push(Piece::Number(digit.into())),
            (Some(Piece::Text(text)), None) => text.push(c),
            (_, None) => pieces.push(Piece::Text(c.into())),
        }
    }
    pieces
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A name without its digits: the same for "Walden 01" and "Walden 02".
fn shape(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .collect()
}

/// Whether a folder holds one disc of a book: "CD 1", "Disc2", "Part 03".
fn is_disc(folder: &str) -> bool {
    let name = folder.to_lowercase();
    ["cd", "disc", "disk", "part"].iter().any(|word| {
        name.strip_prefix(word).is_some_and(|rest| {
            let number = rest.trim_matches([' ', '-', '_', '.', '#']);
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        })
    })
}

/// The folder of the book a file belongs to.
fn book_folder(file: &Path) -> PathBuf {
    let folder = file.parent().unwrap_or(Path::new(""));
    match (folder.file_name(), folder.parent()) {
        (Some(name), Some(parent)) if is_disc(&name.to_string_lossy()) => parent.to_path_buf(),
        _ => folder.to_path_buf(),
    }
}

fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(wanted))
}

/// Finds the files that make up audiobooks together, and the rest.
pub(crate) fn group(files: Vec<PathBuf>) -> (Vec<Parts>, Vec<PathBuf>) {
    let mut rest = Vec::new();
    // Folder and album, or the shape of the names where there is no album.
    let mut groups: Vec<((PathBuf, bool, String), Vec<Part>)> = Vec::new();
    let mut folders = std::collections::HashMap::<PathBuf, usize>::new();
    for file in &files {
        if Kind::from_path(file) == Some(Kind::Audiobook) {
            *folders.entry(book_folder(file)).or_default() += 1;
        }
    }
    for path in files {
        let folder = book_folder(&path);
        if Kind::from_path(&path) != Some(Kind::Audiobook) || folders[&folder] < 2 {
            rest.push(path);
            continue;
        }
        let Ok(recording) = audio::read(&path) else {
            rest.push(path);
            continue;
        };
        // An M4B is mostly a whole book, of a series perhaps. Its parts have numbers.
        let whole = has_extension(&path, "m4b") && recording.track.is_none();
        let key = match &recording.album {
            _ if whole => None,
            Some(album) => Some((folder, true, album.to_lowercase())),
            None if has_extension(&path, "m4b") => None,
            None => Some((folder, false, shape(&stem(&path)))),
        };
        let Some(key) = key else {
            rest.push(path);
            continue;
        };
        let part = Part { path, recording };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, parts)) => parts.push(part),
            None => groups.push((key, vec![part])),
        }
    }

    let mut books = Vec::new();
    for ((folder, ..), mut files) in groups {
        if files.len() < 2 {
            rest.extend(files.into_iter().map(|f| f.path));
        } else {
            sort(&mut files, &folder);
            books.push(Parts { folder, files });
        }
    }
    (books, rest)
}

/// Puts files in the order of their disc and track numbers, or of their names if those
/// are missing or repeat.
fn sort(files: &mut [Part], folder: &Path) {
    let disc_of = |part: &Part| {
        let name = part.path.parent()?.file_name()?.to_string_lossy();
        pieces(&name).into_iter().find_map(|piece| match piece {
            Piece::Number(n) if is_disc(&name) => Some(n),
            _ => None,
        })
    };
    let number = |part: &Part| {
        let disc = part.recording.disc.map(u64::from).or_else(|| disc_of(part));
        Some((disc.unwrap_or(0), part.recording.track?))
    };
    let numbers: HashSet<_> = files.iter().filter_map(number).collect();
    if numbers.len() == files.len() {
        files.sort_by_key(number);
    } else {
        files.sort_by_cached_key(|part| {
            let name = part.path.strip_prefix(folder).unwrap_or(&part.path);
            pieces(&name.to_string_lossy())
        });
    }
}

impl Parts {
    /// The album, or else the name of the folder.
    pub(crate) fn title(&self) -> String {
        self.files[0].recording.album.clone().unwrap_or_else(|| {
            let folder = self.folder.file_name().map(PathBuf::from);
            let name = folder.unwrap_or_else(|| self.files[0].path.clone());
            // Nothing after a dot in a folder's name is an extension.
            title_from_file_name(Path::new(&format!("{}.x", name.to_string_lossy())))
        })
    }

    pub(crate) fn authors(&self) -> Vec<String> {
        self.files[0].recording.metadata.authors.clone()
    }

    /// The cover in the files, or next to them.
    pub(crate) fn cover(&self) -> Option<Vec<u8>> {
        self.files
            .iter()
            .find_map(|f| f.recording.metadata.cover.clone())
            .or_else(|| {
                COVERS
                    .iter()
                    .find_map(|name| std::fs::read(self.folder.join(name)).ok())
            })
    }

    /// The files, as stored at `paths`, and all chapters.
    pub(crate) fn audio(&self, paths: Vec<PathBuf>, hashes: Vec<String>) -> Audio {
        let recordings: Vec<_> = self.files.iter().map(|f| &f.recording).collect();
        let stems: Vec<_> = self.files.iter().map(|f| stem(&f.path)).collect();
        let distinct: HashSet<_> = recordings.iter().filter_map(|r| r.title.as_ref()).collect();
        let alike = stems.iter().all(|s| shape(s) == shape(&stems[0]));
        let titles = (0..self.files.len()).map(|i| match &recordings[i].title {
            Some(title) if distinct.len() == self.files.len() => title.clone(),
            _ if alike => format!("Chapter {}", i + 1),
            _ => title_from_file_name(&self.files[i].path),
        });

        let mut start = Duration::ZERO;
        let mut chapters = Vec::new();
        for (recording, title) in recordings.iter().zip(titles) {
            chapters.extend(chapters_of(recording, title, start));
            start += recording.duration;
        }
        let tracks = paths
            .into_iter()
            .zip(hashes)
            .zip(&recordings)
            .map(|((path, hash), recording)| AudioTrack {
                path,
                hash,
                duration: recording.duration,
            })
            .collect();
        Audio { tracks, chapters }
    }
}

/// The chapters in a file that starts at `offset`, or one chapter called `title`.
fn chapters_of(recording: &Recording, title: String, offset: Duration) -> Vec<AudioChapter> {
    let inside: Vec<_> = recording
        .chapters
        .iter()
        .filter(|c| recording.duration.is_zero() || c.start < recording.duration)
        .collect();
    if inside.len() < 2 {
        return vec![AudioChapter {
            title,
            start: offset,
        }];
    }
    let mut chapters: Vec<_> = inside
        .iter()
        .enumerate()
        .map(|(i, chapter)| AudioChapter {
            title: if chapter.title.is_empty() {
                format!("Chapter {}", i + 1)
            } else {
                chapter.title.clone()
            },
            start: offset + chapter.start,
        })
        .collect();
    if inside[0].start < Duration::from_secs(2) {
        chapters[0].start = offset;
    } else {
        // Sound before the first chapter.
        let opening = AudioChapter {
            title: "Opening".into(),
            start: offset,
        };
        chapters.insert(0, opening);
    }
    chapters
}

/// Reads the length and the chapters of an audiobook in one file. The length is zero if
/// the file does not tell it.
pub fn inspect(book: &Book) -> Audio {
    let recording = audio::read(&book.path).unwrap_or_else(|e| {
        tracing::info!(book = %book.title, error = %e, "no chapters");
        Recording::default()
    });
    Audio {
        chapters: chapters_of(&recording, book.title.clone(), Duration::ZERO),
        tracks: vec![AudioTrack {
            path: book.path.clone(),
            hash: book.hash.clone(),
            duration: recording.duration,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppPaths;
    use crate::import::{self, ImportReport};
    use std::collections::HashSet;

    /// The tags of a file: album, title, disc and track; empty and 0 for none.
    type Tags<'a> = (&'a str, &'a str, u32, u32);

    /// A FLAC file with a second of silence, different for every `seed`.
    fn write(path: &Path, seed: u8, (album, title, disc, track): Tags<'_>) {
        let mut comments = vec![
            format!("SEED={seed}"),
            format!("ALBUM={album}"),
            format!("TITLE={title}"),
        ];
        if disc > 0 {
            comments.push(format!("DISCNUMBER={disc}"));
        }
        if track > 0 {
            comments.push(format!("TRACKNUMBER={track}"));
        }
        comments.retain(|c| !c.ends_with('='));
        let mut tags = 0_u32.to_le_bytes().to_vec();
        tags.extend(u32::try_from(comments.len()).unwrap().to_le_bytes());
        for comment in comments {
            tags.extend(u32::try_from(comment.len()).unwrap().to_le_bytes());
            tags.extend(comment.as_bytes());
        }
        // 44.1 kHz, mono, 16 bits, 44,100 samples.
        let mut info = vec![16, 0, 16, 0, 0, 0, 0, 0, 0, 0];
        info.extend([0x0A, 0xC4, 0x40, 0xF0, 0, 0, 0xAC, 0x44]);
        info.extend([0; 16]);
        let block = |kind: u8, data: &[u8]| {
            let size = u32::try_from(data.len()).unwrap().to_be_bytes();
            [&[kind, size[1], size[2], size[3]], data].concat()
        };
        let file = [b"fLaC".to_vec(), block(0, &info), block(0x84, &tags)].concat();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, file).unwrap();
    }

    struct Setup {
        _dirs: [tempfile::TempDir; 2],
        from: PathBuf,
        paths: AppPaths,
    }

    fn setup() -> Setup {
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        Setup {
            from: dirs[0].path().join("Books"),
            paths: AppPaths::rooted(dirs[1].path()),
            _dirs: dirs,
        }
    }

    impl Setup {
        fn import(&self, known: &HashSet<String>, copy: bool) -> ImportReport {
            import::import(std::slice::from_ref(&self.from), known, &self.paths, copy)
        }
    }

    fn titles(audio: &Audio) -> Vec<&str> {
        audio.chapters.iter().map(|c| c.title.as_str()).collect()
    }

    #[test]
    fn files_of_one_album_become_one_book() {
        let s = setup();
        for (i, (file, tags)) in [
            ("Walden/CD 1/b.flac", ("Walden", "Reading", 1, 2)),
            ("Walden/CD 1/a.flac", ("Walden", "Sounds", 1, 3)),
            ("Walden/CD 1/c.flac", ("Walden", "Economy", 1, 1)),
            ("Walden/CD 2/a.flac", ("Walden", "Solitude", 2, 1)),
            ("Walden/other.flac", ("Emma", "Emma", 0, 0)),
        ]
        .into_iter()
        .enumerate()
        {
            write(&s.from.join(file), u8::try_from(i).unwrap(), tags);
        }
        std::fs::write(s.from.join("Walden/cover.png"), image_png()).unwrap();

        let report = s.import(&HashSet::new(), true);
        assert_eq!(report.failures, []);
        let find = |title: &str| report.books.iter().find(|b| b.title == title).unwrap();
        assert_eq!(report.books.len(), 2);
        let walden = find("Walden");
        let audio = &report.audio[&walden.id];
        assert_eq!(titles(audio), ["Economy", "Reading", "Sounds", "Solitude"]);
        assert_eq!(audio.duration(), Duration::from_secs(4));
        assert_eq!(audio.chapters[2].start, Duration::from_secs(2));
        assert!(
            audio
                .tracks
                .iter()
                .all(|t| t.path.starts_with(&walden.path))
        );
        assert!(audio.tracks.iter().all(|t| t.path.exists()));
        assert!(walden.cover.is_some());
        assert_eq!(report.audio[&find("Emma").id].tracks.len(), 1);

        // Adding it again, or one of its files, changes nothing.
        let library = crate::Library::open_in_memory().unwrap();
        for book in &report.books {
            library
                .insert_audiobook(book, &report.audio[&book.id])
                .unwrap();
        }
        let known = library.hashes().unwrap();
        let again = s.import(&known, true);
        assert_eq!((again.books.len(), again.duplicates.len()), (0, 2));
        let file = s.from.join("Walden/CD 1/a.flac");
        let one = import::import(&[file], &known, &s.paths, true);
        assert_eq!((one.books.len(), one.duplicates.len()), (0, 1));

        import::delete_owned_files(walden, &s.paths);
        assert!(!walden.path.exists());
        assert!(find("Emma").path.exists());
    }

    #[test]
    fn files_without_tags_belong_together_if_their_names_do() {
        let s = setup();
        let none = ("", "", 0, 0);
        for (i, name) in ["part10", "part9", "part1"].iter().enumerate() {
            let path = s.from.join(format!("The_Odyssey v1.2/{name}.flac"));
            write(&path, u8::try_from(i).unwrap(), none);
        }
        write(&s.from.join("loose/Emma.flac"), 8, none);
        write(&s.from.join("loose/Persuasion.flac"), 9, none);

        let report = s.import(&HashSet::new(), false);
        let mut found: Vec<_> = report.books.iter().map(|b| b.title.as_str()).collect();
        found.sort_unstable();
        assert_eq!(found, ["Emma", "Persuasion", "The Odyssey v1.2"]);
        let odyssey = report
            .books
            .iter()
            .find(|b| !b.managed && b.title.starts_with("The"));
        let audio = &report.audio[&odyssey.unwrap().id];
        assert_eq!(titles(audio), ["Chapter 1", "Chapter 2", "Chapter 3"]);
        let names: Vec<_> = audio.tracks.iter().map(|t| stem(&t.path)).collect();
        assert_eq!(names, ["part1", "part9", "part10"]);
        // Files that were only referred to stay.
        import::delete_owned_files(odyssey.unwrap(), &s.paths);
        assert!(audio.tracks.iter().all(|t| t.path.exists()));
    }

    #[test]
    fn files_added_one_by_one_before_can_be_combined() {
        let s = setup();
        for i in 1..=3 {
            write(
                &s.from.join(format!("{i}.flac")),
                i,
                ("Emma", "", 0, i.into()),
            );
        }
        let known = (1..=3)
            .map(|i| import::hash_file(&s.from.join(format!("{i}.flac"))).unwrap())
            .collect();
        let report = s.import(&known, true);
        assert_eq!(report.books.len(), 1);
        assert_eq!(report.audio[&report.books[0].id].tracks.len(), 3);
    }

    #[test]
    fn chapters_inside_files_are_kept() {
        let chapter = |title: &str, start| audio::Chapter {
            title: title.into(),
            start: Duration::from_secs(start),
        };
        let recording = |chapters| Recording {
            duration: Duration::from_secs(100),
            chapters,
            ..Recording::default()
        };
        let at = |r: &Recording| -> Vec<(String, u64)> {
            chapters_of(r, "File".into(), Duration::from_secs(1000))
                .into_iter()
                .map(|c| (c.title, c.start.as_secs()))
                .collect()
        };
        let named = recording(vec![chapter("A", 1), chapter("", 50), chapter("Late", 500)]);
        assert_eq!(at(&named), [("A".into(), 1000), ("Chapter 2".into(), 1050)]);
        let opening = recording(vec![chapter("A", 30), chapter("B", 50)]);
        assert_eq!(at(&opening)[0], ("Opening".into(), 1000));
        assert_eq!(at(&opening).len(), 3);
        let single = recording(vec![chapter("Only", 0)]);
        assert_eq!(at(&single), [("File".into(), 1000)]);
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
}
