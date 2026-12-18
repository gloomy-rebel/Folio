//! Plays the files of an audiobook one after the other.
//!
//! A thread of its own decodes a little ahead into a queue, and the loudspeaker's thread
//! takes the sound out of it ([`Feed`]). Everything else only leaves wishes in the
//! shared state, so no call ever waits for a file or a device.

use std::collections::VecDeque;
use std::num::NonZero;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rodio::{DeviceSinkBuilder, MixerDeviceSink};

use crate::decode::{Decoder, Error, Frame};
use crate::resample::Resample;
use crate::stretch::Stretch;

/// Seconds of sound decoded ahead.
const AHEAD: f64 = 0.5;
/// A paused player lets go of the loudspeaker after this long.
const IDLE: Duration = Duration::from_secs(4);
/// How long sound takes to appear and disappear, so that it does not click.
const RAMP: f32 = 0.015;

/// One file of an audiobook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Where it is.
    pub path: PathBuf,
    /// How long it plays.
    pub duration: Duration,
}

/// What a player is doing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// The time played in the whole book.
    pub position: Duration,
    /// Whether it plays, or will as soon as the file and the loudspeaker are ready.
    pub playing: bool,
    /// The end of the book was reached.
    pub ended: bool,
    /// It stopped at the place set with [`Player::stop_at`].
    pub stopped: bool,
    /// Why it stopped, if something went wrong.
    pub error: Option<Error>,
}

struct Chunk {
    sound: Vec<Frame>,
    at: Duration,
    /// What follows it.
    then: Then,
}

#[derive(Clone, Copy, PartialEq)]
enum Then {
    More,
    Stop,
    End,
}

struct State {
    queue: VecDeque<Chunk>,
    /// A place to go to, not done yet.
    seek: Option<Duration>,
    /// Counts the places gone to: older sound is not played any more.
    generation: u64,
    /// Nothing more to decode until the next seek.
    done: bool,
    speed: f32,
    stop_at: Option<Duration>,
    status: Status,
    device_lost: bool,
    quit: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    generation: AtomicU64,
    playing: AtomicBool,
    /// Loudness from 0 to 1, as bits.
    volume: AtomicU32,
    /// A second volume, for fading out.
    fade: AtomicU32,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_playing(&self, state: &mut State, playing: bool) {
        state.status.playing = playing;
        self.playing.store(playing, Relaxed);
        self.changed.notify_all();
    }

    fn go_to(&self, state: &mut State, to: Duration) {
        state.generation += 1;
        self.generation.store(state.generation, Relaxed);
        state.queue.clear();
        state.seek = Some(to);
        state.done = false;
        state.status.position = to;
        state.status.ended = false;
        state.status.stopped = false;
        self.changed.notify_all();
    }

    fn fail(&self, error: Error) {
        tracing::warn!(%error, "playback stopped");
        let mut state = self.lock();
        state.status.error = Some(error);
        self.set_playing(&mut state, false);
    }
}

/// Plays an audiobook. Dropping it ends the playback.
pub struct Player {
    shared: Arc<Shared>,
    total: Duration,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

impl Player {
    /// A player paused at `position`.
    pub fn new(tracks: Vec<Track>, position: Duration, speed: f32, volume: f32) -> Self {
        Self::with_output(tracks, position, speed, volume, Output::default())
    }

    fn with_output(
        tracks: Vec<Track>,
        position: Duration,
        speed: f32,
        volume: f32,
        output: Output,
    ) -> Self {
        let total = tracks.iter().map(|t| t.duration).sum();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                queue: VecDeque::new(),
                seek: Some(position),
                generation: 0,
                done: false,
                speed,
                stop_at: None,
                status: Status {
                    position,
                    ..Status::default()
                },
                device_lost: false,
                quit: false,
            }),
            changed: Condvar::new(),
            generation: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            volume: AtomicU32::new(volume.to_bits()),
            fade: AtomicU32::new(1.0_f32.to_bits()),
        });
        let worker = Worker {
            shared: Arc::clone(&shared),
            tracks,
            output,
            source: None,
            idle: None,
        };
        std::thread::Builder::new()
            .name("folio-audio".into())
            .spawn(move || worker.run())
            .map_err(|e| tracing::error!(error = %e, "no thread for playback"))
            .ok();
        Self { shared, total }
    }

    /// What it is doing now.
    pub fn status(&self) -> Status {
        self.shared.lock().status.clone()
    }

    /// Starts or continues, from the beginning if the end was reached.
    pub fn play(&self) {
        let mut state = self.shared.lock();
        state.status.error = None;
        if state.status.ended {
            self.shared.go_to(&mut state, Duration::ZERO);
        } else if state.status.stopped {
            state.stop_at = None;
            let position = state.status.position;
            self.shared.go_to(&mut state, position);
        }
        self.shared.set_playing(&mut state, true);
    }

    /// Pauses.
    pub fn pause(&self) {
        let mut state = self.shared.lock();
        self.shared.set_playing(&mut state, false);
    }

    /// Goes to a time in the whole book.
    pub fn seek(&self, to: Duration) {
        let mut state = self.shared.lock();
        self.shared.go_to(&mut state, to.min(self.total));
    }

    /// Sets how fast it plays; 1 is normal.
    pub fn set_speed(&self, speed: f32) {
        let mut state = self.shared.lock();
        if (state.speed - speed).abs() > f32::EPSILON {
            state.speed = speed;
            self.again(&mut state);
        }
    }

    /// Stops at a time, such as the end of the chapter.
    pub fn stop_at(&self, at: Option<Duration>) {
        let mut state = self.shared.lock();
        if state.stop_at != at {
            state.stop_at = at;
            self.again(&mut state);
        }
    }

    /// Decodes again from where it is, with other settings.
    fn again(&self, state: &mut State) {
        if !state.status.ended && !state.status.stopped {
            let position = state.status.position;
            self.shared.go_to(state, position);
        }
    }

    /// Sets the loudness from 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        self.shared.volume.store(volume.to_bits(), Relaxed);
    }

    /// Makes it quieter for a while, such as before it stops by itself.
    pub fn set_fade(&self, fade: f32) {
        self.shared.fade.store(fade.to_bits(), Relaxed);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.changed.notify_all();
    }
}

/// Where the sound goes.
#[derive(Default)]
struct Output {
    device: Option<MixerDeviceSink>,
    rate: Option<u32>,
    /// Tests listen themselves.
    manual: bool,
}

impl Output {
    fn open(&mut self, shared: &Arc<Shared>) -> Result<(), Error> {
        let lost = Arc::clone(shared);
        let device = DeviceSinkBuilder::from_default_device()
            .map(|builder| {
                builder.with_error_callback(move |error: rodio::cpal::Error| {
                    if error.kind() != rodio::cpal::ErrorKind::Xrun {
                        tracing::info!(%error, "sound output lost");
                        lost.lock().device_lost = true;
                        lost.changed.notify_all();
                    }
                })
            })
            .and_then(|builder| builder.open_sink_or_fallback());
        let mut device = device.map_err(|error| {
            tracing::warn!(%error, "no sound output");
            Error::NoOutput
        })?;
        device.log_on_drop(false);
        let rate = device.config().sample_rate();
        device.mixer().add(Feed::new(Arc::clone(shared), rate));
        self.rate = Some(rate.get());
        self.device = Some(device);
        Ok(())
    }

    fn is_open(&self) -> bool {
        self.manual || self.device.is_some()
    }
}

/// A file being decoded.
struct Source {
    track: usize,
    /// When the file starts and ends in the whole book.
    start: Duration,
    end: Duration,
    decoder: Decoder,
    /// Turns the file's sample rate into the output's; made when sound arrives.
    resample: Option<(u32, Resample)>,
    stretch: Stretch,
    /// The book time of the first frame given to `stretch`.
    from: Option<Duration>,
    /// Nothing is left in the file.
    drained: bool,
}

struct Worker {
    shared: Arc<Shared>,
    tracks: Vec<Track>,
    output: Output,
    source: Option<Source>,
    /// Since when it is paused with the loudspeaker open.
    idle: Option<Instant>,
}

enum Work {
    Open,
    Close,
    Seek(Duration),
    Decode,
}

impl Worker {
    fn run(mut self) {
        while let Some(work) = self.next_work() {
            let result = match work {
                Work::Open => {
                    let before = self.output.rate;
                    let opened = self.output.open(&self.shared);
                    if opened.is_ok() && before != self.output.rate {
                        let mut state = self.shared.lock();
                        if state.seek.is_none() && !state.status.ended {
                            let position = state.status.position;
                            self.shared.go_to(&mut state, position);
                        }
                    }
                    opened
                }
                Work::Close => {
                    self.output.device = None;
                    Ok(())
                }
                Work::Seek(to) => self.seek(to),
                Work::Decode => self.decode(),
            };
            if let Err(error) = result {
                self.shared.fail(error);
            }
        }
    }

    /// Waits for something to do; `None` to quit.
    fn next_work(&mut self) -> Option<Work> {
        let mut state = self.shared.lock();
        loop {
            if state.quit {
                return None;
            }
            if std::mem::take(&mut state.device_lost) {
                return Some(Work::Close);
            }
            if state.status.playing {
                self.idle = None;
                if !self.output.is_open() {
                    return Some(Work::Open);
                }
                if let Some(to) = state.seek.take() {
                    return Some(Work::Seek(to));
                }
                if let Some(rate) = self.output.rate {
                    let queued: usize = state.queue.iter().map(|c| c.sound.len()).sum();
                    let full = queued as f64 > AHEAD * f64::from(rate);
                    if !state.done && !full {
                        return Some(Work::Decode);
                    }
                }
            } else if self.output.device.is_some() {
                let since = *self.idle.get_or_insert_with(Instant::now);
                let Some(left) = IDLE.checked_sub(since.elapsed()) else {
                    self.idle = None;
                    return Some(Work::Close);
                };
                state = self
                    .shared
                    .changed
                    .wait_timeout(state, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
                continue;
            }
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Prepares a file to play from a time in it.
    fn source(&mut self, track: usize, start: Duration, at: Duration) -> Result<Source, Error> {
        let Track { path, duration } = &self.tracks[track];
        let reused = self.source.take().filter(|s| s.track == track);
        let mut decoder = match reused {
            Some(source) => source.decoder,
            None => Decoder::open(path)?,
        };
        decoder.seek(at)?;
        let speed = self.shared.lock().speed;
        Ok(Source {
            track,
            start,
            end: start + *duration,
            decoder,
            resample: None,
            stretch: Stretch::new(self.output.rate.unwrap_or(48_000), speed),
            from: None,
            drained: false,
        })
    }

    fn seek(&mut self, to: Duration) -> Result<(), Error> {
        let mut start = Duration::ZERO;
        for track in 0..self.tracks.len() {
            let end = start + self.tracks[track].duration;
            if to < end {
                self.source = Some(self.source(track, start, to.saturating_sub(start))?);
                return Ok(());
            }
            start = end;
        }
        self.source = None;
        Ok(())
    }

    /// Decodes some more sound into the queue.
    fn decode(&mut self) -> Result<(), Error> {
        let (generation, stop_at) = {
            let state = self.shared.lock();
            (state.generation, state.stop_at)
        };
        let rate = self.output.rate.unwrap_or(48_000);
        let mut chunk = Chunk {
            sound: Vec::new(),
            at: Duration::ZERO,
            then: Then::More,
        };
        match &mut self.source {
            None => chunk.then = Then::End,
            Some(source) => {
                if let Some(at) = source.pull(rate, &mut chunk.sound)? {
                    chunk.at = at;
                    if stop_at.is_some_and(|stop| at >= stop) {
                        chunk.sound.clear();
                        chunk.then = Then::Stop;
                    }
                } else {
                    let (next, end) = (source.track + 1, source.end);
                    if next < self.tracks.len() {
                        self.source = Some(self.source(next, end, Duration::ZERO)?);
                        return Ok(());
                    }
                    chunk.then = Then::End;
                }
            }
        }
        let mut state = self.shared.lock();
        if state.generation == generation {
            state.done = chunk.then != Then::More;
            state.queue.push_back(chunk);
        }
        Ok(())
    }
}

impl Source {
    /// Adds the next piece of sound to `out` and returns its time in the book.
    fn pull(&mut self, rate: u32, out: &mut Vec<Frame>) -> Result<Option<Duration>, Error> {
        loop {
            if let Some(frame) = self.stretch.pull(out) {
                let played = Duration::from_secs_f64(frame as f64 / f64::from(rate));
                let at = self.from.unwrap_or(self.start) + played;
                return Ok(Some(at.min(self.end)));
            }
            if self.drained {
                return Ok(None);
            }
            let mut sound = Vec::new();
            let mut ready = Vec::new();
            if let Some(at) = self.decoder.next(&mut sound)? {
                self.from.get_or_insert(self.start + at);
                let from = self.decoder.rate();
                if self.resample.as_ref().is_none_or(|(r, _)| *r != from) {
                    if let Some((_, old)) = &mut self.resample {
                        old.finish(&mut ready);
                    }
                    self.resample = Some((from, Resample::new(from, rate)));
                }
                if let Some((_, resample)) = &mut self.resample {
                    resample.process(&sound, &mut ready);
                }
                self.stretch.push(&ready);
            } else {
                if let Some((_, resample)) = &mut self.resample {
                    resample.finish(&mut ready);
                }
                self.stretch.push(&ready);
                self.stretch.finish();
                self.drained = true;
            }
        }
    }
}

/// Takes the sound out of the queue, for the loudspeaker.
struct Feed {
    shared: Arc<Shared>,
    rate: NonZero<u32>,
    chunk: Option<Chunk>,
    next: usize,
    generation: u64,
    gain: f32,
    target: f32,
    step: f32,
    /// Frames until the wishes are looked at again.
    check: u32,
    right: Option<f32>,
}

impl Feed {
    fn new(shared: Arc<Shared>, rate: NonZero<u32>) -> Self {
        Self {
            shared,
            rate,
            chunk: None,
            next: 0,
            generation: 0,
            gain: 0.0,
            target: 0.0,
            #[allow(clippy::cast_precision_loss)]
            step: 1.0 / (RAMP * rate.get() as f32),
            check: 0,
            right: None,
        }
    }

    fn look(&mut self) {
        let volume = |v: &AtomicU32| f32::from_bits(v.load(Relaxed)).clamp(0.0, 1.0);
        self.target = if self.shared.playing.load(Relaxed) {
            // Loudness is heard on a curve.
            volume(&self.shared.volume).powi(2) * volume(&self.shared.fade)
        } else {
            0.0
        };
        let generation = self.shared.generation.load(Relaxed);
        if generation != self.generation {
            self.generation = generation;
            self.chunk = None;
            self.gain = 0.0;
        }
    }

    fn take(&mut self) -> Option<Frame> {
        loop {
            if let Some(chunk) = &self.chunk {
                if let Some(frame) = chunk.sound.get(self.next) {
                    self.next += 1;
                    return Some(*frame);
                }
                let then = chunk.then;
                self.chunk = None;
                if then != Then::More {
                    let mut state = self.shared.lock();
                    if state.generation == self.generation {
                        state.status.ended = then == Then::End;
                        state.status.stopped = then == Then::Stop;
                        self.shared.set_playing(&mut state, false);
                    }
                    return None;
                }
            }
            let mut state = self.shared.lock();
            if state.generation != self.generation {
                return None;
            }
            let chunk = state.queue.pop_front()?;
            self.shared.changed.notify_all();
            if !chunk.sound.is_empty() {
                state.status.position = chunk.at;
            }
            self.next = 0;
            self.chunk = Some(chunk);
        }
    }
}

impl Iterator for Feed {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        if self.check == 0 {
            self.check = 64;
            self.look();
        }
        self.check -= 1;
        self.gain += (self.target - self.gain).clamp(-self.step, self.step);
        let silent = self.gain <= 0.0 && !self.shared.playing.load(Relaxed);
        let [left, right] = if silent {
            [0.0; 2]
        } else {
            self.take().unwrap_or_default().map(|v| v * self.gain)
        };
        self.right = Some(right);
        Some(left)
    }
}

impl rodio::Source for Feed {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        const { NonZero::new(2).unwrap() }
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pitch;

    const RATE: u32 = 48_000;

    /// A book of the rising test sound, in several files and formats of 6 seconds.
    fn book(files: &[&str], at: f64, speed: f32) -> (Player, Feed) {
        let tracks = files
            .iter()
            .map(|name| Track {
                path: std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/sounds")
                    .join(name),
                duration: Duration::from_secs(6),
            })
            .collect();
        let output = Output {
            device: None,
            rate: Some(RATE),
            manual: true,
        };
        let at = Duration::from_secs_f64(at);
        let player = Player::with_output(tracks, at, speed, 1.0, output);
        let feed = Feed::new(Arc::clone(&player.shared), NonZero::new(RATE).unwrap());
        (player, feed)
    }

    /// Listens for some time, waiting for the decoder where a loudspeaker would not.
    fn listen(player: &Player, feed: &mut Feed, seconds: f64) -> Vec<Frame> {
        let mut heard = Vec::new();
        while heard.len() < (seconds * f64::from(RATE)) as usize {
            if feed.check == 0 && feed.right.is_none() {
                let mut patience = 2000;
                loop {
                    let state = player.shared.lock();
                    if !state.status.playing || state.done || state.queue.len() > 2 {
                        break;
                    }
                    drop(state);
                    patience -= 1;
                    assert!(patience > 0, "the decoder is stuck");
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            let left = feed.next().unwrap();
            heard.push([left, feed.next().unwrap()]);
        }
        heard
    }

    fn second_of(sound: &[Frame]) -> f64 {
        (pitch(sound, RATE) - 300.0) / 100.0
    }

    fn at(player: &Player) -> f64 {
        player.status().position.as_secs_f64()
    }

    #[test]
    fn plays_pauses_and_seeks() {
        let (player, mut feed) = book(&["rise.m4b"], 1.0, 1.0);
        let silence = listen(&player, &mut feed, 0.1);
        assert!(silence.iter().all(|f| f[0] == 0.0), "it starts paused");
        player.play();
        listen(&player, &mut feed, 0.1);
        let sound = listen(&player, &mut feed, 0.2);
        assert!((second_of(&sound) - 1.2).abs() < 0.1);
        assert!((at(&player) - 1.3).abs() < 0.05, "{}", at(&player));

        player.pause();
        let last = listen(&player, &mut feed, 0.2);
        assert!(last[last.len() / 2..].iter().all(|f| f[0] == 0.0));
        let paused = at(&player);
        listen(&player, &mut feed, 0.2);
        assert!((at(&player) - paused).abs() < 1e-9, "nothing is lost");

        player.seek(Duration::from_secs(4));
        assert!((at(&player) - 4.0).abs() < 1e-9, "known at once");
        player.play();
        listen(&player, &mut feed, 0.1);
        let sound = listen(&player, &mut feed, 0.2);
        assert!((second_of(&sound) - 4.2).abs() < 0.1);
    }

    #[test]
    fn files_follow_each_other_whatever_their_format() {
        // 44.1, 22.05 and 44.1 kHz.
        let (player, mut feed) = book(&["rise.mp3", "rise-he.m4a", "rise.flac"], 5.5, 1.0);
        player.play();
        listen(&player, &mut feed, 1.5);
        let sound = listen(&player, &mut feed, 0.2);
        let second = second_of(&sound);
        assert!((second - 1.1).abs() < 0.25, "in the second file: {second}");
        assert!((at(&player) - 7.2).abs() < 0.25, "{}", at(&player));
        player.seek(Duration::from_secs_f64(17.5));
        listen(&player, &mut feed, 1.0);
        let status = player.status();
        assert!(status.ended && !status.playing, "{status:?}");
        // Playing again starts over.
        player.play();
        listen(&player, &mut feed, 0.3);
        assert!(at(&player) < 0.5);
    }

    #[test]
    fn speed_changes_while_playing() {
        let (player, mut feed) = book(&["rise.m4b"], 0.0, 1.0);
        player.play();
        listen(&player, &mut feed, 0.5);
        player.set_speed(2.0);
        listen(&player, &mut feed, 1.0);
        let here = at(&player);
        assert!((here - 2.5).abs() < 0.1, "{here}");
        let sound = listen(&player, &mut feed, 0.1);
        assert!((second_of(&sound) - 2.6).abs() < 0.2, "the pitch is right");
    }

    #[test]
    fn it_stops_where_asked_and_goes_on_from_there() {
        let (player, mut feed) = book(&["rise.m4b"], 1.0, 1.0);
        player.play();
        listen(&player, &mut feed, 0.1);
        player.stop_at(Some(Duration::from_secs(2)));
        listen(&player, &mut feed, 1.5);
        let status = player.status();
        assert!(status.stopped && !status.playing && !status.ended);
        assert!((at(&player) - 2.0).abs() < 0.05);
        player.play();
        listen(&player, &mut feed, 0.5);
        assert!((at(&player) - 2.5).abs() < 0.05);
    }

    #[test]
    fn volume_changes_without_clicks() {
        let (player, mut feed) = book(&["rise.flac"], 0.0, 1.0);
        player.play();
        let mut sound = listen(&player, &mut feed, 0.2);
        player.set_volume(0.5);
        sound.extend(listen(&player, &mut feed, 0.2));
        player.set_fade(0.0);
        sound.extend(listen(&player, &mut feed, 0.2));
        let loudest = |part: &[Frame]| part.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        let n = sound.len() / 3;
        let full = loudest(&sound[n / 2..n]);
        assert!((loudest(&sound[n * 3 / 2..n * 2]) / full - 0.25).abs() < 0.02);
        assert!(loudest(&sound[n * 5 / 2..]) < 1e-6);
        let steepest = sound
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs())
            .fold(0.0, f32::max);
        assert!(steepest < 0.04, "{steepest}");
        assert!(player.status().playing, "fading does not pause");
    }

    #[test]
    fn problems_are_reported() {
        let (player, mut feed) = book(&["missing.mp3"], 0.0, 1.0);
        player.play();
        let mut patience = 2000;
        while player.status().error.is_none() && patience > 0 {
            feed.next();
            patience -= 1;
            std::thread::sleep(Duration::from_millis(1));
        }
        let status = player.status();
        assert!(matches!(status.error, Some(Error::File(_))), "{status:?}");
        assert!(!status.playing);
    }
}
