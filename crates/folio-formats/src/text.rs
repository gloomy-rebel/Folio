//! Plain-text books: the encoding is detected, blank lines start paragraphs and
//! lines such as "Chapter 1" start chapters. Project Gutenberg files give their
//! title, author and language, and their licence goes to the back of the book.

use std::collections::HashMap;
use std::path::Path;

use crate::{Error, Metadata};

/// A text split into chapters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text {
    /// Title from a Project Gutenberg header.
    pub title: Option<String>,
    /// Authors from a Project Gutenberg header.
    pub authors: Vec<String>,
    /// Language tag from a Project Gutenberg header.
    pub language: Option<String>,
    /// The chapters in order.
    pub chapters: Vec<Chapter>,
}

/// A chapter: an optional heading and its paragraphs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chapter {
    /// The heading, as written.
    pub heading: Option<String>,
    /// Paragraphs; a line break inside one is kept, as in verse.
    pub paragraphs: Vec<String>,
}

/// Most paragraphs in a chapter without headings, so that long texts are laid out
/// a part at a time.
const PART: usize = 300;

/// Reads and splits the text file at `path`.
pub fn read(path: &Path) -> Result<Text, Error> {
    Ok(parse(&decode(&std::fs::read(path)?)))
}

/// Title, authors and language for the library.
pub fn read_metadata(path: &Path) -> Result<Metadata, Error> {
    // The header is at the start: there is no need to split the whole text.
    let bytes = std::fs::read(path)?;
    let text = decode(&bytes);
    let head: String = text.lines().take(400).collect::<Vec<_>>().join("\n");
    let header = Header::read(&head);
    Ok(Metadata {
        title: header.title,
        authors: header.authors,
        language: header.language,
        ..Metadata::default()
    })
}

/// Decodes text in whatever encoding it was saved in.
pub fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, bom)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding
            .decode_without_bom_handling(&bytes[bom..])
            .0
            .into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    if let Some(encoding) = utf16_without_bom(bytes) {
        return encoding.decode_without_bom_handling(bytes).0.into_owned();
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    detector
        .guess(None, chardetng::Utf8Detection::Allow)
        .decode_without_bom_handling(bytes)
        .0
        .into_owned()
}

/// UTF-16 without a byte-order mark: Latin text has a zero in every other byte.
fn utf16_without_bom(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let sample = &bytes[..bytes.len().min(4096) & !1];
    if sample.len() < 8 {
        return None;
    }
    let pairs = sample.len() / 2;
    let zeros = |odd: usize| {
        sample
            .iter()
            .skip(odd)
            .step_by(2)
            .filter(|b| **b == 0)
            .count()
    };
    if zeros(1) * 10 > pairs * 9 && zeros(0) * 10 < pairs {
        Some(encoding_rs::UTF_16LE)
    } else if zeros(0) * 10 > pairs * 9 && zeros(1) * 10 < pairs {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// Splits a text into chapters and paragraphs.
pub fn parse(text: &str) -> Text {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let (body, licence) = gutenberg(&text);
    let header = licence
        .as_ref()
        .map(|(head, _)| Header::read(head))
        .unwrap_or_default();
    let mut chapters = chapters(&paragraphs(body));
    if let Some((head, tail)) = licence {
        let paragraphs: Vec<String> = paragraphs(head)
            .into_iter()
            .chain(paragraphs(tail))
            .collect();
        if !paragraphs.is_empty() {
            chapters.push(Chapter {
                heading: Some("Project Gutenberg License".into()),
                paragraphs,
            });
        }
    }
    Text {
        title: header.title,
        authors: header.authors,
        language: header.language,
        chapters,
    }
}

/// Separates a Project Gutenberg text from the header and licence around it.
fn gutenberg(text: &str) -> (&str, Option<(&str, &str)>) {
    let marker = |from: usize, word: &str| -> Option<(usize, usize)> {
        let mut at = from;
        for line in text[from..].split_inclusive('\n') {
            let upper = line.trim().to_ascii_uppercase();
            if upper.starts_with("***")
                && upper.contains(word)
                && upper.contains("PROJECT GUTENBERG")
            {
                return Some((at, at + line.len()));
            }
            at += line.len();
        }
        None
    };
    let Some((head_end, start)) = marker(0, "START OF") else {
        return (text, None);
    };
    let (end, tail_start) = marker(start, "END OF").unwrap_or((text.len(), text.len()));
    (
        &text[start..end],
        Some((&text[..head_end], &text[tail_start..])),
    )
}

/// What a Project Gutenberg header says.
#[derive(Debug, Default)]
struct Header {
    title: Option<String>,
    authors: Vec<String>,
    language: Option<String>,
}

impl Header {
    fn read(head: &str) -> Self {
        let mut fields: HashMap<&str, String> = HashMap::new();
        let mut last: Option<&str> = None;
        for line in head.lines() {
            if let Some((name, value)) = line.split_once(':')
                && let name @ ("Title" | "Author" | "Language") = name.trim()
            {
                fields.insert(name, value.trim().to_owned());
                last = Some(name);
            } else if let Some(name) = last
                && line.starts_with(char::is_whitespace)
                && !line.trim().is_empty()
            {
                // A long title goes on over indented lines.
                let value = fields.entry(name).or_default();
                value.push(' ');
                value.push_str(line.trim());
            } else {
                last = None;
            }
        }
        let authors = fields
            .get("Author")
            .map(|a| {
                a.split(" and ")
                    .flat_map(|a| a.split(';'))
                    .map(str::trim)
                    .filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("anonymous"))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            title: fields.remove("Title").filter(|t| !t.is_empty()),
            authors,
            language: fields.get("Language").and_then(|l| language_tag(l)),
        }
    }
}

fn language_tag(name: &str) -> Option<String> {
    let tag = match name.trim().to_ascii_lowercase().as_str() {
        "english" => "en",
        "french" => "fr",
        "german" => "de",
        "spanish" => "es",
        "italian" => "it",
        "portuguese" => "pt",
        "dutch" => "nl",
        "finnish" => "fi",
        "swedish" => "sv",
        "danish" => "da",
        "norwegian" => "no",
        "polish" => "pl",
        "russian" => "ru",
        "latin" => "la",
        "greek" => "el",
        "chinese" => "zh",
        "japanese" => "ja",
        _ => return None,
    };
    Some(tag.into())
}

/// Splits text into paragraphs: at blank lines or, in texts without them, at
/// indented lines. Wrapped lines are joined; short lines, as in verse, are kept.
fn paragraphs(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let width = wrap_width(&lines);
    let full = |line: &str| line.chars().count() * 10 >= width * 7;
    let blank = lines.iter().filter(|l| l.trim().is_empty()).count();
    let written = lines.len() - blank;
    // Texts that mark paragraphs only by indenting their first line.
    let by_indent = written > 40 && blank * 20 < written;

    let mut paragraphs = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut flush = |current: &mut Vec<&str>| {
        if current.is_empty() {
            return;
        }
        let mut paragraph = String::new();
        for (i, line) in current.iter().enumerate() {
            if i > 0 {
                paragraph.push(if full(current[i - 1]) { ' ' } else { '\n' });
            }
            paragraph.push_str(if i == 0 {
                line.trim()
            } else {
                line.trim_start()
            });
        }
        paragraphs.push(paragraph);
        current.clear();
    };
    for line in &lines {
        if line.trim().is_empty() {
            flush(&mut current);
            continue;
        }
        if by_indent
            && let Some(previous) = current.last()
            && (line.starts_with(char::is_whitespace) || !full(previous))
        {
            flush(&mut current);
        }
        current.push(line);
    }
    flush(&mut current);
    paragraphs
}

/// The length lines are wrapped at: that of the longer lines.
fn wrap_width(lines: &[&str]) -> usize {
    let mut lengths: Vec<usize> = lines
        .iter()
        .map(|l| l.chars().count())
        .filter(|n| *n > 0)
        .collect();
    if lengths.is_empty() {
        return 70;
    }
    lengths.sort_unstable();
    lengths[lengths.len() * 9 / 10].max(20)
}

/// Groups paragraphs into chapters at headings.
fn chapters(paragraphs: &[String]) -> Vec<Chapter> {
    // "CHAPTER I." with its title right below, without a blank line between.
    let titled: Vec<Option<String>> = paragraphs.iter().map(|p| titled_heading(p)).collect();
    let paragraphs: Vec<&String> = paragraphs
        .iter()
        .zip(&titled)
        .map(|(p, titled)| titled.as_ref().unwrap_or(p))
        .collect();
    let mut headings: Vec<bool> = paragraphs
        .iter()
        .zip(&titled)
        .map(|(p, titled)| titled.is_some() || is_heading(p))
        .collect();
    // A list of contents: headings right after each other are not chapters.
    for i in 0..headings.len() {
        if headings[i] && headings.get(i + 1).copied().unwrap_or(false) {
            headings[i] = false;
        }
    }
    // The same heading again: the last one starts the chapter, earlier ones were
    // in the contents.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (i, paragraph) in paragraphs.iter().enumerate() {
        if headings[i] {
            let key = paragraph.to_lowercase();
            if let Some(earlier) = seen.insert(key, i) {
                headings[earlier] = false;
            }
        }
    }

    let mut chapters = vec![Chapter::default()];
    let mut i = 0;
    while i < paragraphs.len() {
        let paragraph = paragraphs[i];
        if headings[i] {
            let mut heading = paragraph.clone();
            // "CHAPTER I." and its title on the next line.
            if titled[i].is_none()
                && let Some(title) = paragraphs.get(i + 1)
                && is_subtitle(title)
            {
                heading = format!("{heading} {title}");
                i += 1;
            }
            chapters.push(Chapter {
                heading: Some(heading),
                paragraphs: Vec::new(),
            });
        } else {
            let chapter = chapters.last_mut().expect("there is always a chapter");
            if chapter.paragraphs.len() >= PART && chapter.heading.is_none() {
                chapters.push(Chapter::default());
            }
            chapters
                .last_mut()
                .expect("there is always a chapter")
                .paragraphs
                .push(paragraph.clone());
        }
        i += 1;
    }
    chapters.retain(|c| c.heading.is_some() || !c.paragraphs.is_empty());
    // A long chapter is still laid out a part at a time.
    let mut split = Vec::with_capacity(chapters.len());
    for chapter in chapters {
        if chapter.paragraphs.len() <= PART * 2 {
            split.push(chapter);
            continue;
        }
        let mut parts = chapter.paragraphs.chunks(PART);
        split.push(Chapter {
            heading: chapter.heading,
            paragraphs: parts.next().unwrap_or_default().to_vec(),
        });
        split.extend(parts.map(|part| Chapter {
            heading: None,
            paragraphs: part.to_vec(),
        }));
    }
    split
}

const HEADING_WORDS: [&str; 12] = [
    "chapter", "book", "part", "volume", "section", "act", "canto", "letter", "stave", "prologue",
    "epilogue", "preface",
];

/// Whether a paragraph is a chapter heading.
fn is_heading(paragraph: &str) -> bool {
    if paragraph.contains('\n') || paragraph.chars().count() > 70 {
        return false;
    }
    let line = paragraph.trim();
    let words: Vec<&str> = line.split_whitespace().collect();
    let Some(first) = words.first() else {
        return false;
    };
    let first = first.trim_end_matches(['.', ':']).to_lowercase();
    if matches!(
        first.as_str(),
        "prologue" | "epilogue" | "preface" | "introduction" | "afterword" | "foreword"
    ) {
        return words.len() <= 6;
    }
    if HEADING_WORDS.contains(&first.as_str()) {
        // "Chapter 4", "Book IV", "Book the First".
        let number = match words.get(1) {
            Some(w) if w.eq_ignore_ascii_case("the") => words.get(2),
            other => other,
        };
        return number.is_some_and(|w| is_number(w.trim_end_matches(['.', ':', ','])));
    }
    // A Roman numeral on its own: "IV." or "XII".
    words.len() == 1 && is_roman(line.trim_end_matches('.')) && line.len() <= 8
}

fn is_number(word: &str) -> bool {
    const WORDS: [&str; 20] = [
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    const ORDINALS: [&str; 10] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth",
    ];
    let lower = word.to_lowercase();
    !word.is_empty()
        && (word.chars().all(|c| c.is_ascii_digit())
            || is_roman(word)
            || WORDS.iter().any(|w| lower.starts_with(w))
            || ORDINALS.contains(&lower.as_str()))
}

fn is_roman(word: &str) -> bool {
    !word.is_empty()
        && (word.chars().all(|c| "IVXLCDM".contains(c))
            || word.chars().all(|c| "ivxlcdm".contains(c)))
}

/// A heading of two or three lines, "CHAPTER I." and its title, as one line.
fn titled_heading(paragraph: &str) -> Option<String> {
    let mut lines = paragraph.lines();
    let first = lines.next().filter(|l| is_heading(l))?;
    let title: Vec<&str> = lines.map(str::trim).collect();
    (matches!(title.len(), 1 | 2) && title.iter().all(|l| is_subtitle(l)))
        .then(|| format!("{} {}", first.trim(), title.join(" ")))
}

/// A chapter's title on the line after its heading.
fn is_subtitle(paragraph: &str) -> bool {
    let line = paragraph.trim();
    !paragraph.contains('\n')
        && line.chars().count() <= 60
        && line.chars().next().is_some_and(char::is_uppercase)
        && !line.ends_with(['.', '!', '?', ',', ';', '"', '”'])
        && !is_heading(paragraph)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    #[test]
    fn titles_right_below_their_headings() {
        let text = parse(
            "CONTENTS\n\n CHAPTER I.   Morning\n CHAPTER II.  The Herons\n\n\
             CHAPTER I.\nMorning\n\nThe water was so still that I could count the stars.\n\n\
             CHAPTER II.\nThe Herons\n\nTwo herons live on the far bank of the pond.\n",
        );
        let headings: Vec<_> = text.chapters.iter().map(|c| c.heading.as_deref()).collect();
        assert_eq!(
            headings,
            [
                None,
                Some("CHAPTER I. Morning"),
                Some("CHAPTER II. The Herons")
            ]
        );
        assert_eq!(text.chapters[1].paragraphs.len(), 1);
    }

    #[test]
    fn encodings_are_detected() {
        assert_eq!(decode("Café".as_bytes()), "Café");
        assert_eq!(decode(b"\xEF\xBB\xBFCaf\xC3\xA9"), "Café");
        let utf16: Vec<u8> = "Caf\u{e9} au lait, s'il vous pla\u{ee}t"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&utf16), "Café au lait, s'il vous plaît");
        let mut bom = vec![0xFE, 0xFF];
        bom.extend("Été".encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode(&bom), "Été");
        // Windows-1252, as older Windows editors saved it.
        let latin = b"\x93Quoted\x94 \x96 na\xEFve caf\xE9s and cr\xE8me br\xFBl\xE9e for everyone";
        assert_eq!(
            decode(latin),
            "“Quoted” – naïve cafés and crème brûlée for everyone"
        );
    }

    #[test]
    fn wrapped_lines_join_and_verse_keeps_its_lines() {
        let text = "It was a bright cold day in April, and the clocks were striking\n\
                    thirteen. Winston Smith, his chin nuzzled into his breast in an\n\
                    effort to escape the vile wind, slipped quickly.\n\n\
                    Tyger Tyger, burning bright,\nIn the forests of the night;\n";
        let p = paragraphs(text);
        assert_eq!(p.len(), 2);
        assert!(p[0].starts_with(
            "It was a bright cold day in April, and the clocks were striking thirteen. Winston"
        ));
        assert_eq!(
            p[1],
            "Tyger Tyger, burning bright,\nIn the forests of the night;"
        );
    }

    #[test]
    fn indented_paragraphs_without_blank_lines() {
        let line = "a line of text that is wrapped at about the same width as the rest";
        let mut text = String::new();
        for i in 0..30 {
            let _ = writeln!(
                text,
                "    Paragraph {i} begins here and goes on for a while longer\n{line}\nand ends."
            );
        }
        assert_eq!(paragraphs(&text).len(), 30);
    }

    #[test]
    fn chapters_are_found_and_contents_lists_skipped() {
        let text = "CONTENTS\n\nCHAPTER I.\nCHAPTER II.\n\nCHAPTER I.\n\nDown the Rabbit-Hole\n\n\
                    Alice was beginning to get very tired.\n\nChapter 2: The Pool of Tears\n\n\
                    Curiouser and curiouser!\n\nXII.\n\nThe end.\n";
        let chapters = chapters(&paragraphs(text));
        let headings: Vec<_> = chapters.iter().map(|c| c.heading.as_deref()).collect();
        assert_eq!(
            headings,
            [
                None,
                Some("CHAPTER I. Down the Rabbit-Hole"),
                Some("Chapter 2: The Pool of Tears"),
                Some("XII.")
            ]
        );
        assert_eq!(
            chapters[1].paragraphs,
            ["Alice was beginning to get very tired."]
        );
        assert!(!is_heading("Chapter and verse were quoted at length."));
        assert!(is_heading("I"));
        assert!(!is_heading("Mild."));
        assert!(is_heading("BOOK THE FIRST"));
    }

    #[test]
    fn gutenberg_header_and_licence() {
        let text = "The Project Gutenberg eBook of Walden\n\nTitle: Walden, and On The Duty Of\n       Civil Disobedience\n\n\
                    Author: Henry David Thoreau\n\nLanguage: English\n\n\
                    *** START OF THE PROJECT GUTENBERG EBOOK WALDEN ***\n\nWALDEN\n\nEconomy\n\n\
                    When I wrote the following pages.\n\n\
                    *** END OF THE PROJECT GUTENBERG EBOOK WALDEN ***\n\nSection 1. General Terms of Use.\n";
        let text = parse(text);
        assert_eq!(
            text.title.as_deref(),
            Some("Walden, and On The Duty Of Civil Disobedience")
        );
        assert_eq!(text.authors, ["Henry David Thoreau"]);
        assert_eq!(text.language.as_deref(), Some("en"));
        assert_eq!(text.chapters[0].paragraphs[0], "WALDEN");
        let licence = text.chapters.last().unwrap();
        assert_eq!(
            licence.heading.as_deref(),
            Some("Project Gutenberg License")
        );
        assert!(
            licence
                .paragraphs
                .iter()
                .any(|p| p.starts_with("Section 1."))
        );
        assert!(
            !text.chapters[0]
                .paragraphs
                .iter()
                .any(|p| p.contains("***"))
        );
    }

    #[test]
    fn long_texts_are_split_into_parts() {
        let text = (0..1000).fold(String::new(), |mut text, i| {
            let _ = write!(text, "Paragraph {i}.\n\n");
            text
        });
        let chapters = parse(&text).chapters;
        assert!(chapters.len() >= 3);
        assert!(chapters.iter().all(|c| c.paragraphs.len() <= PART * 2));
        assert_eq!(
            chapters.iter().map(|c| c.paragraphs.len()).sum::<usize>(),
            1000
        );
    }
}
