//! Listening to an audiobook: its state and what the controls do. The window is drawn in
//! [`view`].

pub mod media;
mod sleep;
mod view;

use std::sync::Arc;
use std::time::{Duration, Instant};

use folio_aqua::window::{TrafficLight, has_native_traffic_lights};
use folio_audio::{Decoder, Player, Status, Track};
use folio_core::export::Format;
use folio_core::{
    Annotation, AnnotationId, Audio, AudioSettings, Book, BookId, MarkColor, MarkKind, audiobook,
};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::image::Handle;
use iced::{Size, window};

use crate::reader::Edit;
use media::{MediaControlEvent, Playing, SeekDirection};
pub use sleep::Sleep;

/// How often a playing book is looked at.
pub const TICK: Duration = Duration::from_millis(250);
/// How often the position is stored while playing.
const SAVE: Duration = Duration::from_secs(5);
/// How often listening time is recorded.
const RECORD: Duration = Duration::from_secs(15);
/// Longer ticks mean that the computer slept.
const LONGEST_TICK: Duration = Duration::from_secs(2);
/// "Previous chapter" goes to the start of the current one after this long in it.
const RESTART: Duration = Duration::from_secs(3);
/// Largest side of the cover in pixels.
const COVER: u32 = 900;
/// Slowest and fastest speed.
pub const SPEEDS: std::ops::RangeInclusive<f32> = 0.5..=3.0;
/// The field for a bookmark's note.
const NOTE_ID: &str = "bookmark-note";
/// The list of chapters.
const CHAPTERS_ID: &str = "chapters";

/// What the side panel lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Chapters,
    Bookmarks,
}

/// A small panel below the toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popover {
    Speed,
    Sleep,
}

/// A large cover.
#[derive(Debug, Clone)]
pub struct Cover {
    image: Handle,
    size: (u32, u32),
}

/// What is read from the files before a book can play.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub audio: Audio,
    /// The library does not know the files and chapters yet.
    pub fresh: bool,
    pub cover: Option<Cover>,
}

/// Everything that can happen to the audiobook.
#[derive(Debug, Clone)]
pub enum Message {
    Loaded(BookId, Result<Arc<Loaded>, String>),
    Tick,
    Toggle,
    /// Skips forward (`true`) or back.
    Skip(bool),
    /// Goes to the next (`true`) or previous chapter.
    Chapter(bool),
    GoTo(Duration),
    /// The slider moved to a part of the chapter.
    Scrub(f32),
    /// The slider was let go.
    Scrubbed,
    SetVolume(f32),
    SaveVolume,
    SetSpeed(f32),
    SetSleep(Sleep),
    AddBookmark,
    RemoveBookmark(AnnotationId),
    EditNote(AnnotationId),
    NoteChanged(String),
    SaveNote,
    TogglePanel,
    ShowTab(Tab),
    TogglePopover(Popover),
    Dismiss,
    /// A media key or the system.
    Command(MediaControlEvent),
    // For the app.
    ExportNotes(Format),
    ShowLibrary,
    /// Opens the player window.
    Show,
    /// Puts the book away.
    Close,
    CloseWindow,
    Drag,
    ToggleMaximize,
    TrafficLight(TrafficLight),
    ResizeWindow(window::Direction),
}

/// What the app has to do after a message.
#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)] // independent of each other
pub struct Outcome {
    pub edits: Vec<Edit>,
    /// The position is worth storing.
    pub save: bool,
    /// Playing stopped or jumped: the library should show the new progress.
    pub settled: bool,
    pub finished: bool,
    /// The speed to remember for the book.
    pub speed: Option<f32>,
    /// Whole seconds listened.
    pub listened: u32,
    pub settings_changed: bool,
    /// A widget to focus or list to scroll.
    pub task: Option<iced::Task<Message>>,
    /// Passed on, as it is about windows or files.
    pub app: Option<Message>,
}

/// The audiobook that is loaded, playing or not.
#[derive(Debug)]
pub struct Listening {
    pub book: Book,
    pub focused: bool,
    audio: Audio,
    cover: Option<Cover>,
    /// `None` until the files have been read.
    player: Option<Player>,
    status: Status,
    /// Why it cannot play.
    error: Option<String>,
    speed: f32,
    sleep: Sleep,
    /// Oldest place first.
    bookmarks: Vec<Annotation>,
    panel: bool,
    tab: Tab,
    popover: Option<Popover>,
    /// The bookmark whose note is being written.
    editor: Option<(AnnotationId, String)>,
    /// Where in the chapter the slider is held.
    scrub: Option<f32>,
    ticked: Instant,
    saved: Instant,
    /// Listening time not recorded yet.
    heard: Duration,
    /// When it was paused; `None` if that was before Folio started.
    paused: Option<Instant>,
}

/// The settings of the player window.
pub fn window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(820.0, 680.0),
        min_size: Some(Size::new(400.0, 520.0)),
        ..crate::reader::window_settings()
    }
}

/// Reads what is needed to play a book; `known` is what the library has stored.
pub fn load(book: &Book, known: Option<Audio>) -> Result<Loaded, String> {
    let fresh = known.is_none();
    let mut audio = known.unwrap_or_else(|| audiobook::inspect(book));
    if let Some(track) = audio.tracks.iter().find(|t| !t.path.is_file()) {
        return Err(format!(
            "The file “{}” is missing. It may have been moved or deleted, or its disk is \
             not connected.",
            track.path.display()
        ));
    }
    for track in audio.tracks.iter_mut().filter(|t| t.duration.is_zero()) {
        track.duration = Decoder::open(&track.path)
            .map_err(|e| e.to_string())?
            .duration()
            .ok_or("The file does not say how long it is.")?;
    }
    let embedded = audio.tracks.iter().find_map(|track| {
        let recording = folio_formats::audio::read(&track.path).ok()?;
        let bytes = recording.metadata.cover?;
        folio_formats::cover::pixels(&bytes, COVER).ok()
    });
    Ok(Loaded {
        audio,
        fresh,
        cover: embedded.map(|(width, height, pixels)| Cover {
            image: Handle::from_rgba(width, height, pixels),
            size: (width, height),
        }),
    })
}

/// A stored position.
fn parse(location: &str) -> Option<Duration> {
    location
        .strip_prefix("audio:")?
        .parse()
        .ok()
        .map(Duration::from_millis)
}

/// How far to go back after a break, to find the way into the story again.
fn rewind(away: Option<Duration>) -> Duration {
    Duration::from_secs(match away.map(|a| a.as_secs()) {
        Some(0..60) => 0,
        Some(60..3600) => 4,
        _ => 10,
    })
}

/// A time as `1:02:03` or `2:03`.
pub fn clock(time: Duration) -> String {
    let s = time.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A length such as `3 h 12 min`.
fn length(time: Duration) -> String {
    match (time.as_secs() / 3600, time.as_secs() / 60 % 60) {
        (0, 0) => "less than a minute".to_owned(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// A speed such as `1.25×`.
fn speed_label(speed: f32) -> String {
    let digits = format!("{speed:.2}");
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    format!("{digits}×")
}

/// Bookmarks by time, with the chapters they are in.
pub fn in_order<'a>(audio: &Audio, bookmarks: &'a [Annotation]) -> Vec<(String, &'a Annotation)> {
    let mut entries: Vec<_> = bookmarks
        .iter()
        .map(|b| (parse(&b.start).unwrap_or_default(), b))
        .collect();
    entries.sort_by_key(|(at, b)| (*at, b.created_at));
    entries
        .into_iter()
        .map(|(at, bookmark)| {
            let chapter = audio.chapters.get(audio.chapter_at(at));
            (chapter.map_or(String::new(), |c| c.title.clone()), bookmark)
        })
        .collect()
}

impl Listening {
    /// A book that is about to be loaded.
    pub fn new(book: Book, mut bookmarks: Vec<Annotation>, speed: f32) -> Self {
        bookmarks.sort_by_key(|b| parse(&b.start));
        let now = Instant::now();
        Self {
            book,
            focused: true,
            audio: Audio::default(),
            cover: None,
            player: None,
            status: Status::default(),
            error: None,
            speed,
            sleep: Sleep::Off,
            bookmarks,
            panel: true,
            tab: Tab::default(),
            popover: None,
            editor: None,
            scrub: None,
            ticked: now,
            saved: now,
            heard: Duration::ZERO,
            paused: None,
        }
    }

    /// Whether it plays.
    pub fn is_playing(&self) -> bool {
        self.status.playing
    }

    /// The position to store and the progress from 0 to 1; `None` before it was loaded.
    pub fn place(&self) -> Option<(String, f32)> {
        self.player.as_ref()?;
        let at = self.status.position;
        let whole = self.audio.duration().as_secs_f32().max(0.001);
        let progress = if self.status.ended {
            1.0
        } else {
            (at.as_secs_f32() / whole).min(0.999)
        };
        Some((format!("audio:{}", at.as_millis()), progress))
    }

    /// What the system shows as playing.
    pub fn now_playing(&self) -> Option<Playing> {
        self.player.as_ref()?;
        let (start, end) = self.chapter_range();
        let cover = self.book.cover.as_ref();
        Some(Playing {
            title: self.chapter_title().to_owned(),
            book: self.book.title.clone(),
            author: self.book.author_line(),
            cover: cover.map(|path| format!("file://{}", path.display()).replace(' ', "%20")),
            duration: end.saturating_sub(start),
            position: self.status.position.saturating_sub(start),
            active: self.status.playing,
        })
    }

    fn chapter(&self) -> usize {
        self.audio.chapter_at(self.status.position)
    }

    fn chapter_title(&self) -> &str {
        self.audio
            .chapters
            .get(self.chapter())
            .map_or("", |c| c.title.as_str())
    }

    /// When the current chapter starts and ends.
    fn chapter_range(&self) -> (Duration, Duration) {
        let chapter = self.chapter();
        let start = self.audio.chapters.get(chapter).map(|c| c.start);
        (start.unwrap_or_default(), self.audio.chapter_end(chapter))
    }

    fn loaded(&mut self, loaded: &Loaded, settings: &AudioSettings) {
        self.audio = loaded.audio.clone();
        self.cover.clone_from(&loaded.cover);
        let stored = self.book.location.as_deref().and_then(parse);
        let whole = self.audio.duration();
        // A book heard to its end starts over.
        let position = stored
            .filter(|at| *at + Duration::from_secs(1) < whole)
            .unwrap_or_default();
        let tracks = self.audio.tracks.iter().map(|t| Track {
            path: t.path.clone(),
            duration: t.duration,
        });
        let player = Player::new(tracks.collect(), position, self.speed, settings.volume);
        self.status = player.status();
        self.player = Some(player);
    }

    fn play(&mut self, now: Instant) {
        let Some(player) = &self.player else {
            return;
        };
        let back = rewind(self.paused.map(|at| now.saturating_duration_since(at)));
        let at = self.status.position;
        if !back.is_zero() && !at.is_zero() && !self.status.ended {
            // But not into the chapter before.
            let start = self.chapter_range().0;
            player.seek(at.saturating_sub(back).max(start));
        }
        self.error = None;
        self.ticked = now;
        player.set_fade(1.0);
        player.play();
        self.status = player.status();
        self.set_end();
    }

    fn pause(&mut self, now: Instant, outcome: &mut Outcome) {
        if let Some(player) = &self.player
            && self.status.playing
        {
            player.pause();
            self.status = player.status();
            self.settle(now, outcome);
        }
    }

    /// It stopped playing.
    fn settle(&mut self, now: Instant, outcome: &mut Outcome) {
        self.paused = Some(now);
        self.saved = now;
        outcome.save = true;
        outcome.settled = true;
        outcome.listened += self.take_heard();
    }

    /// Whole seconds listened and not recorded yet.
    pub fn take_heard(&mut self) -> u32 {
        let seconds = self.heard.as_secs();
        self.heard -= Duration::from_secs(seconds);
        u32::try_from(seconds).unwrap_or(0)
    }

    fn go_to(&mut self, to: Duration, now: Instant, outcome: &mut Outcome) {
        let Some(player) = &self.player else {
            return;
        };
        player.seek(to);
        self.status = player.status();
        self.set_end();
        self.saved = now;
        // This place was chosen: start exactly here.
        self.paused = Some(now);
        outcome.save = true;
        outcome.settled = !self.status.playing;
    }

    /// Tells the player where to stop, if it should at the end of the chapter.
    fn set_end(&self) {
        if let Some(player) = &self.player {
            player.stop_at((self.sleep == Sleep::Chapter).then(|| self.chapter_range().1));
        }
    }

    /// Follows the player.
    fn tick(&mut self, status: Status, now: Instant, outcome: &mut Outcome) {
        let passed = now.saturating_duration_since(self.ticked);
        self.ticked = now;
        let was_playing = std::mem::replace(&mut self.status, status).playing;
        if was_playing && passed <= LONGEST_TICK {
            self.heard += passed;
            if self.sleep.listened(passed)
                && let Some(player) = &self.player
            {
                player.pause();
                self.status.playing = false;
            } else if let Some(player) = &self.player {
                player.set_fade(self.sleep.fade());
            }
        }
        if let Some(error) = self.status.error.take() {
            self.error = Some(error.to_string());
        }
        if self.status.stopped {
            self.sleep = Sleep::Off;
        }
        outcome.finished = was_playing && self.status.ended;
        if was_playing && !self.status.playing {
            self.settle(now, outcome);
        } else if self.status.playing {
            if now.saturating_duration_since(self.saved) >= SAVE {
                self.saved = now;
                outcome.save = true;
            }
            if self.heard >= RECORD {
                outcome.listened = self.take_heard();
            }
        }
    }

    fn skip(&mut self, forward: bool, by: Duration, now: Instant, outcome: &mut Outcome) {
        let at = self.status.position;
        let to = if forward {
            at + by
        } else {
            at.saturating_sub(by)
        };
        self.go_to(to.min(self.audio.duration()), now, outcome);
    }

    fn change_chapter(&mut self, next: bool, now: Instant, outcome: &mut Outcome) {
        let (start, end) = self.chapter_range();
        let to = if next {
            end
        } else if self.status.position.saturating_sub(start) > RESTART {
            start
        } else {
            let before = self.chapter().saturating_sub(1);
            self.audio
                .chapters
                .get(before)
                .map_or(Duration::ZERO, |c| c.start)
        };
        self.go_to(to, now, outcome);
    }

    fn save_note(&mut self, outcome: &mut Outcome) {
        if let Some((id, note)) = self.editor.take()
            && let Some(bookmark) = self.bookmarks.iter_mut().find(|b| b.id == id)
        {
            note.trim().clone_into(&mut bookmark.note);
            outcome.edits.push(Edit::Save(Box::new(bookmark.clone())));
        }
    }

    fn add_bookmark(&mut self, outcome: &mut Outcome) {
        if self.player.is_none() {
            return;
        }
        let at = self.status.position;
        let start = format!("audio:{}", at.as_millis());
        let bookmark = Annotation {
            id: AnnotationId::new(),
            kind: MarkKind::Bookmark,
            color: MarkColor::default(),
            end: start.clone(),
            start,
            text: clock(at),
            anchor: String::new(),
            note: String::new(),
            created_at: time::OffsetDateTime::now_utc(),
        };
        outcome.edits.push(Edit::Save(Box::new(bookmark.clone())));
        let place = self
            .bookmarks
            .partition_point(|b| parse(&b.start) <= Some(at));
        self.bookmarks.insert(place, bookmark);
        self.panel = true;
        self.tab = Tab::Bookmarks;
    }

    /// Brings the current chapter into view in the list.
    fn show_chapter(&self) -> iced::Task<Message> {
        #[allow(clippy::cast_precision_loss)]
        let y = (self.chapter() as f32 - 3.0).max(0.0) * view::CHAPTER_ROW;
        iced::widget::operation::scroll_to(
            CHAPTERS_ID,
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
        )
    }

    /// Handles a message.
    #[allow(clippy::too_many_lines)]
    pub fn update(
        &mut self,
        message: Message,
        settings: &mut AudioSettings,
        now: Instant,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        match message {
            Message::Loaded(_, Ok(loaded)) => {
                self.loaded(&loaded, settings);
                self.play(now);
                outcome.task = Some(self.show_chapter());
            }
            Message::Loaded(_, Err(error)) => self.error = Some(error),
            Message::Tick => {
                if let Some(player) = &self.player {
                    let status = player.status();
                    self.tick(status, now, &mut outcome);
                }
            }
            Message::Toggle if self.status.playing => self.pause(now, &mut outcome),
            Message::Toggle => self.play(now),
            Message::Skip(forward) => {
                let by = Duration::from_secs(settings.skip.into());
                self.skip(forward, by, now, &mut outcome);
            }
            Message::Chapter(next) => self.change_chapter(next, now, &mut outcome),
            Message::GoTo(to) => self.go_to(to, now, &mut outcome),
            Message::Scrub(to) => self.scrub = Some(to),
            Message::Scrubbed => {
                if let Some(to) = self.scrub.take() {
                    let (start, end) = self.chapter_range();
                    // The very end already belongs to the next chapter.
                    let length = end.saturating_sub(start + Duration::from_millis(500));
                    self.go_to(start + length.mul_f32(to), now, &mut outcome);
                }
            }
            Message::SetVolume(volume) => {
                settings.volume = volume;
                if let Some(player) = &self.player {
                    player.set_volume(volume);
                }
            }
            Message::SaveVolume => outcome.settings_changed = true,
            Message::SetSpeed(speed) => {
                // In steps of 0.05.
                let speed = (speed * 20.0).round() / 20.0;
                self.speed = speed.clamp(*SPEEDS.start(), *SPEEDS.end());
                if let Some(player) = &self.player {
                    player.set_speed(self.speed);
                }
                outcome.speed = Some(self.speed);
            }
            Message::SetSleep(sleep) => {
                self.sleep = sleep;
                self.popover = None;
                if let Some(player) = &self.player {
                    player.set_fade(1.0);
                }
                self.set_end();
            }
            Message::AddBookmark => self.add_bookmark(&mut outcome),
            Message::RemoveBookmark(id) => {
                self.bookmarks.retain(|b| b.id != id);
                self.editor = self.editor.take().filter(|(edited, _)| *edited != id);
                outcome.edits.push(Edit::Delete(id));
            }
            Message::EditNote(id) => {
                self.save_note(&mut outcome);
                if let Some(bookmark) = self.bookmarks.iter().find(|b| b.id == id) {
                    self.editor = Some((id, bookmark.note.clone()));
                    outcome.task = Some(iced::widget::operation::focus(NOTE_ID));
                }
            }
            Message::NoteChanged(text) => {
                if let Some((_, note)) = &mut self.editor {
                    *note = text;
                }
            }
            Message::SaveNote => self.save_note(&mut outcome),
            Message::TogglePanel => {
                self.panel = !self.panel;
                outcome.task = Some(self.show_chapter());
            }
            Message::ShowTab(tab) => {
                self.tab = tab;
                outcome.task = Some(self.show_chapter());
            }
            Message::TogglePopover(popover) => {
                self.popover = (self.popover != Some(popover)).then_some(popover);
            }
            Message::Dismiss => {
                if self.popover.take().is_none() {
                    self.editor = None;
                }
            }
            Message::Command(command) => self.command(&command, settings, now, &mut outcome),
            other => outcome.app = Some(other),
        }
        outcome
    }

    fn command(
        &mut self,
        command: &MediaControlEvent,
        settings: &AudioSettings,
        now: Instant,
        outcome: &mut Outcome,
    ) {
        let skip = Duration::from_secs(settings.skip.into());
        let forward = |direction: &SeekDirection| *direction == SeekDirection::Forward;
        let several = self.audio.chapters.len() > 1;
        match command {
            MediaControlEvent::Play | MediaControlEvent::Toggle if !self.status.playing => {
                self.play(now);
            }
            MediaControlEvent::Toggle | MediaControlEvent::Pause | MediaControlEvent::Stop => {
                self.pause(now, outcome);
            }
            MediaControlEvent::Next if several => self.change_chapter(true, now, outcome),
            MediaControlEvent::Previous if several => self.change_chapter(false, now, outcome),
            MediaControlEvent::Next => self.skip(true, skip, now, outcome),
            MediaControlEvent::Previous => self.skip(false, skip, now, outcome),
            MediaControlEvent::Seek(direction) => {
                self.skip(forward(direction), skip, now, outcome);
            }
            MediaControlEvent::SeekBy(direction, by) => {
                self.skip(forward(direction), *by, now, outcome);
            }
            MediaControlEvent::SetPosition(at) => {
                let (start, end) = self.chapter_range();
                self.go_to((start + at.0).min(end), now, outcome);
            }
            MediaControlEvent::Raise => outcome.app = Some(Message::Show),
            _ => {}
        }
    }
}

/// Maps keys in the player window to messages.
pub fn shortcut(event: &keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    let command = modifiers.command();
    match key.as_ref() {
        Key::Named(Named::Space) => Some(Message::Toggle),
        Key::Named(Named::ArrowLeft) if command => Some(Message::Chapter(false)),
        Key::Named(Named::ArrowRight) if command => Some(Message::Chapter(true)),
        Key::Named(Named::ArrowLeft) => Some(Message::Skip(false)),
        Key::Named(Named::ArrowRight) => Some(Message::Skip(true)),
        Key::Named(Named::Escape) => Some(Message::Dismiss),
        Key::Character("d") if command => Some(Message::AddBookmark),
        Key::Character("t") if command => Some(Message::TogglePanel),
        Key::Character("w") if command => Some(Message::CloseWindow),
        Key::Character("l") if command => Some(Message::ShowLibrary),
        _ => None,
    }
}

/// Whether the window draws its own traffic lights.
const fn draws_lights() -> bool {
    !has_native_traffic_lights()
}

#[cfg(test)]
mod tests {
    use super::*;
    use folio_core::{AudioChapter, AudioTrack, Kind};

    fn seconds(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    /// A book of three chapters of 100 seconds in files that do not exist, 130 seconds
    /// into it.
    fn listening() -> (Listening, AudioSettings) {
        let book = Book {
            id: BookId::new(),
            hash: String::new(),
            kind: Kind::Audiobook,
            title: "Walden".into(),
            authors: vec![],
            language: None,
            identifier: None,
            publisher: None,
            path: "/none".into(),
            managed: false,
            cover: None,
            added_at: time::OffsetDateTime::UNIX_EPOCH,
            last_opened_at: None,
            finished_at: None,
            want_to_read: false,
            progress: None,
            location: Some("audio:130000".into()),
        };
        let chapter = |i: u64| AudioChapter {
            title: format!("Chapter {i}"),
            start: seconds(i * 100 - 100),
        };
        let loaded = Loaded {
            audio: Audio {
                tracks: vec![AudioTrack {
                    path: "/none/walden.mp3".into(),
                    hash: String::new(),
                    duration: seconds(300),
                }],
                chapters: (1..=3).map(chapter).collect(),
            },
            fresh: false,
            cover: None,
        };
        let mut listening = Listening::new(book, Vec::new(), 1.0);
        let settings = AudioSettings::default();
        listening.loaded(&loaded, &settings);
        (listening, settings)
    }

    fn at(listening: &Listening) -> u64 {
        listening.status.position.as_secs()
    }

    fn playing(at: u64) -> Status {
        Status {
            position: seconds(at),
            playing: true,
            ..Status::default()
        }
    }

    #[test]
    fn chapters_and_skips() {
        let (mut l, mut settings) = listening();
        let now = Instant::now();
        assert_eq!(at(&l), 130);
        let mut send = |l: &mut Listening, message| {
            let outcome = l.update(message, &mut settings, now);
            assert!(outcome.save);
            at(l)
        };
        assert_eq!(send(&mut l, Message::Skip(true)), 145);
        assert_eq!(
            send(&mut l, Message::Chapter(false)),
            100,
            "its start first"
        );
        assert_eq!(send(&mut l, Message::Chapter(false)), 0);
        assert_eq!(send(&mut l, Message::Skip(false)), 0);
        assert_eq!(send(&mut l, Message::Chapter(true)), 100);
        assert_eq!(send(&mut l, Message::Chapter(true)), 200);
        assert_eq!(send(&mut l, Message::Chapter(true)), 300, "the end");
        assert_eq!(send(&mut l, Message::GoTo(seconds(250))), 250);
        let next = Message::Command(MediaControlEvent::Previous);
        assert_eq!(send(&mut l, next), 200);
        settings.skip = 30;
        l.update(Message::Scrub(0.5), &mut settings, now);
        assert_eq!(at(&l), 200, "only when let go");
        l.update(Message::Scrubbed, &mut settings, now);
        assert_eq!(at(&l), 249);
        l.update(Message::Skip(true), &mut settings, now);
        assert_eq!(at(&l), 279);
        assert_eq!(l.place(), Some(("audio:279750".into(), 279.75 / 300.0)));
    }

    #[test]
    fn listening_time_and_position_are_stored_now_and_then() {
        let (mut l, _) = listening();
        let start = Instant::now();
        (l.status, l.ticked, l.saved) = (playing(130), start, start);
        let (mut saves, mut heard) = (0, 0);
        for i in 1..=80_u32 {
            let mut outcome = Outcome::default();
            l.tick(playing(130), start + TICK * i, &mut outcome);
            saves += u32::from(outcome.save);
            heard += outcome.listened;
        }
        assert_eq!((saves, heard), (4, 15), "20 seconds");
        // The computer slept for an hour.
        let mut outcome = Outcome::default();
        let later = start + seconds(3620);
        l.tick(playing(130), later, &mut outcome);
        assert_eq!(outcome.listened, 0);
        // The end.
        let ended = Status {
            playing: false,
            ended: true,
            ..playing(300)
        };
        l.tick(ended, later + TICK, &mut outcome);
        assert!(outcome.finished && outcome.save && outcome.settled);
        assert_eq!(outcome.listened, 5);
        assert_eq!(l.place().unwrap().1, 1.0);
    }

    #[test]
    fn the_sleep_timer_pauses() {
        let (mut l, mut settings) = listening();
        let start = Instant::now();
        l.update(
            Message::SetSleep(Sleep::After(seconds(1))),
            &mut settings,
            start,
        );
        (l.status, l.ticked) = (playing(130), start);
        let mut outcome = Outcome::default();
        l.tick(playing(130), start + seconds(1), &mut outcome);
        assert!(!l.is_playing() && outcome.settled);
        assert_eq!(l.sleep, Sleep::Off);
    }

    #[test]
    fn breaks_go_back_a_little() {
        assert_eq!(rewind(Some(seconds(20))), seconds(0));
        assert_eq!(rewind(Some(seconds(600))), seconds(4));
        assert_eq!(rewind(Some(seconds(9000))), seconds(10));
        assert_eq!(rewind(None), seconds(10));
    }

    #[test]
    fn bookmarks_are_kept_in_order_and_exported_with_chapters() {
        let (mut l, mut settings) = listening();
        let now = Instant::now();
        let first = l.update(Message::AddBookmark, &mut settings, now);
        assert!(matches!(first.edits[..], [Edit::Save(_)]));
        l.update(Message::GoTo(seconds(7)), &mut settings, now);
        l.update(Message::AddBookmark, &mut settings, now);
        let id = l.bookmarks[0].id;
        l.update(Message::EditNote(id), &mut settings, now);
        l.update(Message::NoteChanged(" Pond ".into()), &mut settings, now);
        l.update(Message::SaveNote, &mut settings, now);
        let entries = in_order(&l.audio, &l.bookmarks);
        let text = folio_core::export::export(&l.book, &entries, Format::Markdown);
        assert!(
            text.contains("## Chapter 1\n\n🔖 0:07\n\nPond\n\n## Chapter 2\n\n🔖 2:10"),
            "{text}"
        );
        l.update(Message::RemoveBookmark(id), &mut settings, now);
        assert_eq!(l.bookmarks.len(), 1);
    }

    #[test]
    fn a_finished_book_starts_over() {
        let (mut l, settings) = listening();
        let loaded = Loaded {
            audio: l.audio.clone(),
            fresh: false,
            cover: None,
        };
        l.book.location = Some("audio:300000".into());
        l.loaded(&loaded, &settings);
        assert_eq!(at(&l), 0);
    }

    #[test]
    fn labels() {
        assert_eq!(clock(seconds(59)), "0:59");
        assert_eq!(clock(seconds(3723)), "1:02:03");
        assert_eq!(length(seconds(11_520)), "3 h 12 min");
        assert_eq!(length(seconds(7200)), "2 h");
        assert_eq!(length(seconds(40)), "less than a minute");
        assert_eq!(speed_label(1.0), "1×");
        assert_eq!(speed_label(1.25), "1.25×");
        assert_eq!(speed_label(0.5), "0.5×");
    }

    #[test]
    fn missing_files_are_named() {
        let (l, _) = listening();
        let error = load(&l.book, Some(l.audio.clone())).unwrap_err();
        assert!(error.contains("walden.mp3"), "{error}");
    }
}
