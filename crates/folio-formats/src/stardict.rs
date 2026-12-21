//! `StarDict` dictionaries: an `.ifo` file that names the dictionary, an `.idx` word
//! list (optionally gzipped), an optional `.syn` list of other forms, and the
//! definitions in a `.dict` file, plain or compressed with dictzip, whose pieces can
//! be read on their own.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::Error;

/// Most definitions shown for one word in one dictionary.
const PER_WORD: usize = 6;
/// Largest definition read, in bytes.
const MAX_DEFINITION: u32 = 1024 * 1024;

/// A definition found in a dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// The dictionary's name.
    pub dictionary: String,
    /// The word as the dictionary writes it.
    pub word: String,
    /// The definition as plain text, paragraphs separated by blank lines.
    pub text: String,
}

#[derive(Debug)]
struct Entry {
    key: String,
    word: String,
    offset: u64,
    size: u32,
}

/// Where definitions are read from.
#[derive(Debug)]
enum Data {
    Plain(PathBuf),
    /// A dictzip file: compressed pieces of `chunk` bytes each.
    Chunks {
        path: PathBuf,
        chunk: u64,
        /// Where every piece starts in the file, and one past the last.
        starts: Vec<u64>,
    },
    /// A gzip file without pieces, read whole.
    Memory(Vec<u8>),
}

/// An open `StarDict` dictionary.
#[derive(Debug)]
pub struct Dictionary {
    /// The name it gives itself.
    pub name: String,
    entries: Vec<Entry>,
    /// Other forms of words, sorted, and the entry each leads to.
    synonyms: Vec<(String, usize)>,
    types: Option<String>,
    data: Data,
}

impl Dictionary {
    /// Opens the dictionary whose `.ifo` file is at `ifo`.
    ///
    /// # Errors
    /// Fails if a file is missing or not a `StarDict` dictionary.
    pub fn open(ifo: &Path) -> Result<Self, Error> {
        let bad = |why: &str| Error::InvalidDictionary(why.to_owned());
        let ifo_text = std::fs::read_to_string(ifo)?;
        let first = ifo_text.lines().next().unwrap_or_default();
        if first.trim_start_matches('\u{feff}').trim() != "StarDict's dict ifo file" {
            return Err(bad("this is not a StarDict .ifo file"));
        }
        let field = |name: &str| {
            ifo_text
                .lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == name)
                .map(|(_, v)| v.trim().to_owned())
        };
        let name = field("bookname").unwrap_or_else(|| {
            ifo.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let wide = field("idxoffsetbits").as_deref() == Some("64");
        let types = field("sametypesequence").filter(|t| !t.is_empty());

        let base = ifo.with_extension("");
        let with = |ext: &str| PathBuf::from(format!("{}.{ext}", base.display()));
        let index = if with("idx").is_file() {
            std::fs::read(with("idx"))?
        } else if with("idx.gz").is_file() {
            gunzip(&std::fs::read(with("idx.gz"))?)?
        } else {
            return Err(bad("its word list (.idx) is missing"));
        };
        let mut entries =
            parse_index(&index, wide).ok_or_else(|| bad("its word list is damaged"))?;
        // Keep each word's position in the file: synonyms refer to it.
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by(|a, b| entries[*a].key.cmp(&entries[*b].key));
        let mut position = vec![0; entries.len()];
        for (new, old) in order.iter().enumerate() {
            position[*old] = new;
        }
        let mut sorted: Vec<Option<Entry>> = entries.drain(..).map(Some).collect();
        let entries: Vec<Entry> = order.iter().filter_map(|i| sorted[*i].take()).collect();

        let mut synonyms = Vec::new();
        if let Ok(bytes) = std::fs::read(with("syn")) {
            let mut rest = bytes.as_slice();
            while let Some(end) = rest.iter().position(|b| *b == 0) {
                let Some(index) = rest.get(end + 1..end + 5) else {
                    break;
                };
                let index = u32::from_be_bytes(index.try_into().unwrap_or_default()) as usize;
                if let Some(at) = position.get(index) {
                    synonyms.push((fold(&String::from_utf8_lossy(&rest[..end])), *at));
                }
                rest = &rest[end + 5..];
            }
            synonyms.sort();
        }

        let data = if with("dict").is_file() {
            Data::Plain(with("dict"))
        } else if with("dict.dz").is_file() {
            dictzip(&with("dict.dz"))?
        } else {
            return Err(bad("its definitions (.dict) are missing"));
        };
        Ok(Self {
            name,
            entries,
            synonyms,
            types,
            data,
        })
    }

    /// How many words it defines.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether it defines no words.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The definitions of exactly this word, ignoring case and accents.
    pub fn define(&self, word: &str) -> Vec<Definition> {
        let key = fold(word);
        let first = self.entries.partition_point(|e| e.key < key);
        let mut found: Vec<usize> = (first..self.entries.len())
            .take_while(|i| self.entries[*i].key == key)
            .collect();
        let first = self.synonyms.partition_point(|(k, _)| *k < key);
        found.extend(
            self.synonyms[first..]
                .iter()
                .take_while(|(k, _)| *k == key)
                .map(|(_, i)| *i),
        );
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .take(PER_WORD)
            .filter_map(|i| {
                let entry = &self.entries[i];
                let text = self.text(entry)?;
                Some(Definition {
                    dictionary: self.name.clone(),
                    word: entry.word.clone(),
                    text,
                })
            })
            .collect()
    }

    fn text(&self, entry: &Entry) -> Option<String> {
        if entry.size > MAX_DEFINITION {
            return None;
        }
        let bytes = self.data.read(entry.offset, entry.size).ok()?;
        let text = parts(&bytes, self.types.as_deref())
            .into_iter()
            .filter_map(|(kind, data)| readable(kind, &data))
            .collect::<Vec<_>>()
            .join("\n\n");
        let text = text.trim().to_owned();
        (!text.is_empty()).then_some(text)
    }
}

impl Data {
    fn read(&self, offset: u64, size: u32) -> std::io::Result<Vec<u8>> {
        let size = u64::from(size);
        match self {
            Data::Plain(path) => {
                let mut file = File::open(path)?;
                file.seek(SeekFrom::Start(offset))?;
                let mut bytes = Vec::new();
                file.take(size).read_to_end(&mut bytes)?;
                Ok(bytes)
            }
            Data::Memory(bytes) => {
                let start = usize::try_from(offset)
                    .unwrap_or(usize::MAX)
                    .min(bytes.len());
                let end = start
                    .saturating_add(usize::try_from(size).unwrap_or(0))
                    .min(bytes.len());
                Ok(bytes[start..end].to_vec())
            }
            Data::Chunks {
                path,
                chunk,
                starts,
            } => {
                let first = offset / chunk;
                let last = (offset + size).div_ceil(*chunk);
                let mut file = File::open(path)?;
                let mut out = Vec::new();
                for piece in first..last {
                    let piece = usize::try_from(piece).unwrap_or(usize::MAX);
                    let (Some(start), Some(end)) = (starts.get(piece), starts.get(piece + 1))
                    else {
                        break;
                    };
                    file.seek(SeekFrom::Start(*start))?;
                    let mut compressed = Vec::new();
                    (&mut file).take(end - start).read_to_end(&mut compressed)?;
                    out.extend(inflate(&compressed, *chunk)?);
                }
                let skip = usize::try_from(offset - first * chunk)
                    .unwrap_or(0)
                    .min(out.len());
                let end = skip
                    .saturating_add(usize::try_from(size).unwrap_or(0))
                    .min(out.len());
                Ok(out[skip..end].to_vec())
            }
        }
    }
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut out)?;
    Ok(out)
}

/// One piece of a dictzip file, compressed on its own.
fn inflate(compressed: &[u8], size: u64) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    let mut inflater = flate2::Decompress::new(false);
    inflater
        .decompress_vec(compressed, &mut out, flate2::FlushDecompress::Sync)
        .map_err(std::io::Error::other)?;
    Ok(out)
}

/// Reads a dictzip header: where its pieces are. Gzip files without one are read
/// whole.
fn dictzip(path: &Path) -> Result<Data, Error> {
    let bytes = std::fs::read(path)?;
    let pieces = (|| {
        if bytes.get(..3)? != [0x1f, 0x8b, 8] {
            return None;
        }
        let flags = *bytes.get(3)?;
        if flags & 4 == 0 {
            return None;
        }
        let u16_at = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
        let extra_len = usize::from(u16_at(10)?);
        let extra = bytes.get(12..12 + extra_len)?;
        let mut at = 12 + extra_len;
        // The file's name and comment, each ending in a zero byte.
        for flag in [8, 16] {
            if flags & flag != 0 {
                at += bytes.get(at..)?.iter().position(|b| *b == 0)? + 1;
            }
        }
        if flags & 2 != 0 {
            at += 2;
        }
        let mut field = extra;
        while field.len() >= 4 {
            let len = usize::from(u16::from_le_bytes([field[2], field[3]]));
            let body = field.get(4..4 + len)?;
            if field[..2] == *b"RA" && body.len() >= 6 {
                let chunk = u16::from_le_bytes([body[2], body[3]]);
                let count = usize::from(u16::from_le_bytes([body[4], body[5]]));
                let mut starts = Vec::with_capacity(count + 1);
                let mut start = at as u64;
                starts.push(start);
                for i in 0..count {
                    let size = u16::from_le_bytes([*body.get(6 + 2 * i)?, *body.get(7 + 2 * i)?]);
                    start += u64::from(size);
                    starts.push(start);
                }
                return Some((u64::from(chunk), starts));
            }
            field = &field[4 + len..];
        }
        None
    })();
    Ok(match pieces {
        Some((chunk, starts)) if chunk > 0 => Data::Chunks {
            path: path.to_owned(),
            chunk,
            starts,
        },
        _ => Data::Memory(gunzip(&bytes)?),
    })
}

fn parse_index(bytes: &[u8], wide: bool) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut rest = bytes;
    let numbers = if wide { 12 } else { 8 };
    while !rest.is_empty() {
        let end = rest.iter().position(|b| *b == 0)?;
        let word = String::from_utf8_lossy(&rest[..end]).into_owned();
        let tail = rest.get(end + 1..end + 1 + numbers)?;
        let (offset, size) = if wide {
            (
                u64::from_be_bytes(tail[..8].try_into().ok()?),
                u32::from_be_bytes(tail[8..].try_into().ok()?),
            )
        } else {
            (
                u64::from(u32::from_be_bytes(tail[..4].try_into().ok()?)),
                u32::from_be_bytes(tail[4..].try_into().ok()?),
            )
        };
        entries.push(Entry {
            key: fold(&word),
            word,
            offset,
            size,
        });
        rest = &rest[end + 1 + numbers..];
    }
    Some(entries)
}

/// The parts of a definition: each with its type letter.
fn parts(bytes: &[u8], types: Option<&str>) -> Vec<(char, Vec<u8>)> {
    let mut parts = Vec::new();
    let mut rest = bytes;
    let mut take = |kind: char, last: bool, rest: &mut &[u8]| {
        let data = if kind.is_ascii_uppercase() {
            let size = rest.get(..4).map_or(0, |s| {
                u32::from_be_bytes(s.try_into().unwrap_or_default()) as usize
            });
            let data = rest.get(4..4 + size).unwrap_or_default().to_vec();
            *rest = rest.get(4 + size..).unwrap_or_default();
            data
        } else if last {
            std::mem::take(rest).to_vec()
        } else {
            let end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
            let data = rest[..end].to_vec();
            *rest = rest.get(end + 1..).unwrap_or_default();
            data
        };
        parts.push((kind, data));
    };
    match types {
        Some(types) => {
            let count = types.chars().count();
            for (i, kind) in types.chars().enumerate() {
                take(kind, i + 1 == count, &mut rest);
            }
        }
        None => {
            while let Some((&kind, tail)) = rest.split_first() {
                rest = tail;
                take(char::from(kind), false, &mut rest);
            }
        }
    }
    parts
}

/// A part's text, without markup; `None` for pictures, sounds and the like.
fn readable(kind: char, data: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    let text = text.trim_end_matches('\0');
    match kind {
        'm' | 'l' | 'y' | 'k' | 'w' => Some(text.trim().to_owned()),
        't' => Some(format!("/{}/", text.trim())),
        'h' | 'g' | 'x' => Some(strip_markup(text)),
        _ => None,
    }
}

/// Plain text from HTML-like markup: tags dropped, line breaks and entities kept.
fn strip_markup(markup: &str) -> String {
    let mut out = String::with_capacity(markup.len());
    let mut rest = markup;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            rest = &rest[start..];
            break;
        };
        let tag = rest[start + 1..start + end]
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match tag.as_str() {
            "br" | "p" => out.push('\n'),
            "div" | "li" | "tr" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "dt" | "dd"
                if !out.ends_with('\n') =>
            {
                out.push('\n');
            }
            _ => {}
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let decoded = entities(&out);
    // Single line breaks, no runs of spaces, and at most one blank line.
    let mut text = String::new();
    let mut blank = 0;
    for line in decoded.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !text.is_empty() {
            text.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        text.push_str(&line);
    }
    text
}

fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        if let Some((c, end)) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// A word as it is looked up: lower case, without accents.
pub fn fold(word: &str) -> String {
    word.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ś' | 'š' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' => 'l',
            'ř' => 'r',
            'ť' => 't',
            '’' | '‘' => '\'',
            c => c,
        })
        .collect()
}

/// The forms to try for a word: itself, then without common English endings
/// (walked → walk, ponds → pond, running → run).
pub fn forms(word: &str) -> Vec<String> {
    let word = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '-');
    let lower = fold(word);
    let mut forms = vec![word.to_owned(), lower.clone()];
    let base = lower
        .strip_suffix("'s")
        .or_else(|| lower.strip_suffix("s'"))
        .unwrap_or(&lower)
        .to_owned();
    forms.push(base.clone());
    let w = base.as_str();
    let undouble = |stem: &str| {
        let mut chars = stem.chars().rev();
        match (chars.next(), chars.next()) {
            (Some(a), Some(b)) if a == b && !"aeiouls".contains(a) => {
                Some(stem[..stem.len() - a.len_utf8()].to_owned())
            }
            _ => None,
        }
    };
    let mut push = |form: String| {
        if form.chars().count() >= 2 {
            forms.push(form);
        }
    };
    if let Some(stem) = w.strip_suffix("ies").or_else(|| w.strip_suffix("ied")) {
        push(format!("{stem}y"));
    }
    if let Some(stem) = w.strip_suffix("es") {
        push(stem.to_owned());
    }
    if let Some(stem) = w.strip_suffix('s').filter(|s| !s.ends_with('s')) {
        push(stem.to_owned());
    }
    for ending in ["ing", "ed", "er", "est"] {
        if let Some(stem) = w.strip_suffix(ending) {
            push(stem.to_owned());
            push(format!("{stem}e"));
            if let Some(single) = undouble(stem) {
                push(single);
            }
        }
    }
    if let Some(stem) = w.strip_suffix('d').filter(|s| s.ends_with('e')) {
        push(stem.to_owned());
    }
    if let Some(stem) = w.strip_suffix("ily") {
        push(format!("{stem}y"));
    }
    if let Some(stem) = w.strip_suffix("ly") {
        push(stem.to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    forms.retain(|f| !f.is_empty() && seen.insert(fold(f)));
    forms
}

/// Looks a word up in dictionaries, in their order: the first form of it that any
/// of them defines, with what each says.
pub fn look_up(dictionaries: &[Dictionary], word: &str) -> Vec<Definition> {
    for form in forms(word) {
        let found: Vec<Definition> = dictionaries.iter().flat_map(|d| d.define(&form)).collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder};

    use super::*;

    /// How the test dictionary stores its definitions.
    #[derive(Clone, Copy)]
    pub(crate) enum Store {
        Plain,
        Gzip,
        Dictzip,
    }

    /// Writes a `StarDict` dictionary of `(word, definition)` pairs and returns its
    /// `.ifo` path. Definitions use type `m`, or `h` if they start with `<`.
    pub(crate) fn write(
        dir: &Path,
        name: &str,
        words: &[(&str, &str)],
        synonyms: &[(&str, u32)],
        store: Store,
    ) -> PathBuf {
        let mut dict = Vec::new();
        let mut index = Vec::new();
        for (word, definition) in words {
            let kind = if definition.starts_with('<') {
                b'h'
            } else {
                b'm'
            };
            let offset = u32::try_from(dict.len()).unwrap();
            dict.push(kind);
            dict.extend_from_slice(definition.as_bytes());
            dict.push(0);
            index.extend_from_slice(word.as_bytes());
            index.push(0);
            index.extend_from_slice(&offset.to_be_bytes());
            index.extend_from_slice(&(u32::try_from(definition.len()).unwrap() + 2).to_be_bytes());
        }
        let base = dir.join(name);
        let path = |ext: &str| PathBuf::from(format!("{}.{ext}", base.display()));
        std::fs::write(
            path("ifo"),
            format!(
                "StarDict's dict ifo file\nversion=2.4.2\nwordcount={}\nidxfilesize={}\nbookname={name}\n",
                words.len(),
                index.len()
            ),
        )
        .unwrap();
        std::fs::write(path("idx"), &index).unwrap();
        if !synonyms.is_empty() {
            let mut syn = Vec::new();
            for (word, at) in synonyms {
                syn.extend_from_slice(word.as_bytes());
                syn.push(0);
                syn.extend_from_slice(&at.to_be_bytes());
            }
            std::fs::write(path("syn"), syn).unwrap();
        }
        match store {
            Store::Plain => std::fs::write(path("dict"), &dict).unwrap(),
            Store::Gzip => {
                let mut gz = GzEncoder::new(Vec::new(), Compression::default());
                gz.write_all(&dict).unwrap();
                std::fs::write(path("dict.dz"), gz.finish().unwrap()).unwrap();
            }
            Store::Dictzip => std::fs::write(path("dict.dz"), dictzipped(&dict, 16)).unwrap(),
        }
        path("ifo")
    }

    /// A dictzip file with pieces of `chunk` bytes.
    fn dictzipped(data: &[u8], chunk: u16) -> Vec<u8> {
        let mut pieces = Vec::new();
        for part in data.chunks(usize::from(chunk)) {
            let mut deflate = DeflateEncoder::new(Vec::new(), Compression::default());
            deflate.write_all(part).unwrap();
            deflate.flush().unwrap();
            let mut bytes = deflate.finish().unwrap();
            // A piece must not end the stream, so the next one can follow.
            if bytes.len() > 2 && bytes.ends_with(&[3, 0]) {
                bytes.truncate(bytes.len() - 2);
            }
            pieces.push(bytes);
        }
        let mut extra = b"RA".to_vec();
        extra.extend_from_slice(&u16::try_from(6 + 2 * pieces.len()).unwrap().to_le_bytes());
        extra.extend_from_slice(&1u16.to_le_bytes());
        extra.extend_from_slice(&chunk.to_le_bytes());
        extra.extend_from_slice(&u16::try_from(pieces.len()).unwrap().to_le_bytes());
        for piece in &pieces {
            extra.extend_from_slice(&u16::try_from(piece.len()).unwrap().to_le_bytes());
        }
        let mut out = vec![0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 3];
        out.extend_from_slice(&u16::try_from(extra.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&extra);
        for piece in &pieces {
            out.extend_from_slice(piece);
        }
        out
    }

    const WORDS: [(&str, &str); 4] = [
        ("Walk", "To move on foot."),
        ("café", "<b>café</b><br/>A small restaurant &amp; bar."),
        ("pond", "A small body of still water."),
        ("run", "To move swiftly."),
    ];

    #[test]
    fn every_way_of_storing_definitions_reads() {
        for store in [Store::Plain, Store::Gzip, Store::Dictzip] {
            let dir = tempfile::tempdir().unwrap();
            let ifo = write(dir.path(), "Test", &WORDS, &[("ran", 3)], store);
            let dictionary = Dictionary::open(&ifo).unwrap();
            assert_eq!(dictionary.name, "Test");
            assert_eq!(dictionary.len(), 4);
            if matches!(store, Store::Dictzip) {
                assert!(
                    matches!(&dictionary.data, Data::Chunks { starts, .. } if starts.len() > 3)
                );
            }
            let found = dictionary.define("walk");
            assert_eq!(found[0].word, "Walk");
            assert_eq!(found[0].text, "To move on foot.");
            assert_eq!(
                dictionary.define("CAFE")[0].text,
                "café\nA small restaurant & bar."
            );
            assert_eq!(
                dictionary.define("ran")[0].word,
                "run",
                "synonyms lead to words"
            );
            assert!(dictionary.define("fly").is_empty());
        }
    }

    #[test]
    fn word_forms_are_tried() {
        let dir = tempfile::tempdir().unwrap();
        let ifo = write(dir.path(), "Test", &WORDS, &[], Store::Plain);
        let dictionaries = [Dictionary::open(&ifo).unwrap()];
        for (asked, found) in [
            ("walked", "Walk"),
            ("Walking,", "Walk"),
            ("ponds", "pond"),
            ("pond’s", "pond"),
            ("running", "run"),
            ("“Café”", "café"),
        ] {
            let definitions = look_up(&dictionaries, asked);
            assert_eq!(
                definitions.first().map(|d| d.word.as_str()),
                Some(found),
                "{asked}"
            );
        }
        assert!(look_up(&dictionaries, "zebra").is_empty());
        assert!(forms("studies").contains(&"study".to_owned()));
        assert!(forms("hoped").contains(&"hope".to_owned()));
    }

    #[test]
    fn broken_dictionaries_say_why() {
        let dir = tempfile::tempdir().unwrap();
        let ifo = dir.path().join("x.ifo");
        std::fs::write(&ifo, "something else").unwrap();
        assert!(matches!(
            Dictionary::open(&ifo),
            Err(Error::InvalidDictionary(_))
        ));
        let ifo = write(dir.path(), "Gone", &WORDS, &[], Store::Plain);
        std::fs::remove_file(dir.path().join("Gone.dict")).unwrap();
        assert!(matches!(
            Dictionary::open(&ifo),
            Err(Error::InvalidDictionary(_))
        ));
    }

    #[test]
    fn markup_becomes_text() {
        assert_eq!(
            strip_markup("<p>One&nbsp;&#8212;  two</p><p>Three &#x2014; &bogus; &amp</p>"),
            "One — two\n\nThree — &bogus; &amp"
        );
        assert_eq!(
            strip_markup("a<br>b<br/><br/>c<ul><li>d</li><li>e</li></ul>"),
            "a\nb\n\nc\nd\ne"
        );
        assert_eq!(
            parts(b"mabc\0tdef\0", None),
            [('m', b"abc".to_vec()), ('t', b"def".to_vec())]
        );
        assert_eq!(
            parts(b"abc\0def", Some("mt")),
            [('m', b"abc".to_vec()), ('t', b"def".to_vec())]
        );
    }
}
