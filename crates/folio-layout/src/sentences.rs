//! Sentences of a book, for reading it aloud.

use std::ops::Range;

use crate::book::{Book, Locator};
use crate::content::BlockKind;

/// Longer sentences are cut at a comma or semicolon, so highlights stay useful.
const LONG: usize = 420;

/// Words that end in a period without ending a sentence.
const ABBREVIATIONS: [&str; 34] = [
    "mr", "mrs", "ms", "dr", "prof", "st", "sr", "jr", "rev", "hon", "gen", "col", "capt", "lt",
    "sgt", "messrs", "mme", "mlle", "vs", "etc", "e.g", "i.e", "cf", "no", "vol", "pp", "fig",
    "ed", "al", "viz", "ca", "approx", "esq", "mt",
];

/// Whether `c` may follow the end of a sentence and still belongs to it.
fn closes(c: char) -> bool {
    matches!(c, '"' | '\'' | '”' | '’' | '»' | ')' | ']' | '」' | '』')
}

/// Whether the period after `before` marks a shortened word: "Dr.", "J.".
fn is_abbreviation(before: &str, next: Option<char>) -> bool {
    let word = before
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '“' | '"' | '—'))
        .next()
        .unwrap_or_default();
    let lower = word.to_lowercase();
    // "No." is mostly an answer; it is a number only before one.
    if lower == "no" {
        return next.is_some_and(|c| c.is_ascii_digit());
    }
    if ABBREVIATIONS.contains(&lower.as_str()) {
        // "etc." and the like may well end a sentence.
        return !(matches!(lower.as_str(), "etc" | "al" | "esq" | "jr" | "sr")
            && next.is_some_and(char::is_uppercase));
    }
    // An initial, except the word "I".
    let mut letters = word.chars();
    matches!((letters.next(), letters.next()), (Some(c), None) if c.is_uppercase() && c != 'I')
}

/// The sentences in `text`, without the space around them. Pieces without any
/// letter or number, such as "* * *", are left out.
pub fn split(text: &str) -> Vec<Range<usize>> {
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let wide = matches!(c, '。' | '！' | '？');
        if !(wide || matches!(c, '.' | '!' | '?' | '…')) {
            // A blank line ends anything.
            if c == '\n' && chars.peek().is_some_and(|(_, c)| *c == '\n') {
                push(text, start..at, &mut sentences);
                start = at;
            }
            continue;
        }
        let mut end = at + c.len_utf8();
        while let Some((i, c)) = chars
            .next_if(|(_, c)| closes(*c) || matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？'))
        {
            end = i + c.len_utf8();
        }
        let rest = &text[end..];
        if !rest.is_empty() && !wide && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let next = rest.trim_start().chars().next();
        // “Stop!” he said: the sentence goes on.
        if next.is_some_and(char::is_lowercase) {
            continue;
        }
        if c == '.' && end == at + 1 && is_abbreviation(&text[start..at], next) {
            continue;
        }
        push(text, start..end, &mut sentences);
        start = end;
    }
    push(text, start..text.len(), &mut sentences);
    sentences
}

fn push(text: &str, range: Range<usize>, sentences: &mut Vec<Range<usize>>) {
    let piece = &text[range.clone()];
    let start = range.start + piece.len() - piece.trim_start().len();
    let end = range.start + piece.trim_end().len();
    if start >= end || !text[start..end].contains(char::is_alphanumeric) {
        return;
    }
    let mut start = start;
    while end - start > LONG {
        // The last pause within reach.
        let window = &text[start..];
        let limit = window
            .char_indices()
            .map(|(i, _)| i)
            .take_while(|i| *i <= LONG)
            .last()
            .unwrap_or(0);
        let window = &window[..limit];
        let cut = window
            .rfind([';', ':', ',', '—'])
            .filter(|i| *i > LONG / 4)
            .or_else(|| window.rfind(char::is_whitespace));
        let Some(cut) = cut.filter(|c| *c > 0) else {
            break;
        };
        let cut = start + cut + text[start + cut..].chars().next().map_or(1, char::len_utf8);
        sentences.push(start..start + text[start..cut].trim_end().len());
        start = cut + text[cut..].len() - text[cut..].trim_start().len();
    }
    if start < end {
        sentences.push(start..end);
    }
}

/// A sentence as it is spoken: on one line, words divided at line ends joined.
pub fn spoken(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // Invisible hyphenation and joining hints.
            '\u{ad}' | '\u{2060}' | '\u{feff}' | '\u{200b}' => {}
            '-' | '\u{2010}'
                if chars.peek() == Some(&'\n')
                    && out.chars().next_back().is_some_and(char::is_alphabetic) =>
            {
                chars.next();
            }
            c if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}

impl Book {
    /// The sentences of a block, if it is text.
    fn sentences(&self, chapter: usize, block: usize) -> Vec<(Locator, Locator)> {
        let Some(content) = self
            .chapters
            .get(chapter)
            .and_then(|c| c.content.blocks.get(block))
        else {
            return Vec::new();
        };
        if !matches!(content.kind, BlockKind::Text { .. }) {
            return Vec::new();
        }
        let at = |offset| Locator {
            chapter,
            block,
            offset,
        };
        split(&content.text())
            .into_iter()
            .map(|r| (at(r.start), at(r.end)))
            .collect()
    }

    /// The first sentence that starts at `from` or after it.
    pub fn sentence_after(&self, from: Locator) -> Option<(Locator, Locator)> {
        for chapter in from.chapter..self.chapters.len() {
            let first = if chapter == from.chapter {
                from.block
            } else {
                0
            };
            for block in first..self.chapters[chapter].content.blocks.len() {
                let found = self
                    .sentences(chapter, block)
                    .into_iter()
                    .find(|(start, _)| *start >= from);
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }

    /// The last sentence that starts before `from`.
    pub fn sentence_before(&self, from: Locator) -> Option<(Locator, Locator)> {
        for chapter in (0..=from.chapter.min(self.chapters.len().checked_sub(1)?)).rev() {
            let blocks = self.chapters[chapter].content.blocks.len();
            let end = if chapter == from.chapter {
                blocks.min(from.block + 1)
            } else {
                blocks
            };
            for block in (0..end).rev() {
                let found = self
                    .sentences(chapter, block)
                    .into_iter()
                    .rfind(|(start, _)| *start < from);
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }

    /// The sentence at a position, or the next one.
    pub fn sentence_at(&self, at: Locator) -> Option<(Locator, Locator)> {
        self.sentences(at.chapter, at.block)
            .into_iter()
            .find(|(_, end)| *end > at)
            .or_else(|| self.sentence_after(at))
    }

    /// The words of a sentence, ready to be spoken.
    pub fn sentence_text(&self, (start, end): (Locator, Locator)) -> String {
        self.chapters
            .get(start.chapter)
            .and_then(|c| c.content.blocks.get(start.block))
            .map(|b| spoken(b.text().get(start.offset..end.offset).unwrap_or_default()))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(text: &str) -> Vec<&str> {
        split(text).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn sentences_end_where_they_should() {
        assert_eq!(
            pieces("I walked home. The lantern was lit!  Was it?"),
            ["I walked home.", "The lantern was lit!", "Was it?"]
        );
        assert_eq!(
            pieces("Mr. Reed met Dr. J. Heron at 3.30 p.m. on Monday. They spoke."),
            [
                "Mr. Reed met Dr. J. Heron at 3.30 p.m. on Monday.",
                "They spoke."
            ]
        );
        assert_eq!(
            pieces("“Stop!” he said. “Who goes there?” Nobody. No. 5 was empty."),
            [
                "“Stop!” he said.",
                "“Who goes there?”",
                "Nobody.",
                "No. 5 was empty."
            ]
        );
        assert_eq!(pieces("So did I. We left."), ["So did I.", "We left."]);
        assert_eq!(
            pieces("Wait... what? Yes…"),
            ["Wait... what?", "Yes…"],
            "dots before a lower-case word go on"
        );
        assert_eq!(pieces("一。二！"), ["一。", "二！"]);
        assert_eq!(pieces("A title\n\nThen text"), ["A title", "Then text"]);
        assert!(pieces("  * * *  ").is_empty() && pieces("").is_empty());
    }

    #[test]
    fn endless_sentences_are_cut_at_pauses() {
        let text = "one two three four five, ".repeat(60);
        let found = pieces(&text);
        assert!(found.len() > 3);
        assert!(
            found
                .iter()
                .all(|p| p.len() <= LONG + 1 && p.ends_with(','))
        );
        // Nothing to cut at still ends.
        assert_eq!(pieces(&"é".repeat(900)).len(), 1);
    }

    #[test]
    fn spoken_text_is_one_line() {
        assert_eq!(
            spoken("The exam-\nple of a well-known\nco\u{ad}op  is"),
            "The example of a well-known coop is"
        );
    }

    #[test]
    fn a_book_is_walked_both_ways() {
        let mut book = Book::paged("T".into(), 4, Vec::new());
        book.set_page_text(0, "One. Two.".into());
        // Page 1 is a picture.
        book.set_page_text(2, "Three.\nFour.".into());
        let mut read = Vec::new();
        let mut at = Locator::default();
        while let Some(sentence) = book.sentence_after(at) {
            read.push(book.sentence_text(sentence));
            at = sentence.1;
        }
        assert_eq!(read, ["One.", "Two.", "Three.", "Four."]);
        let mut back = Vec::new();
        while let Some(sentence) = book.sentence_before(at) {
            back.push(book.sentence_text(sentence));
            at = sentence.0;
        }
        assert_eq!(back, ["Four.", "Three.", "Two.", "One."]);
        let inside = Locator {
            offset: 6,
            ..Locator::default()
        };
        let found = book.sentence_at(inside).unwrap();
        assert_eq!(book.sentence_text(found), "Two.");
    }
}
