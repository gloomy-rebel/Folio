//! Converts sound to the sample rate of the loudspeaker.

use crate::decode::Frame;

/// Width of the filter to each side, in samples of the lower rate.
const LOBES: usize = 16;
/// Filter values kept per lobe.
const STEPS: usize = 256;

/// A windowed-sinc sample rate converter.
#[derive(Debug)]
pub struct Resample {
    /// Input frames per output frame.
    step: f64,
    /// Share of the input's frequencies that are kept.
    cut: f64,
    /// Input frames needed to each side.
    side: usize,
    /// Position of the next output frame in `input`.
    at: f64,
    input: Vec<Frame>,
    filter: Vec<f32>,
}

impl Resample {
    /// From one sample rate to another.
    pub fn new(from: u32, to: u32) -> Self {
        let step = f64::from(from) / f64::from(to);
        let cut = (1.0 / step).min(1.0) * 0.96;
        let filter = (0..=LOBES * STEPS + 1)
            .map(|i| {
                let x = i as f64 / STEPS as f64;
                if x >= LOBES as f64 {
                    return 0.0;
                }
                let angle = std::f64::consts::PI * x;
                let sinc = if i == 0 { 1.0 } else { angle.sin() / angle };
                // Blackman window.
                let w = angle / LOBES as f64;
                #[allow(clippy::cast_possible_truncation)]
                let value = (sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos())) as f32;
                value
            })
            .collect();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let side = (LOBES as f64 / cut).ceil() as usize;
        Self {
            step,
            cut,
            side,
            at: side as f64,
            input: vec![[0.0; 2]; side],
            filter,
        }
    }

    /// Converts `sound`, adding to `out` what is complete.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn process(&mut self, sound: &[Frame], out: &mut Vec<Frame>) {
        if (self.step - 1.0).abs() < f64::EPSILON {
            out.extend_from_slice(sound);
            return;
        }
        self.input.extend_from_slice(sound);
        while self.at as usize + self.side < self.input.len() {
            let middle = self.at as usize;
            let mut sum = [0.0_f32; 2];
            for (i, frame) in self.input[middle + 1 - self.side..=middle + self.side]
                .iter()
                .enumerate()
            {
                let distance = (self.at - (middle + 1 - self.side + i) as f64).abs() * self.cut;
                let place = distance * STEPS as f64;
                let index = (place as usize).min(LOBES * STEPS);
                let (a, b) = (self.filter[index], self.filter[index + 1]);
                let weight = a + (b - a) * (place - index as f64) as f32;
                sum[0] += frame[0] * weight;
                sum[1] += frame[1] * weight;
            }
            out.push(sum.map(|v| v * self.cut as f32));
            self.at += self.step;
        }
        let done = (self.at as usize).saturating_sub(self.side);
        self.input.drain(..done);
        self.at -= done as f64;
    }

    /// Adds what is still held back, at the end of the sound.
    pub fn finish(&mut self, out: &mut Vec<Frame>) {
        self.process(&vec![[0.0; 2]; self.side], out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pitch, tone};

    #[test]
    fn pitch_level_and_length_stay() {
        for (from, to) in [
            (22_050, 48_000),
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
        ] {
            let sound = tone(440.0, from, 1.0);
            let mut resample = Resample::new(from, to);
            let mut out = Vec::new();
            // In uneven pieces, as decoders deliver them.
            for part in sound.chunks(777) {
                resample.process(part, &mut out);
            }
            resample.finish(&mut out);
            assert!(
                out.len().abs_diff(to as usize) < 40,
                "{from}: {}",
                out.len()
            );
            assert!((pitch(&out, to) - 440.0).abs() < 3.0);
            let level = |s: &[Frame]| s.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
            let middle = &out[out.len() / 4..out.len() / 2];
            assert!((level(middle) - level(&sound)).abs() < 0.01, "{from}");
        }
    }

    #[test]
    fn tones_too_high_for_the_output_disappear() {
        let mut out = Vec::new();
        Resample::new(96_000, 44_100).process(&tone(30_000.0, 96_000, 0.5), &mut out);
        let loudest = out[500..].iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(loudest < 0.002, "{loudest}");
    }
}
