//! Plays speech faster or slower without changing its pitch.
//!
//! Overlapping pieces of the sound are put together closer or farther apart than they
//! were. Each piece is taken from where it continues the one before it best, so that the
//! waves line up (waveform similarity overlap-add, WSOLA).

use crate::decode::Frame;

/// A changer of speed for one continuous sound.
#[derive(Debug)]
pub struct Stretch {
    speed: f64,
    /// Output frames per piece; pieces are twice as long and overlap by half.
    hop: usize,
    /// How far a piece may be taken from its exact place.
    reach: usize,
    fade: Vec<f32>,
    input: Vec<Frame>,
    /// The input as one channel, for comparing.
    mono: Vec<f32>,
    /// Input frames dropped before `input`.
    dropped: usize,
    /// Exact place of the next piece in the whole input.
    place: f64,
    /// Where the previous piece would continue, in the whole input.
    follow: Option<usize>,
}

impl Stretch {
    /// For sound with `rate` frames a second.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn new(rate: u32, speed: f32) -> Self {
        let frames = |seconds: f64| (f64::from(rate) * seconds) as usize;
        let hop = frames(0.016).max(16);
        let fade = (0..hop)
            .map(|i| {
                let angle = std::f64::consts::PI * (i as f64 + 0.5) / hop as f64;
                (0.5 - 0.5 * angle.cos()) as f32
            })
            .collect();
        Self {
            speed: f64::from(speed),
            hop,
            reach: frames(0.010),
            fade,
            input: Vec::new(),
            mono: Vec::new(),
            dropped: 0,
            place: 0.0,
            follow: None,
        }
    }

    /// Adds sound to work on.
    pub fn push(&mut self, sound: &[Frame]) {
        self.input.extend_from_slice(sound);
        self.mono.extend(sound.iter().map(|f| f[0] + f[1]));
    }

    /// Adds silence behind the last sound, so that all of it can be pulled.
    pub fn finish(&mut self) {
        self.push(&vec![[0.0; 2]; 2 * self.hop + self.reach]);
    }

    /// The next piece of sound and the input frame it stands for, if there is enough
    /// input for it.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn pull(&mut self, out: &mut Vec<Frame>) -> Option<usize> {
        let exact = self.place.round() as usize;
        let needed = exact.max(self.follow.unwrap_or(0)) + 2 * self.hop + self.reach;
        if needed > self.dropped + self.input.len() {
            return None;
        }
        let Some(follow) = self.follow else {
            // The first half piece has nothing to fade from.
            out.extend_from_slice(&self.input[..self.hop]);
            self.follow = Some(self.hop);
            self.place = self.hop as f64 * self.speed;
            return Some(0);
        };
        let start = self.closest(exact, follow);
        let old = &self.input[follow - self.dropped..][..self.hop];
        let new = &self.input[start - self.dropped..][..self.hop];
        out.extend(
            old.iter()
                .zip(new)
                .zip(&self.fade)
                .map(|((a, b), w)| [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w]),
        );
        self.follow = Some(start + self.hop);
        self.place += self.hop as f64 * self.speed;

        let next = (self.place as usize).saturating_sub(self.reach);
        let done = next.min(start + self.hop).saturating_sub(self.dropped);
        // Moving the rest is only worth it now and then.
        if done > 16 * self.hop {
            self.input.drain(..done);
            self.mono.drain(..done);
            self.dropped += done;
        }
        Some(exact)
    }

    /// The start near `exact` whose sound is most like the one at `follow`.
    fn closest(&self, exact: usize, follow: usize) -> usize {
        if exact == follow {
            return exact;
        }
        let model = &self.mono[follow - self.dropped..][..self.hop];
        let first = exact.saturating_sub(self.reach).max(self.dropped);
        let last = exact + self.reach;
        let likeness = |start: usize, every: usize| {
            let piece = &self.mono[start - self.dropped..][..self.hop];
            let (mut same, mut energy) = (0.0_f32, 1e-6_f32);
            for (a, b) in model.iter().zip(piece).step_by(every) {
                same += a * b;
                energy += b * b;
            }
            same / energy.sqrt()
        };
        let best = |range: &mut dyn Iterator<Item = usize>, every| {
            range
                .map(|start| (start, likeness(start, every)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(exact, |(start, _)| start)
        };
        // Roughly first, then exactly around the best place.
        let rough = best(&mut (first..=last).step_by(4), 4);
        best(
            &mut (rough.saturating_sub(4).max(first)..=(rough + 4).min(last)),
            1,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pitch, tone};

    fn stretched(sound: &[Frame], rate: u32, speed: f32) -> (Vec<Frame>, usize) {
        let mut stretch = Stretch::new(rate, speed);
        let (mut out, mut last) = (Vec::new(), 0);
        for part in sound.chunks(1000) {
            stretch.push(part);
            while let Some(at) = stretch.pull(&mut out) {
                last = at;
            }
        }
        stretch.finish();
        while let Some(at) = stretch.pull(&mut out) {
            last = at;
        }
        (out, last)
    }

    #[test]
    fn speed_changes_the_length_but_not_the_pitch() {
        let sound = tone(180.0, 44_100, 2.0);
        for speed in [0.5, 0.75, 1.25, 1.5, 2.0, 3.0] {
            let (out, last) = stretched(&sound, 44_100, speed);
            let length = out.len() as f64 / 44_100.0 * f64::from(speed);
            assert!((length - 2.0).abs() < 0.2, "{speed}: {length}");
            let middle = &out[out.len() / 4..out.len() * 3 / 4];
            let heard = pitch(middle, 44_100);
            assert!((heard - 180.0).abs() < 4.0, "{speed}: {heard} Hz");
            // Waves that do not line up would leave jumps or holes.
            let steepest = middle
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).abs())
                .fold(0.0, f32::max);
            assert!(steepest < 0.5 * 0.0257 * 1.6, "{speed}: {steepest}");
            let loudest = middle.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
            assert!((loudest - 0.5).abs() < 0.03, "{speed}: {loudest}");
            assert!(last > 44_100 * 19 / 10, "the end is reached: {last}");
        }
    }

    #[test]
    fn normal_speed_leaves_the_sound_alone() {
        let sound = tone(523.0, 22_050, 1.0);
        let (out, _) = stretched(&sound, 22_050, 1.0);
        assert!(out.len() > 22_000);
        for (a, b) in sound.iter().zip(&out) {
            assert!((a[0] - b[0]).abs() < 1e-5);
        }
    }
}
