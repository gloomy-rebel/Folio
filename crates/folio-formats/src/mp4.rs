//! Chapters of M4B and M4A files.
//!
//! They come in two kinds: a list by Nero in the file's header, with at most 255
//! chapters, and the one by `QuickTime`, a text track the sound's track refers to.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use crate::audio::Chapter;

/// Larger headers are not real: 20 hours of sound need about 10 MB.
const LARGEST_HEADER: u64 = 256 * 1024 * 1024;
/// More chapters than any book has.
const MOST_CHAPTERS: usize = 20_000;

/// Reads the chapters of an MP4 file; none if it has none.
pub fn chapters(path: &Path) -> io::Result<Vec<Chapter>> {
    let mut file = BufReader::new(File::open(path)?);
    let Some(header) = header(&mut file)? else {
        return Ok(Vec::new());
    };
    let found = quicktime(&header, &mut file).unwrap_or_default();
    if !found.is_empty() {
        return Ok(found);
    }
    Ok(nero(&header).unwrap_or_default())
}

/// The contents of the `moov` box.
fn header(file: &mut (impl Read + Seek)) -> io::Result<Option<Vec<u8>>> {
    loop {
        let mut start = [0; 8];
        if let Err(e) = file.read_exact(&mut start) {
            return if e.kind() == io::ErrorKind::UnexpectedEof {
                Ok(None)
            } else {
                Err(e)
            };
        }
        let mut size = u64::from(u32::from_be_bytes([start[0], start[1], start[2], start[3]]));
        let mut read = 8;
        if size == 1 {
            let mut long = [0; 8];
            file.read_exact(&mut long)?;
            size = u64::from_be_bytes(long);
            read = 16;
        }
        // 0 means up to the end of the file.
        let rest = if size == 0 {
            u64::MAX
        } else {
            match size.checked_sub(read) {
                Some(rest) => rest,
                None => return Ok(None),
            }
        };
        if &start[4..] == b"moov" {
            let mut header = Vec::new();
            file.take(rest.min(LARGEST_HEADER))
                .read_to_end(&mut header)?;
            return Ok(Some(header));
        }
        let Ok(rest) = i64::try_from(rest) else {
            return Ok(None);
        };
        file.seek(SeekFrom::Current(rest))?;
    }
}

/// The boxes directly inside `data`.
fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = number(data, 0, 4)?;
        let name = data.get(4..8)?;
        let (start, size) = match size {
            0 => (8, data.len()),
            1 => (16, usize::try_from(number(data, 8, 8)?).ok()?),
            size => (8, usize::try_from(size).ok()?),
        };
        let contents = data.get(start..size)?;
        data = &data[size..];
        Some((name, contents))
    })
}

/// The box at a path of names.
fn find<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, name| {
        boxes(data)
            .find(|(found, _)| found == *name)
            .map(|(_, contents)| contents)
    })
}

/// A big-endian number of `length` bytes.
fn number(data: &[u8], at: usize, length: usize) -> Option<u64> {
    let bytes = data.get(at..at.checked_add(length)?)?;
    Some(bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
}

/// `number` as a position or count.
fn count(data: &[u8], at: usize) -> Option<usize> {
    number(data, at, 4).and_then(|n| usize::try_from(n).ok())
}

fn nero(header: &[u8]) -> Option<Vec<Chapter>> {
    let list = find(header, &[b"udta", b"chpl"])?;
    let mut at = if list.first()? == &0 { 4 } else { 8 };
    let chapters = number(list, at, 1)?;
    at += 1;
    let mut found = Vec::new();
    for _ in 0..chapters {
        let (Some(start), Some(length)) = (number(list, at, 8), number(list, at + 8, 1)) else {
            break;
        };
        let end = at + 9 + usize::try_from(length).ok()?;
        let Some(title) = list.get(at + 9..end) else {
            break;
        };
        found.push(Chapter {
            title: String::from_utf8_lossy(title).trim().to_owned(),
            // In tenths of a microsecond.
            start: Duration::from_micros(start / 10),
        });
        at = end;
    }
    Some(found)
}

fn quicktime(header: &[u8], file: &mut (impl Read + Seek)) -> Option<Vec<Chapter>> {
    let tracks = || {
        boxes(header)
            .filter(|(name, _)| name == b"trak")
            .map(|(_, track)| track)
    };
    let wanted = tracks().find_map(|t| number(find(t, &[b"tref", b"chap"])?, 0, 4))?;
    let track = tracks().find(|track| {
        find(track, &[b"tkhd"]).is_some_and(|t| {
            let at = if t.first() == Some(&1) { 20 } else { 12 };
            number(t, at, 4) == Some(wanted)
        })
    })?;
    let media = find(track, &[b"mdhd"]).or_else(|| find(track, &[b"mdia", b"mdhd"]))?;
    let scale = number(media, if media.first()? == &1 { 20 } else { 12 }, 4).filter(|s| *s > 0)?;
    let table = find(track, &[b"mdia", b"minf", b"stbl"])?;

    let starts = starts(find(table, &[b"stts"])?)?;
    let places = places(table)?;
    let mut found = Vec::new();
    for (start, (at, size)) in starts.into_iter().zip(places) {
        let mut sample = vec![0; size.min(2048)];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut sample).ok()?;
        let seconds = Duration::from_secs(start / scale);
        let rest = Duration::from_nanos((start % scale) * 1_000_000_000 / scale);
        found.push(Chapter {
            title: text(&sample),
            start: seconds + rest,
        });
    }
    Some(found)
}

/// When each sample starts, in the track's own time units.
fn starts(table: &[u8]) -> Option<Vec<u64>> {
    let mut now = 0_u64;
    let mut starts = Vec::new();
    for entry in table
        .get(8..)?
        .as_chunks::<8>()
        .0
        .iter()
        .take(count(table, 4)?)
    {
        let (samples, length) = (count(entry, 0)?, number(entry, 4, 4)?);
        for _ in 0..samples.min(MOST_CHAPTERS - starts.len()) {
            starts.push(now);
            now = now.saturating_add(length);
        }
    }
    Some(starts)
}

/// Where each sample is in the file, and its size.
fn places(table: &[u8]) -> Option<Vec<(u64, usize)>> {
    let sizes = find(table, &[b"stsz"])?;
    let (same, samples) = (count(sizes, 4)?, count(sizes, 8)?.min(MOST_CHAPTERS));
    let size = |i: usize| {
        if same > 0 {
            Some(same)
        } else {
            count(sizes, 12 + i * 4)
        }
    };
    let (chunks, width) = match find(table, &[b"stco"]) {
        Some(chunks) => (chunks, 4),
        None => (find(table, &[b"co64"])?, 8),
    };
    let runs = find(table, &[b"stsc"])?;
    let run = |i: usize| Some((count(runs, 8 + i * 12)?, count(runs, 12 + i * 12)?));
    let last_run = count(runs, 4)?;

    let mut places = Vec::new();
    let mut current = 0;
    for chunk in 0..count(chunks, 4)? {
        // Each run says how many samples every chunk has from a chunk number on.
        while current + 1 < last_run && run(current + 1)?.0 <= chunk + 1 {
            current += 1;
        }
        let mut at = number(chunks, 8 + chunk * width, width)?;
        for _ in 0..run(current)?.1 {
            if places.len() == samples {
                return Some(places);
            }
            let size = size(places.len())?;
            places.push((at, size));
            at += u64::try_from(size).ok()?;
        }
    }
    Some(places)
}

/// A text sample: its length, then UTF-8, or UTF-16 with a byte order mark.
fn text(sample: &[u8]) -> String {
    let length = number(sample, 0, 2)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let bytes = sample.get(2..).unwrap_or_default();
    let bytes = &bytes[..length.min(bytes.len())];
    let wide = |from: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| from(*b))
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    };
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(name: [u8; 4], contents: &[u8]) -> Vec<u8> {
        let size = u32::try_from(contents.len() + 8).unwrap();
        [&size.to_be_bytes(), &name[..], contents].concat()
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    fn read(bytes: &[u8]) -> Vec<(String, f64)> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.m4b");
        std::fs::write(&path, bytes).unwrap();
        chapters(&path)
            .unwrap()
            .into_iter()
            .map(|c| (c.title, c.start.as_secs_f64()))
            .collect()
    }

    fn nero_list() -> Vec<u8> {
        let mut list = vec![1, 0, 0, 0, 0, 0, 0, 0, 2];
        for (start, title) in [(0_u64, "Anfang"), (905_000_000, "Kapitel Zwölf")] {
            list.extend(start.to_be_bytes());
            list.push(u8::try_from(title.len()).unwrap());
            list.extend(title.as_bytes());
        }
        atom(*b"udta", &atom(*b"chpl", &list))
    }

    /// A file with a text track of three chapters in two chunks.
    fn with_text_track() -> Vec<u8> {
        let samples: [&[u8]; 3] = [
            b"\x00\x03One",
            b"\x00\x06\xFE\xFF\x00T\x00w",
            b"\x00\x05Three",
        ];
        let sound = atom(*b"mdat", &samples.concat());
        let start = 8;
        let second_chunk = start + u32::try_from(samples[0].len() + samples[1].len()).unwrap();
        let table = [
            atom(*b"stts", &words(&[0, 2, 1, 90_500, 2, 1000])),
            atom(*b"stsz", &words(&[0, 0, 3, 5, 8, 7])),
            atom(*b"stsc", &words(&[0, 2, 1, 2, 1, 2, 1, 1])),
            atom(*b"stco", &words(&[0, 2, start, second_chunk])),
        ]
        .concat();
        let text = [
            atom(*b"tkhd", &words(&[0, 0, 0, 7, 0])),
            atom(
                *b"mdia",
                &[
                    atom(*b"mdhd", &words(&[0, 0, 0, 1000, 92_500, 0])),
                    atom(*b"minf", &atom(*b"stbl", &table)),
                ]
                .concat(),
            ),
        ]
        .concat();
        let audio = [
            atom(*b"tkhd", &words(&[0, 0, 0, 1, 0])),
            atom(*b"tref", &atom(*b"chap", &words(&[7]))),
        ]
        .concat();
        let header = [atom(*b"trak", &audio), atom(*b"trak", &text), nero_list()].concat();
        [sound, atom(*b"moov", &header)].concat()
    }

    #[test]
    fn reads_nero_chapters() {
        let file = [atom(*b"ftyp", b"M4B "), atom(*b"moov", &nero_list())].concat();
        assert_eq!(
            read(&file),
            [("Anfang".into(), 0.0), ("Kapitel Zwölf".into(), 90.5)]
        );
    }

    #[test]
    fn prefers_the_chapter_track() {
        assert_eq!(
            read(&with_text_track()),
            [
                ("One".into(), 0.0),
                ("Tw".into(), 90.5),
                ("Three".into(), 91.5)
            ]
        );
    }

    #[test]
    fn damaged_files_have_no_chapters() {
        let whole = with_text_track();
        for length in 0..whole.len() {
            read(&whole[..length]);
        }
        // Every byte broken once, also the sizes and counts.
        for i in 0..whole.len() {
            let mut broken = whole.clone();
            broken[i] = 0xFF;
            read(&broken);
        }
        assert!(read(b"not an MP4 file at all").is_empty());
    }
}
