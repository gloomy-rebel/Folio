//! The system's speech engine, on a thread of its own: `AVFoundation` on macOS,
//! `WinRT` on Windows and Speech Dispatcher on Linux.

use std::panic::AssertUnwindSafe;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock, PoisonError};

use iced::Subscription;
use iced::futures::channel::mpsc;
use tts::Tts;

/// What the thread is told.
static ENGINE: OnceLock<Mutex<Sender<Command>>> = OnceLock::new();
/// The voices, once the engine has started.
static VOICES: OnceLock<Vec<Voice>> = OnceLock::new();
/// Where events go.
static EVENTS: Mutex<Option<mpsc::UnboundedSender<Event>>> = Mutex::new(None);

/// A voice of the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    /// Its name and region.
    pub label: String,
    /// The language as a tag such as "en-GB".
    pub language: String,
}

impl std::fmt::Display for Voice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// What the engine reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The voices are known.
    Ready,
    /// The text with this ticket was spoken to its end.
    Ended(u64),
    /// Nothing can be spoken, and why.
    Failed(String),
}

/// Something to say.
#[derive(Debug, Clone, PartialEq)]
pub struct Utterance {
    pub ticket: u64,
    pub text: String,
    /// The id of a voice; `None` for the system's own choice.
    pub voice: Option<String>,
    /// 1 is the normal speed.
    pub speed: f32,
    /// From 0 to 1.
    pub volume: f32,
}

enum Command {
    Prepare,
    Speak(Utterance),
    Stop,
    /// The engine finished an utterance of its own naming.
    Finished(String),
}

/// Starts the engine, so that its voices are known.
pub fn prepare() {
    send(Command::Prepare);
}

/// Says something, instead of anything said now.
pub fn speak(utterance: Utterance) {
    send(Command::Speak(utterance));
}

/// Falls silent.
pub fn stop() {
    // Without an engine there is nothing to stop.
    if ENGINE.get().is_some() {
        send(Command::Stop);
    }
}

/// What the engine reports.
pub fn events() -> Subscription<Event> {
    Subscription::run(|| {
        let (sender, receiver) = mpsc::unbounded();
        *EVENTS.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
        receiver
    })
}

/// The voices for a language, the best first; all of them if it is not known.
pub fn voices(language: Option<&str>) -> Vec<&'static Voice> {
    let all = VOICES.get().map(Vec::as_slice).unwrap_or_default();
    choose(all, language)
}

fn choose<'a>(voices: &'a [Voice], language: Option<&str>) -> Vec<&'a Voice> {
    let mut fitting: Vec<&Voice> = voices
        .iter()
        // Joke voices of old Macs: bells, bubbles and the like.
        .filter(|v| !v.id.starts_with("com.apple.speech.synthesis."))
        .filter(|v| language.is_none_or(|l| base(l) == base(&v.language)))
        .collect();
    fitting.sort_by_key(|v| {
        let quality = if v.id.contains(".premium.") {
            0
        } else if v.id.contains(".enhanced.") {
            1
        } else if v.id.contains(".eloquence.") {
            3
        } else {
            2
        };
        let elsewhere = language.is_some_and(|l| l.contains('-') && l != v.language);
        (quality, elsewhere)
    });
    fitting
}

/// The voice with this id, or the same voice in another quality: macOS replaces a voice
/// that is used with a better one, under a new id.
pub fn find<'a>(voices: &[&'a Voice], id: &str) -> Option<&'a Voice> {
    let exact = voices.iter().find(|v| v.id == id);
    exact
        .or_else(|| voices.iter().find(|v| same_person(&v.id, id)))
        .copied()
}

/// Whether two ids like `com.apple.voice.compact.en-GB.Daniel` differ only in quality.
fn same_person(a: &str, b: &str) -> bool {
    let person = |id: &str| {
        let rest = id.strip_prefix("com.apple.voice.")?;
        rest.split_once('.').map(|(_, person)| person.to_owned())
    };
    person(a).is_some_and(|a| person(b) == Some(a))
}

/// The two-letter language of a tag: "en" for "en-GB" and "eng".
pub fn base(language: &str) -> String {
    let base = language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    match base.as_str() {
        "eng" => "en",
        "fra" | "fre" => "fr",
        "deu" | "ger" => "de",
        "spa" => "es",
        "ita" => "it",
        "por" => "pt",
        "nld" | "dut" => "nl",
        "rus" => "ru",
        "jpn" => "ja",
        "zho" | "chi" => "zh",
        other => other,
    }
    .to_owned()
}

fn send(command: Command) {
    let engine = ENGINE.get_or_init(|| {
        let (sender, receiver) = channel();
        let finished = sender.clone();
        std::thread::spawn(move || {
            // A speech engine that breaks must not take the app with it.
            let run = AssertUnwindSafe(|| run(&receiver, &finished));
            if std::panic::catch_unwind(run).is_err() {
                report(Event::Failed("The system's speech engine failed.".into()));
            }
        });
        Mutex::new(sender)
    });
    let sent = engine
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .send(command);
    if sent.is_err() {
        report(Event::Failed("The system's speech engine failed.".into()));
    }
}

fn report(event: Event) {
    if let Some(events) = &*EVENTS.lock().unwrap_or_else(PoisonError::into_inner) {
        let _ = events.unbounded_send(event);
    }
}

fn run(commands: &Receiver<Command>, finished: &Sender<Command>) {
    let mut engine: Option<Tts> = None;
    // The utterance being spoken: the engine's name for it, and its ticket.
    let mut current: Option<(String, u64)> = None;
    while let Ok(command) = commands.recv() {
        match command {
            Command::Finished(name) => {
                // What was stopped may still report its end.
                if current.as_ref().is_some_and(|(n, _)| *n == name)
                    && let Some((_, ticket)) = current.take()
                {
                    report(Event::Ended(ticket));
                }
            }
            Command::Stop => {
                if current.take().is_some()
                    && let Some(engine) = &mut engine
                    && let Err(error) = engine.stop()
                {
                    tracing::warn!(%error, "could not stop speaking");
                }
            }
            Command::Prepare | Command::Speak(_) => {
                if engine.is_none() {
                    match start(finished) {
                        Ok(started) => engine = Some(started),
                        Err(error) => {
                            tracing::warn!(%error, "no speech engine");
                            // Only a wish to hear something needs an answer.
                            if matches!(command, Command::Speak(_)) {
                                report(Event::Failed(missing().into()));
                            }
                            continue;
                        }
                    }
                }
                if let Command::Speak(utterance) = command
                    && let Some(engine) = &mut engine
                {
                    if current.take().is_some() {
                        let _ = engine.stop();
                    }
                    match say(engine, &utterance) {
                        Ok(name) => current = Some((name, utterance.ticket)),
                        Err(error) => {
                            tracing::warn!(%error, "could not speak");
                            report(Event::Failed("The system could not speak this.".into()));
                        }
                    }
                }
            }
        }
    }
}

fn missing() -> &'static str {
    if cfg!(target_os = "linux") {
        "Read Aloud needs Speech Dispatcher. Install the speech-dispatcher package and try again."
    } else {
        "This system has no speech engine."
    }
}

fn start(finished: &Sender<Command>) -> Result<Tts, tts::Error> {
    let engine = Tts::default()?;
    let finished = finished.clone();
    engine.on_utterance_end(Some(Box::new(move |id| {
        let _ = finished.send(Command::Finished(format!("{id:?}")));
    })))?;
    let voices = engine
        .voices()?
        .into_iter()
        .map(|v| Voice {
            id: v.id(),
            label: format!("{} ({})", v.name(), v.language().as_str()),
            language: v.language().as_str().to_owned(),
        })
        .collect();
    let _ = VOICES.set(voices);
    report(Event::Ready);
    Ok(engine)
}

/// Speaks, and returns the engine's name for the utterance.
fn say(engine: &mut Tts, utterance: &Utterance) -> Result<String, tts::Error> {
    if let Some(wanted) = &utterance.voice {
        let voices = engine.voices()?;
        let exact = voices.iter().find(|v| v.id() == *wanted);
        if let Some(voice) = exact.or_else(|| voices.iter().find(|v| same_person(&v.id(), wanted)))
        {
            engine.set_voice(voice)?;
        }
    }
    engine.set_rate(rate(utterance.speed))?;
    let (quiet, loud) = (engine.min_volume(), engine.max_volume());
    engine.set_volume(quiet + (loud - quiet) * utterance.volume.clamp(0.0, 1.0))?;
    let id = engine.speak(utterance.text.as_str(), false)?;
    Ok(id.map(|id| format!("{id:?}")).unwrap_or_default())
}

/// The system's number for a speed.
fn rate(speed: f32) -> f32 {
    if cfg!(target_os = "macos") {
        // Measured: Apple's scale is far from even.
        const RATES: [(f32, f32); 6] = [
            (0.75, 0.2),
            (1.0, 0.5),
            (1.25, 0.533),
            (1.5, 0.567),
            (1.75, 0.607),
            (2.0, 0.65),
        ];
        let speed = speed.clamp(RATES[0].0, RATES[5].0);
        let next = RATES
            .iter()
            .position(|(s, _)| *s >= speed)
            .unwrap_or(5)
            .max(1);
        let ((s0, r0), (s1, r1)) = (RATES[next - 1], RATES[next]);
        r0 + (r1 - r0) * (speed - s0) / (s1 - s0)
    } else if cfg!(target_os = "linux") {
        // From -100 to 100, with about 170 words a minute in the middle.
        let slope = if speed < 1.0 { 190.0 } else { 77.0 };
        ((speed - 1.0) * slope).clamp(-100.0, 100.0)
    } else {
        speed.clamp(0.5, 6.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(id: &str, language: &str) -> Voice {
        Voice {
            id: id.into(),
            label: id.into(),
            language: language.into(),
        }
    }

    #[test]
    fn the_best_voices_for_a_language_come_first() {
        let voices = [
            voice("com.apple.eloquence.en-US.Eddy", "en-US"),
            voice("com.apple.speech.synthesis.voice.Bells", "en-US"),
            voice("com.apple.voice.compact.en-US.Samantha", "en-US"),
            voice("com.apple.voice.compact.fr-FR.Thomas", "fr-FR"),
            voice("com.apple.voice.compact.en-GB.Daniel", "en-GB"),
            voice("com.apple.voice.enhanced.en-AU.Karen", "en-AU"),
        ];
        let names = |language| {
            choose(&voices, language)
                .into_iter()
                .map(|v| v.id.rsplit('.').next().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Some("en-GB")),
            ["Karen", "Daniel", "Samantha", "Eddy"]
        );
        assert_eq!(names(Some("eng")), ["Karen", "Samantha", "Daniel", "Eddy"]);
        assert_eq!(names(Some("fr")), ["Thomas"]);
        assert!(names(Some("la")).is_empty());
        assert_eq!(names(None).len(), 5);
    }

    #[test]
    fn a_chosen_voice_survives_an_upgrade() {
        let voices = [
            voice("com.apple.voice.compact.en-US.Samantha", "en-US"),
            voice("com.apple.voice.compact.en-GB.Daniel", "en-GB"),
        ];
        let voices: Vec<&Voice> = voices.iter().collect();
        let found = |id| find(&voices, id).map(|v| v.id.rsplit('.').next().unwrap());
        assert_eq!(
            found("com.apple.voice.super-compact.en-GB.Daniel"),
            Some("Daniel")
        );
        assert_eq!(
            found("com.apple.voice.compact.en-US.Samantha"),
            Some("Samantha")
        );
        assert_eq!(found("com.apple.voice.compact.en-US.Daniel"), None);
        assert_eq!(found("Zira"), None);
    }

    #[test]
    fn faster_speeds_have_higher_rates() {
        let rates: Vec<f32> = folio_core::SpeechSettings::SPEEDS
            .into_iter()
            .map(rate)
            .collect();
        assert!(rates.windows(2).all(|w| w[0] < w[1]), "{rates:?}");
    }
}
