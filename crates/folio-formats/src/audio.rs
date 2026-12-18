//! Audiobook metadata and chapters from embedded tags (M4B/M4A, MP3, FLAC, Ogg, Opus).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use lofty::config::ParseOptions;
use lofty::file::FileType;
use lofty::flac::FlacFile;
use lofty::id3::v2::Frame;
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, VorbisFile};
use lofty::prelude::*;

use crate::{Error, Metadata};

/// A place in a file where a chapter starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    /// Its title; may be empty.
    pub title: String,
    /// When it starts.
    pub start: Duration,
}

/// One audio file: a whole audiobook or a part of one.
#[derive(Debug, Clone, Default)]
pub struct Recording {
    /// Title, author and cover for the library.
    pub metadata: Metadata,
    /// The album, which is the title of the whole book.
    pub album: Option<String>,
    /// The title of this file.
    pub title: Option<String>,
    /// Number of the disc.
    pub disc: Option<u32>,
    /// Number on the disc.
    pub track: Option<u32>,
    /// How long it plays.
    pub duration: Duration,
    /// Chapters inside the file, in order; empty if it has none.
    pub chapters: Vec<Chapter>,
}

/// Reads title, author and cover art from an audio file's tags.
///
/// For audiobooks the album is usually the book title, so it is preferred over
/// the track title; the album artist is preferred over the track artist.
pub fn read_metadata(path: &Path) -> Result<Metadata, Error> {
    read(path).map(|file| file.metadata)
}

/// Reads everything about an audio file but its sound.
pub fn read(path: &Path) -> Result<Recording, Error> {
    let tagged = lofty::probe::Probe::open(path)
        .map_err(|e| Error::Audio(e.to_string()))?
        .guess_file_type()?
        .read()
        .map_err(|e| Error::Audio(e.to_string()))?;
    let mut file = Recording {
        duration: tagged.properties().duration(),
        chapters: chapters(path, tagged.file_type()),
        ..Recording::default()
    };
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(file);
    };

    let clean = |s: Option<std::borrow::Cow<'_, str>>| {
        s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    file.album = clean(tag.album());
    file.title = clean(tag.title());
    file.disc = tag.disk();
    file.track = tag.track();
    let author =
        clean(tag.get_string(ItemKey::AlbumArtist).map(Into::into)).or_else(|| clean(tag.artist()));
    file.metadata = Metadata {
        title: file.album.clone().or_else(|| file.title.clone()),
        authors: author.into_iter().collect(),
        cover: tag.pictures().first().map(|p| p.data().to_vec()),
        ..Metadata::default()
    };
    Ok(file)
}

/// The chapters in a file. Unreadable ones are not worth failing for.
fn chapters(path: &Path, kind: FileType) -> Vec<Chapter> {
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(false);
    let open = || File::open(path).map(BufReader::new).ok();
    let comments = |file: &mut BufReader<File>| match kind {
        FileType::Flac => FlacFile::read_from(file, options)
            .ok()?
            .vorbis_comments()
            .map(from_comments),
        FileType::Vorbis => {
            let file = <VorbisFile as AudioFile>::read_from(file, options).ok()?;
            Some(from_comments(file.vorbis_comments()))
        }
        FileType::Opus => {
            let file = <OpusFile as AudioFile>::read_from(file, options).ok()?;
            Some(from_comments(file.vorbis_comments()))
        }
        _ => None,
    };
    let found = match kind {
        FileType::Mp4 => crate::mp4::chapters(path).ok(),
        FileType::Mpeg => open().and_then(|mut file| {
            let file = MpegFile::read_from(&mut file, options).ok()?;
            Some(file.id3v2()?.into_iter().filter_map(from_frame).collect())
        }),
        _ => open().and_then(|mut file| comments(&mut file)),
    };
    let mut found: Vec<Chapter> = found.unwrap_or_default();
    found.sort_by_key(|c| c.start);
    found.dedup_by_key(|c| c.start);
    found
}

/// A chapter in an MP3 file's tag.
fn from_frame(frame: &Frame<'_>) -> Option<Chapter> {
    let Frame::Chapter(chapter) = frame else {
        return None;
    };
    let title = chapter.children.iter().find_map(|child| match child {
        Frame::Text(text) if text.id().as_str() == "TIT2" => Some(text.value.trim().to_owned()),
        _ => None,
    });
    Some(Chapter {
        title: title.unwrap_or_default(),
        start: Duration::from_millis(chapter.times.start.into()),
    })
}

/// Chapters as `CHAPTER001=00:12:34.567` and `CHAPTER001NAME=Title`.
fn from_comments(comments: &VorbisComments) -> Vec<Chapter> {
    comments
        .items()
        .filter_map(|(key, value)| {
            let key = key.to_ascii_uppercase();
            let digits = key.strip_prefix("CHAPTER")?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(Chapter {
                title: comments
                    .get(&format!("{key}NAME"))
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                start: clock(value)?,
            })
        })
        .collect()
}

/// A time such as `01:02:03.456`.
fn clock(time: &str) -> Option<Duration> {
    let seconds = time.trim().split(':').try_fold(0.0, |total, part| {
        part.parse::<f64>().ok().map(|part| total * 60.0 + part)
    })?;
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::id3::v2::{ChapterFrame, Id3v2Tag, TextInformationFrame};
    use lofty::tag::{Tag, TagType};

    fn sound(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../folio-audio/tests/sounds")
            .join(name);
        std::fs::copy(from, &path).unwrap();
        (dir, path)
    }

    #[test]
    fn every_format_tells_its_length_and_tags() {
        for (name, kind) in [
            ("rise.m4b", TagType::Mp4Ilst),
            ("rise.mp3", TagType::Id3v2),
            ("rise.flac", TagType::VorbisComments),
            ("rise.ogg", TagType::VorbisComments),
            ("rise.opus", TagType::VorbisComments),
        ] {
            let (_dir, path) = sound(name);
            let mut tag = Tag::new(kind);
            tag.set_album("The Book".into());
            tag.set_title("Part Two".into());
            tag.set_artist("Ann Author".into());
            tag.set_track(2);
            tag.set_disk(3);
            tag.save_to_path(&path, WriteOptions::default()).unwrap();

            let file = read(&path).unwrap();
            let seconds = file.duration.as_secs_f64();
            assert!((seconds - 6.0).abs() < 0.3, "{name}: {seconds}");
            assert_eq!(file.album.as_deref(), Some("The Book"), "{name}");
            assert_eq!(file.title.as_deref(), Some("Part Two"), "{name}");
            assert_eq!((file.disc, file.track), (Some(3), Some(2)), "{name}");
            assert_eq!(file.metadata.title.as_deref(), Some("The Book"));
            assert_eq!(file.metadata.authors, ["Ann Author"]);
            assert_eq!(file.chapters, []);
        }
    }

    #[test]
    fn reads_chapters_of_mp3_files() {
        let (_dir, path) = sound("rise.mp3");
        let mut tag = Id3v2Tag::new();
        for (id, start, title) in [("b", 2500, "Second"), ("a", 0, "First")] {
            let title = TextInformationFrame::new(
                lofty::id3::v2::FrameId::new("TIT2").unwrap(),
                lofty::TextEncoding::UTF8,
                title,
            );
            let mut chapter = ChapterFrame::new(
                id,
                start..start + 1000,
                u32::MAX..u32::MAX,
                lofty::id3::v2::FrameList::default(),
            );
            chapter.children.insert(Frame::Text(title));
            tag.insert(Frame::Chapter(chapter));
        }
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        let chapters = read(&path).unwrap().chapters;
        assert_eq!(
            chapters,
            [
                Chapter {
                    title: "First".into(),
                    start: Duration::ZERO
                },
                Chapter {
                    title: "Second".into(),
                    start: Duration::from_millis(2500)
                },
            ]
        );
    }

    #[test]
    fn reads_chapters_of_ogg_files() {
        let (_dir, path) = sound("rise.ogg");
        let mut comments = VorbisComments::new();
        for (key, value) in [
            ("CHAPTER002", "00:00:03.250"),
            ("CHAPTER002NAME", "Night"),
            ("CHAPTER001", "00:00:00.000"),
            ("CHAPTER003", "soon"),
        ] {
            comments.push(key.into(), value.into());
        }
        comments
            .save_to_path(&path, WriteOptions::default())
            .unwrap();
        let chapters = read(&path).unwrap().chapters;
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "");
        assert_eq!(chapters[1].title, "Night");
        assert_eq!(chapters[1].start, Duration::from_millis(3250));
        assert_eq!(clock("01:02:03.5"), Some(Duration::from_millis(3_723_500)));
    }
}
