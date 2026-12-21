//! Look Up: what the added dictionaries say about the selected word, in a popover
//! next to it, with a way to search the web instead.

use std::sync::Arc;

use folio_aqua::controls::push_button;
use folio_aqua::theme::{tokens, ui_font, ui_font_weight};
use folio_aqua::tokens::text_size;
use folio_formats::stardict::Definition;
use iced::widget::{column, row, scrollable, space, text};
use iced::{Element, Length, Point, Theme, font};

use super::{Message, Outcome, Reader};

/// Width of the popover.
pub(super) const WIDTH: f32 = 380.0;
/// Its height, at most.
pub(super) const HEIGHT: f32 = 340.0;
/// Longest text looked up, in words.
const MOST_WORDS: usize = 5;

/// What the dictionaries said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Definitions, in the order of the dictionaries.
    pub definitions: Vec<Definition>,
    /// How many dictionaries were asked.
    pub dictionaries: usize,
}

/// An open popover.
#[derive(Debug)]
pub(super) struct LookUp {
    /// Where the pointer was.
    pub(super) at: Point,
    /// What is looked up.
    pub(super) asked: String,
    /// The answer, once it is known.
    pub(super) found: Option<Arc<Found>>,
}

/// The text to look up in a selection: a word or a few, without the punctuation
/// around them.
pub(super) fn wanted(selected: &str) -> Option<String> {
    let words: Vec<&str> = selected.split_whitespace().take(MOST_WORDS).collect();
    let text = words.join(" ");
    let text = text.trim_matches(|c: char| !c.is_alphanumeric());
    (!text.is_empty()).then(|| text.to_owned())
}

/// A web search for the meaning of `asked`.
pub(super) fn web_search(asked: &str) -> String {
    let mut query = String::from("define ");
    query.push_str(asked);
    let encoded: String = query
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            b' ' => "+".to_owned(),
            b => format!("%{b:02X}"),
        })
        .collect();
    format!("https://duckduckgo.com/?q={encoded}")
}

impl Reader {
    /// Looks up the selection, or the marked text the bar is about.
    pub(super) fn start_look_up(&mut self, outcome: &mut Outcome) {
        let at = self.notes.bar.map_or(
            Point::new(self.size.width / 2.0, self.size.height / 3.0),
            |bar| bar.at,
        );
        let Some(asked) = self.text_to_copy().as_deref().and_then(wanted) else {
            return;
        };
        self.notes.bar = None;
        outcome.look_up = Some(asked.clone());
        self.look_up = Some(LookUp {
            at,
            asked,
            found: None,
        });
    }

    pub(super) fn looked_up(&mut self, asked: &str, found: Arc<Found>) {
        if let Some(look_up) = &mut self.look_up
            && look_up.asked == asked
        {
            look_up.found = Some(found);
        }
    }

    /// The popover, at most `room` tall, with its width.
    #[allow(clippy::unused_self)] // beside the other layers of the reader
    pub(super) fn look_up_view<'a>(
        &'a self,
        look_up: &'a LookUp,
        room: f32,
    ) -> (f32, Element<'a, Message>) {
        let secondary = |theme: &Theme| text::Style {
            color: Some(tokens(theme).secondary_label),
        };
        let heading = look_up
            .found
            .as_ref()
            .and_then(|f| f.definitions.first())
            .map_or(look_up.asked.as_str(), |d| d.word.as_str());
        let body: Element<'a, Message> = match &look_up.found {
            None => text("Looking up…")
                .size(text_size::BODY)
                .font(ui_font())
                .style(secondary)
                .into(),
            Some(found) if found.definitions.is_empty() => {
                let message = if found.dictionaries == 0 {
                    "Add a dictionary in Settings to see definitions here. Folio uses free \
                     StarDict dictionaries and never looks words up online by itself."
                } else {
                    "No definition found."
                };
                text(message)
                    .size(text_size::BODY)
                    .font(ui_font())
                    .style(secondary)
                    .into()
            }
            Some(found) => {
                let entries = found.definitions.iter().enumerate().map(|(i, d)| {
                    let source = (i == 0 || found.definitions[i - 1].dictionary != d.dictionary)
                        .then(|| {
                            text(d.dictionary.to_uppercase())
                                .size(text_size::FOOTNOTE)
                                .font(ui_font_weight(font::Weight::Semibold))
                                .style(secondary)
                        });
                    let word = (d.word != heading).then(|| {
                        text(&d.word)
                            .size(text_size::BODY)
                            .font(ui_font_weight(font::Weight::Semibold))
                    });
                    column![]
                        .push(source)
                        .push(word)
                        .push(text(&d.text).size(text_size::BODY).font(ui_font()))
                        .spacing(4)
                        .into()
                });
                scrollable(
                    iced::widget::Column::with_children(entries)
                        .spacing(14)
                        .padding(iced::Padding {
                            right: 12.0,
                            ..iced::Padding::ZERO
                        })
                        .width(Length::Fill),
                )
                .height(Length::Shrink)
                .into()
            }
        };
        let content = column![
            text(heading)
                .size(text_size::TITLE)
                .font(ui_font_weight(font::Weight::Semibold)),
            iced::widget::container(body).max_height((room - 110.0).max(40.0)),
            row![
                space().width(Length::Fill),
                push_button(
                    "Search the Web",
                    Some(Message::SearchWeb(look_up.asked.clone()))
                ),
            ],
        ]
        .spacing(10)
        .padding(6)
        .width(WIDTH);
        (WIDTH, content.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_become_what_is_looked_up() {
        assert_eq!(wanted("  “Walden,”\n"), Some("Walden".into()));
        assert_eq!(wanted("New  York"), Some("New York".into()));
        assert_eq!(
            wanted("one two three four five six seven"),
            Some("one two three four five".into())
        );
        assert_eq!(wanted(" — "), None);
    }

    #[test]
    fn web_searches_are_encoded() {
        assert_eq!(
            web_search("café & co"),
            "https://duckduckgo.com/?q=define+caf%C3%A9+%26+co"
        );
    }
}
