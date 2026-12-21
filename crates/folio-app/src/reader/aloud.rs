//! Read Aloud: walks through the book a sentence at a time, marks the sentence that
//! is spoken and keeps it on screen.

use folio_aqua::controls::push_button_style;
use folio_aqua::icon::{Icon, icon};
use folio_aqua::theme::{tokens, ui_font, ui_font_weight};
use folio_aqua::tokens::text_size;
use folio_core::{ReaderSettings, ReadingMode, SpeechSettings};
use folio_layout::Locator;
use folio_layout::widget::{Mark, MarkStyle};
use iced::widget::{button, column, container, pick_list, row, text};
use iced::{Alignment, Color, Element, Length, Task, Theme, font};

use super::{FOOTER, Message, Outcome, Palette, Reader, TOOLBAR};
use crate::speech::{self, Voice};

/// Tint of the sentence being spoken.
const SPOKEN: Color = Color::from_rgba(0.16, 0.72, 0.62, 0.32);

#[derive(Debug, Clone)]
pub enum AloudMessage {
    /// Starts, pauses or goes on.
    Toggle,
    Stop,
    /// Goes to the next (`true`) or previous sentence.
    Skip(bool),
    /// The sentence was spoken to its end.
    Ended,
    /// Speaking failed, and why.
    Failed(String),
    SetSpeed(f32),
    SetVoice(String),
}

/// What the app must do with the speech engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Speech {
    Say(String),
    Silence,
}

/// Where Read Aloud is.
#[derive(Debug, Default)]
pub(super) struct Aloud {
    /// The sentence that is spoken, or was when it paused.
    sentence: Option<(Locator, Locator)>,
    pub(super) playing: bool,
    /// Where to go on once the text of the page there is known.
    waiting: Option<Locator>,
    /// Why nothing is spoken.
    note: Option<String>,
}

impl Reader {
    /// Whether a sentence is being spoken.
    pub fn is_reading_aloud(&self) -> bool {
        self.aloud.as_ref().is_some_and(|a| a.playing)
    }

    /// Pauses Read Aloud without telling the engine.
    pub fn pause_aloud(&mut self) {
        if let Some(aloud) = &mut self.aloud {
            aloud.playing = false;
            aloud.waiting = None;
        }
    }

    pub(super) fn update_aloud(
        &mut self,
        message: AloudMessage,
        settings: &mut ReaderSettings,
        outcome: &mut Outcome,
    ) {
        match message {
            AloudMessage::Toggle => match &mut self.aloud {
                None => self.start_aloud(settings, outcome),
                Some(aloud) if aloud.playing => {
                    self.pause_aloud();
                    outcome.speech = Some(Speech::Silence);
                }
                Some(aloud) => match aloud.sentence {
                    Some(sentence) => self.say(sentence, settings, outcome),
                    // It never got going: try again.
                    None => self.start_aloud(settings, outcome),
                },
            },
            AloudMessage::Stop => {
                self.aloud = None;
                outcome.speech = Some(Speech::Silence);
            }
            AloudMessage::Skip(forward) => {
                let Some(aloud) = &self.aloud else { return };
                let (Some((start, end)), playing) = (aloud.sentence, aloud.playing) else {
                    return;
                };
                let found = self.document().and_then(|doc| {
                    if forward {
                        doc.sentence_after(end)
                    } else {
                        // At the first sentence, it starts over.
                        doc.sentence_before(start).or(Some((start, end)))
                    }
                });
                if playing && found.is_none() {
                    self.go_on(end, settings, outcome);
                } else if let Some(sentence) = found {
                    if playing {
                        self.say(sentence, settings, outcome);
                    } else {
                        self.show_sentence(sentence, settings, outcome);
                    }
                }
            }
            AloudMessage::Ended => {
                if let Some(aloud) = &self.aloud
                    && aloud.playing
                    && let Some((_, end)) = aloud.sentence
                {
                    self.go_on(end, settings, outcome);
                }
            }
            AloudMessage::Failed(why) => {
                if let Some(aloud) = &mut self.aloud {
                    aloud.playing = false;
                    aloud.note = Some(why);
                    outcome.speech = Some(Speech::Silence);
                }
            }
            AloudMessage::SetSpeed(speed) => {
                settings.speech.speed = speed;
                outcome.settings_changed = true;
                self.say_again(settings, outcome);
            }
            AloudMessage::SetVoice(id) => {
                let language = self.speech_language();
                settings.speech.voices.insert(language, id);
                outcome.settings_changed = true;
                self.say_again(settings, outcome);
            }
        }
    }

    /// Starts at the selection, or at the top of the page.
    fn start_aloud(&mut self, settings: &ReaderSettings, outcome: &mut Outcome) {
        if self.is_comic() {
            return;
        }
        let Some(doc) = self.document().cloned() else {
            return;
        };
        self.aloud = Some(Aloud::default());
        self.notes.bar = None;
        self.look_up = None;
        let selected = self.selection.take().and_then(|s| s.range());
        if let Some((start, _)) = selected
            && let Some(sentence) = doc.sentence_at(start)
        {
            self.say(sentence, settings, outcome);
            return;
        }
        let top = match &self.pdf {
            Some(pdf) => pdf.top(),
            None => self.location,
        };
        self.go_on(top, settings, outcome);
    }

    /// Speaks the first sentence from `from` on, or stops at the end of the book.
    fn go_on(&mut self, from: Locator, settings: &ReaderSettings, outcome: &mut Outcome) {
        let found = self.document().and_then(|doc| doc.sentence_after(from));
        if let Some(sentence) = found {
            self.say(sentence, settings, outcome);
            return;
        }
        let known = self.pdf.as_ref().is_none_or(super::PdfView::knows_all_text);
        let Some(aloud) = &mut self.aloud else { return };
        if !known {
            aloud.playing = true;
            aloud.waiting = Some(from);
            outcome.speech = Some(Speech::Silence);
        } else if aloud.sentence.is_none() {
            aloud.playing = false;
            aloud.waiting = None;
            aloud.note = Some("There is no text to read aloud from here on.".into());
            outcome.speech = Some(Speech::Silence);
        } else {
            self.aloud = None;
            outcome.speech = Some(Speech::Silence);
        }
    }

    /// Goes on if the text of a page was missing until now.
    pub(super) fn text_arrived(&mut self, settings: &ReaderSettings, outcome: &mut Outcome) {
        if let Some(from) = self.aloud.as_ref().and_then(|a| a.waiting) {
            self.go_on(from, settings, outcome);
        }
    }

    fn say(
        &mut self,
        sentence: (Locator, Locator),
        settings: &ReaderSettings,
        outcome: &mut Outcome,
    ) {
        let words = self
            .document()
            .map(|doc| doc.sentence_text(sentence))
            .unwrap_or_default();
        outcome.speech = Some(Speech::Say(words));
        self.show_sentence(sentence, settings, outcome);
        if let Some(aloud) = &mut self.aloud {
            aloud.playing = true;
        }
    }

    /// Starts the sentence over, after a change of the voice.
    fn say_again(&mut self, settings: &ReaderSettings, outcome: &mut Outcome) {
        if let Some(aloud) = &self.aloud
            && aloud.playing
            && let Some(sentence) = aloud.sentence
        {
            self.say(sentence, settings, outcome);
        }
    }

    /// Marks a sentence and brings it on screen.
    fn show_sentence(
        &mut self,
        sentence: (Locator, Locator),
        settings: &ReaderSettings,
        outcome: &mut Outcome,
    ) {
        self.aloud = Some(Aloud {
            sentence: Some(sentence),
            playing: self.is_reading_aloud(),
            ..Aloud::default()
        });
        if !self.shows(sentence.0, settings) {
            let task = self.go_to(sentence.0, settings);
            outcome.task = Some(match outcome.task.take() {
                Some(other) => Task::batch([other, task]),
                None => task,
            });
        }
    }

    /// Whether a position is on screen.
    fn shows(&self, at: Locator, settings: &ReaderSettings) -> bool {
        if let Some(pdf) = &self.pdf {
            return pdf.shows(at);
        }
        if settings.mode == ReadingMode::Paged {
            let shown = self.shown_pages(settings);
            let pages = if self.spread(settings) { 2 } else { 1 };
            return shown
                .into_iter()
                .take(pages)
                .flatten()
                .any(|(layout, i)| layout.chapter == at.chapter && layout.page_of(at) == i);
        }
        if !self.continuous(settings) && at.chapter != self.location.chapter {
            return false;
        }
        // A few lines are kept free below, for the sentence itself.
        let room = 3.0 * settings.font_size * settings.line_spacing;
        let visible = self.size.height - TOOLBAR - FOOTER - room;
        self.offset_of(at, settings).is_some_and(|y| {
            let y = y - self.scroll_offset;
            (-1.0..=visible.max(room)).contains(&y)
        })
    }

    /// The mark of the sentence being spoken.
    pub(super) fn spoken_mark(&self, chapter: usize) -> Option<Mark> {
        let (start, end) = self.aloud.as_ref()?.sentence?;
        (start.chapter == chapter).then_some(Mark {
            start,
            end,
            color: SPOKEN,
            style: MarkStyle::Highlight,
        })
    }

    /// The key under which the voice for this book is stored: its language.
    fn speech_language(&self) -> String {
        self.book
            .language
            .as_deref()
            .map(speech::base)
            .unwrap_or_default()
    }

    /// The voice for this book: the chosen one, or the best for its language.
    pub fn voice(&self, settings: &SpeechSettings) -> Option<&'static Voice> {
        let language = self.book.language.as_deref();
        let voices = speech::voices(language);
        settings
            .voices
            .get(&self.speech_language())
            .and_then(|id| speech::find(&voices, id))
            // Without a language, the system's own voice is the best guess.
            .or_else(|| language.and_then(|_| voices.first().copied()))
    }

    /// The controls shown instead of the slider, and why nothing is spoken.
    pub(super) fn aloud_bar(
        &self,
        settings: &ReaderSettings,
        colors: Palette,
    ) -> Option<(Element<'_, Message>, Option<&str>)> {
        let aloud = self.aloud.as_ref()?;
        let control = |glyph: Icon, message: Option<AloudMessage>| {
            let color = if message.is_some() {
                colors.text
            } else {
                Color {
                    a: 0.35,
                    ..colors.text
                }
            };
            button(icon(glyph, 17.0, color))
                .padding([1, 8])
                .on_press_maybe(message.map(Message::Aloud))
                .style(folio_aqua::controls::borderless_button_style)
        };
        let ready = aloud.sentence.is_some();
        let speed = settings.speech.speed;
        let next_speed = SpeechSettings::SPEEDS
            .into_iter()
            .find(|s| *s > speed + 0.01)
            .unwrap_or(SpeechSettings::SPEEDS[0]);
        let bar = row![
            control(Icon::Previous, ready.then_some(AloudMessage::Skip(false))),
            control(
                if aloud.playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                Some(AloudMessage::Toggle)
            ),
            control(Icon::Next, ready.then_some(AloudMessage::Skip(true))),
            button(
                text(speed_label(speed))
                    .size(text_size::BODY)
                    .font(ui_font_weight(font::Weight::Semibold))
                    .color(colors.text)
                    .center()
                    .width(Length::Fill)
            )
            .width(56)
            .padding([1, 4])
            .on_press(Message::Aloud(AloudMessage::SetSpeed(next_speed)))
            .style(folio_aqua::controls::borderless_button_style),
            control(Icon::Stop, Some(AloudMessage::Stop)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        Some((bar.into(), aloud.note.as_deref()))
    }

    /// The Read Aloud part of the Aa panel; none for comics.
    pub(super) fn aloud_settings<'a>(
        &self,
        settings: &ReaderSettings,
    ) -> Option<Element<'a, Message>> {
        if self.is_comic() {
            return None;
        }
        let current = settings.speech.speed;
        let speeds = row(SpeechSettings::SPEEDS.map(|speed| {
            let selected = (speed - current).abs() < 0.01;
            button(
                container(
                    text(speed_label(speed))
                        .size(text_size::CALLOUT)
                        .font(ui_font())
                        .style(move |t: &Theme| text::Style {
                            color: Some(if selected {
                                Color::WHITE
                            } else {
                                tokens(t).label
                            }),
                        }),
                )
                .center_x(Length::Fill),
            )
            .width(Length::Fill)
            .padding([5, 0])
            .on_press(Message::Aloud(AloudMessage::SetSpeed(speed)))
            .style(move |theme: &Theme, status| {
                if selected {
                    folio_aqua::controls::accent_button_style(theme, status)
                } else {
                    push_button_style(theme, status)
                }
            })
            .into()
        }))
        .spacing(4);
        let voices: Vec<Voice> = speech::voices(self.book.language.as_deref())
            .into_iter()
            .cloned()
            .collect();
        let voice = pick_list(voices, self.voice(&settings.speech).cloned(), |v: Voice| {
            Message::Aloud(AloudMessage::SetVoice(v.id))
        })
        .placeholder("System Voice")
        .text_size(text_size::BODY)
        .font(ui_font())
        .padding([5, 10])
        .menu_height(220)
        .width(Length::Fill)
        .style(folio_aqua::controls::pick_list_style)
        .menu_style(folio_aqua::controls::pick_list_menu_style);
        Some(
            column![
                text("Read Aloud")
                    .size(text_size::CALLOUT)
                    .font(ui_font_weight(font::Weight::Semibold))
                    .style(|t: &Theme| text::Style {
                        color: Some(tokens(t).secondary_label),
                    }),
                voice,
                speeds,
            ]
            .spacing(8)
            .into(),
        )
    }
}

/// "1×", "1.25×".
fn speed_label(speed: f32) -> String {
    format!("{speed}×")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{laid_out, laid_out_with, scrolling};
    use super::*;

    fn act(
        reader: &mut Reader,
        settings: &mut ReaderSettings,
        message: AloudMessage,
    ) -> Option<Speech> {
        reader.update(Message::Aloud(message), settings).speech
    }

    fn said() -> Speech {
        Speech::Say("Page.".into())
    }

    #[test]
    fn pages_turn_while_reading_aloud() {
        // Every page holds one sentence; two pages are shown at a time.
        let (mut reader, mut settings) = laid_out(&[1, 3]);
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::Toggle),
            Some(said())
        );
        assert!(reader.is_reading_aloud());
        assert_eq!(reader.first_shown_global(&settings), Some(0));
        act(&mut reader, &mut settings, AloudMessage::Ended);
        assert_eq!(
            reader.first_shown_global(&settings),
            Some(0),
            "the right page is in view too"
        );
        assert!(reader.spoken_mark(1).is_some() && reader.spoken_mark(0).is_none());
        act(&mut reader, &mut settings, AloudMessage::Ended);
        assert_eq!(reader.first_shown_global(&settings), Some(2));
        act(&mut reader, &mut settings, AloudMessage::Skip(false));
        assert_eq!(reader.first_shown_global(&settings), Some(0));
        act(&mut reader, &mut settings, AloudMessage::Ended);
        act(&mut reader, &mut settings, AloudMessage::Ended);
        // The end of the book.
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::Ended),
            Some(Speech::Silence)
        );
        assert!(reader.aloud.is_none());
    }

    #[test]
    fn a_pause_keeps_the_sentence() {
        let (mut reader, mut settings) = laid_out(&[4]);
        act(&mut reader, &mut settings, AloudMessage::Toggle);
        act(&mut reader, &mut settings, AloudMessage::Ended);
        let at = reader.aloud.as_ref().unwrap().sentence;
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::Toggle),
            Some(Speech::Silence)
        );
        // A late report from the engine changes nothing.
        assert_eq!(act(&mut reader, &mut settings, AloudMessage::Ended), None);
        // Going on by hand stays silent.
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::Skip(false)),
            None
        );
        assert_ne!(reader.aloud.as_ref().unwrap().sentence, at);
        act(&mut reader, &mut settings, AloudMessage::Skip(true));
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::SetSpeed(1.5)),
            None
        );
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::Toggle),
            Some(said())
        );
        assert_eq!(reader.aloud.as_ref().unwrap().sentence, at);
        // A new voice or speed starts the sentence over.
        let faster = act(&mut reader, &mut settings, AloudMessage::SetSpeed(2.0));
        assert_eq!(faster, Some(said()));
        assert!((settings.speech.speed - 2.0).abs() < f32::EPSILON);
    }

    #[test]
    fn it_starts_at_the_selection() {
        let (mut reader, mut settings) = laid_out(&[1, 3]);
        let at = |block| Locator {
            chapter: 1,
            block,
            offset: 1,
        };
        reader.selection = Some(crate::selection::Selection::new(at(2), {
            let mut end = at(2);
            end.offset = 3;
            end
        }));
        act(&mut reader, &mut settings, AloudMessage::Toggle);
        let (start, _) = reader.aloud.as_ref().unwrap().sentence.unwrap();
        assert_eq!((start.chapter, start.block, start.offset), (1, 2, 0));
    }

    #[test]
    fn failures_are_explained_and_can_be_retried() {
        let (mut reader, mut settings) = laid_out(&[1]);
        act(&mut reader, &mut settings, AloudMessage::Toggle);
        act(
            &mut reader,
            &mut settings,
            AloudMessage::Failed("No voice.".into()),
        );
        assert!(!reader.is_reading_aloud());
        assert_eq!(
            reader.aloud.as_ref().unwrap().note.as_deref(),
            Some("No voice.")
        );
        assert_eq!(
            act(&mut reader, &mut settings, AloudMessage::Toggle),
            Some(said())
        );
        assert_eq!(reader.aloud.as_ref().unwrap().note, None);
    }

    #[test]
    fn the_scrolling_view_follows() {
        let (mut reader, mut settings) = laid_out_with(&[1, 3, 2], scrolling());
        act(&mut reader, &mut settings, AloudMessage::Toggle);
        assert!(!reader.scroll_pending || reader.scroll_offset < f32::EPSILON);
        for _ in 0..5 {
            act(&mut reader, &mut settings, AloudMessage::Ended);
        }
        let (start, _) = reader.aloud.as_ref().unwrap().sentence.unwrap();
        assert_eq!((start.chapter, start.block), (2, 1));
        // Out of view at the old offset, it was gone to.
        reader.scroll_offset = 1.0e6;
        assert!(!reader.shows(start, &settings));
        reader.scroll_offset = reader.offset_of(start, &settings).unwrap();
        assert!(reader.shows(start, &settings));
    }
}
