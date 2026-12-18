//! Finding text: search inside a book, and finding a marked passage again.

use crate::book::{Book, Locator};
use crate::content::{Block, BlockKind};

/// A search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// Start of the matching text.
    pub start: Locator,
    /// End of the matching text.
    pub end: Locator,
    /// Text just before the match.
    pub before: String,
    /// The matching text.
    pub text: String,
    /// Text just after the match.
    pub after: String,
}

/// Characters of context before and after a match.
const BEFORE: usize = 32;
const AFTER: usize = 60;

/// Characters that are never seen: soft hyphens, word joiners, byte order marks.
fn invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{2060}' | '\u{feff}' | '\u{200b}')
}

/// Appends `c` as searching sees it: lower case, without accents, with plain
/// quotes, dashes and spaces.
fn fold(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(if c.is_ascii_whitespace() {
            ' '
        } else {
            c.to_ascii_lowercase()
        });
        return;
    }
    if invisible(c) || matches!(c, '\u{300}'..='\u{36f}') {
        return;
    }
    for c in c.to_lowercase() {
        out.push_str(match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
            'œ' => "oe",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ß' => "ss",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            'ﬁ' => "fi",
            'ﬂ' => "fl",
            '‘' | '’' | '‛' => "'",
            '“' | '”' | '„' => "\"",
            '‐'..='―' => "-",
            '…' => "...",
            c if c.is_whitespace() => " ",
            '\u{300}'..='\u{36f}' => "",
            c => {
                out.push(c);
                continue;
            }
        });
    }
}

/// The last `n` characters of `text`, from the start of a word.
fn tail(text: &str, n: usize) -> String {
    let Some((cut, _)) = text.char_indices().rev().nth(n) else {
        return text.trim_start().to_owned();
    };
    let rest = &text[cut..];
    let rest = rest.find(char::is_whitespace).map_or(rest, |i| &rest[i..]);
    format!("…{}", rest.trim_start())
}

/// The first `n` characters of `text`, to the end of a word.
fn head(text: &str, n: usize) -> String {
    let Some((cut, _)) = text.char_indices().nth(n) else {
        return text.trim_end().to_owned();
    };
    let rest = &text[..cut];
    let rest = rest.rfind(char::is_whitespace).map_or(rest, |i| &rest[..i]);
    format!("{}…", rest.trim_end())
}

impl Book {
    /// Up to `limit` places where `query` occurs, in reading order. Case, accents
    /// and the style of quotes, dashes and spaces do not matter.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Match> {
        let mut needle = String::new();
        for c in query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
        {
            fold(c, &mut needle);
        }
        let mut found = Vec::new();
        if needle.trim().is_empty() {
            return found;
        }
        // The folded text of a block, and the source position of each folded byte.
        let (mut folded, mut source) = (String::new(), Vec::new());
        for (chapter, content) in self.chapters.iter().enumerate() {
            for (index, block) in content.content.blocks.iter().enumerate() {
                if !matches!(block.kind, BlockKind::Text { .. }) {
                    continue;
                }
                let text = block.text();
                folded.clear();
                source.clear();
                for (at, c) in text.char_indices() {
                    fold(c, &mut folded);
                    source.resize(folded.len(), at);
                }
                source.push(text.len());
                for (hit, _) in folded.match_indices(&needle) {
                    let start = source[hit];
                    // The end of the last matching character, also where it folds
                    // to several.
                    let last = source[hit + needle.len() - 1];
                    let end = text[last..]
                        .chars()
                        .next()
                        .map_or(text.len(), |c| last + c.len_utf8());
                    let at = |offset| Locator {
                        chapter,
                        block: index,
                        offset,
                    };
                    found.push(Match {
                        start: at(start),
                        end: at(end),
                        before: tail(&text[..start], BEFORE).replace('\n', " "),
                        text: text[start..end].replace('\n', " "),
                        after: head(&text[end..], AFTER).replace('\n', " "),
                    });
                    if found.len() == limit {
                        return found;
                    }
                }
            }
        }
        found
    }

    /// The text from `start` to `end` without spaces and list markers: what stays
    /// the same about a passage even if a later Folio reads the book differently.
    pub fn anchor_text(&self, start: Locator, end: Locator) -> String {
        let mut out = String::new();
        let chapters = self.chapters.iter().enumerate().take(end.chapter + 1);
        for (chapter, content) in chapters.skip(start.chapter) {
            for (index, block) in content.content.blocks.iter().enumerate() {
                let at = |offset| Locator {
                    chapter,
                    block: index,
                    offset,
                };
                if at(usize::MAX) < start || at(0) >= end {
                    continue;
                }
                for (offset, c) in text_of(block).char_indices() {
                    if at(offset) >= start
                        && at(offset) < end
                        && !c.is_whitespace()
                        && !invisible(c)
                    {
                        out.push(c);
                    }
                }
            }
        }
        out
    }

    /// Finds a marked passage: where it was if its text is still there, or else
    /// the nearest place with the same text, in the same chapter first.
    pub fn find_anchor(
        &self,
        start: Locator,
        end: Locator,
        anchor: &str,
    ) -> Option<(Locator, Locator)> {
        if self.anchor_text(start, end) == anchor {
            let exists = self
                .chapters
                .get(start.chapter)
                .is_some_and(|c| start.block < c.content.blocks.len());
            return exists.then_some((start, end));
        }
        if anchor.is_empty() {
            return None;
        }
        let mut order: Vec<usize> = (0..self.chapters.len()).collect();
        order.sort_by_key(|c| c.abs_diff(start.chapter));
        order
            .into_iter()
            .find_map(|chapter| self.find_in_chapter(chapter, start, anchor))
    }

    fn find_in_chapter(
        &self,
        chapter: usize,
        near: Locator,
        anchor: &str,
    ) -> Option<(Locator, Locator)> {
        let mut compact = String::new();
        // Source position of each byte of `compact`.
        let mut source: Vec<(usize, usize)> = Vec::new();
        for (index, block) in self.chapters[chapter].content.blocks.iter().enumerate() {
            for (offset, c) in text_of(block).char_indices() {
                if !c.is_whitespace() && !invisible(c) {
                    compact.push(c);
                    source.resize(compact.len(), (index, offset));
                }
            }
        }
        let at = |(block, offset): (usize, usize)| Locator {
            chapter,
            block,
            offset,
        };
        let hit = compact
            .match_indices(anchor)
            .map(|(i, _)| i)
            .min_by_key(|i| {
                let (block, offset) = source[*i];
                (block.abs_diff(near.block), offset.abs_diff(near.offset))
            })?;
        let last = anchor.chars().next_back()?.len_utf8();
        let (block, offset) = source[hit + anchor.len() - last];
        Some((at(source[hit]), at((block, offset + last))))
    }

    /// The end of the passage of about `chars` characters that starts at `at`,
    /// staying in its block; for naming and finding bookmarks.
    pub fn passage_end(&self, at: Locator, chars: usize) -> Locator {
        let text = self
            .chapters
            .get(at.chapter)
            .and_then(|c| c.content.blocks.get(at.block))
            .map(text_of)
            .unwrap_or_default();
        let rest = text.get(at.offset..).unwrap_or_default();
        let len = rest.char_indices().nth(chars).map_or(rest.len(), |(i, _)| {
            rest[..i].rfind(char::is_whitespace).unwrap_or(i)
        });
        Locator {
            offset: at.offset + len,
            ..at
        }
    }
}

fn text_of(block: &Block) -> String {
    if matches!(block.kind, BlockKind::Text { .. }) {
        block.text()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Chapter;
    use crate::css::Stylesheet;
    use crate::{content, dom};

    fn book(chapters: &[&str]) -> Book {
        Book::from_chapters(
            chapters
                .iter()
                .map(|body| Chapter {
                    path: "c.xhtml".into(),
                    linear: true,
                    content: content::build(
                        &dom::parse(&format!("<html><body>{body}</body></html>")),
                        &Stylesheet::default(),
                        &|h| (h.to_owned(), None),
                    ),
                    heading: None,
                })
                .collect(),
        )
    }

    fn texts(book: &Book, query: &str) -> Vec<String> {
        book.search(query, 100)
            .into_iter()
            .map(|m| m.text)
            .collect()
    }

    fn at(chapter: usize, block: usize, offset: usize) -> Locator {
        Locator {
            chapter,
            block,
            offset,
        }
    }

    #[test]
    fn search_ignores_case_accents_and_typography() {
        let book = book(&[
            "<p>The Café was naïve.</p><p>Don’t — CAFÉ!</p>",
            "<p>Cafe&#769; and Stra&#223;e, co&#173;operate</p>",
        ]);
        assert_eq!(texts(&book, "cafe"), ["Café", "CAFÉ", "Cafe"]);
        assert_eq!(texts(&book, "CAFÉ").len(), 3);
        assert_eq!(texts(&book, "don't"), ["Don’t"]);
        assert_eq!(texts(&book, "strasse"), ["Straße"]);
        assert_eq!(texts(&book, "cooperate"), ["co\u{ad}operate"]);
        assert_eq!(texts(&book, "café   was"), ["Café was"]);
        assert!(texts(&book, "  ").is_empty());
        assert!(texts(&book, "tea").is_empty());
        let found = book.search("cafe", 2);
        assert_eq!(found.len(), 2, "stops at the limit");
        assert_eq!(found[0].start, at(0, 0, 4));
        assert_eq!(found[0].before, "The ");
        assert_eq!(found[0].after, " was naïve.");
    }

    #[test]
    fn context_is_cut_at_words() {
        let long = "word ".repeat(40);
        let book = book(&[&format!("<p>{long}needle {long}</p>")]);
        let found = &book.search("needle", 5)[0];
        assert!(found.before.starts_with("…word ") && found.before.ends_with("word "));
        assert!(found.after.starts_with(" word") && found.after.ends_with("word…"));
    }

    #[test]
    fn marked_passages_are_found_again() {
        let old = book(&[
            "<p>Intro.</p><p>One two three.</p><ul><li>First thing</li><li>Second thing</li></ul>",
        ]);
        let (start, end) = (at(0, 1, 4), at(0, 3, 6));
        let anchor = old.anchor_text(start, end);
        assert_eq!(anchor, "twothree.FirstthingSecond");
        assert_eq!(old.find_anchor(start, end, &anchor), Some((start, end)));

        // A book read differently: another block first, text split elsewhere.
        let new = book(&[
            "<p>New chapter.</p>",
            "<p>Intro.</p><p>Added.</p><p>One</p><p>two  three.</p><p>First thing</p><p>Second thing</p>",
        ]);
        let found = new.find_anchor(start, end, &anchor).unwrap();
        assert_eq!(found, (at(1, 3, 0), at(1, 5, 6)));
        assert_eq!(new.anchor_text(found.0, found.1), anchor);
        assert_eq!(new.find_anchor(start, end, "gone"), None);
        assert_eq!(new.find_anchor(at(9, 9, 9), at(9, 9, 9), ""), None);
    }

    #[test]
    fn repeated_text_is_found_where_it_was() {
        let book = book(&["<p>same</p><p>x</p><p>same</p><p>y</p><p>same</p>"]);
        // Its text moved by one block: the nearest copy wins.
        assert_eq!(
            book.find_anchor(at(0, 3, 0), at(0, 3, 4), "same"),
            Some((at(0, 2, 0), at(0, 2, 4)))
        );
        assert_eq!(
            book.find_anchor(at(0, 4, 0), at(0, 4, 4), "same"),
            Some((at(0, 4, 0), at(0, 4, 4)))
        );
    }

    #[test]
    fn passages_end_at_words() {
        let book = book(&["<p>Some words to name a bookmark.</p>"]);
        assert_eq!(book.passage_end(at(0, 0, 5), 12), at(0, 0, 13));
        assert_eq!(book.passage_end(at(0, 0, 5), 500), at(0, 0, 30));
        assert_eq!(book.passage_end(at(3, 0, 0), 10), at(3, 0, 0));
    }
}
