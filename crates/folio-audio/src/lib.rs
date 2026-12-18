//! Audiobook playback: decoding, changing the speed without the pitch, and sound output.

#![cfg_attr(test, allow(clippy::cast_possible_truncation, clippy::cast_sign_loss))]

mod decode;
mod player;
mod resample;
mod stretch;

pub use decode::{Decoder, Error, Frame};
pub use player::{Player, Status, Track};

/// A test sound: a sine wave at half the full level.
#[cfg(test)]
fn tone(pitch: f64, rate: u32, seconds: f64) -> Vec<Frame> {
    (0..(f64::from(rate) * seconds) as usize)
        .map(|i| {
            let angle = std::f64::consts::TAU * pitch * i as f64 / f64::from(rate);
            [(angle.sin() * 0.5) as f32; 2]
        })
        .collect()
}

/// The pitch of a sine wave, from the times it crosses zero upwards.
#[cfg(test)]
fn pitch(sound: &[Frame], rate: u32) -> f64 {
    let crossings: Vec<f64> = sound
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0][0] <= 0.0 && w[1][0] > 0.0)
        .map(|(i, w)| i as f64 + f64::from(-w[0][0] / (w[1][0] - w[0][0])))
        .collect();
    let (Some(first), Some(last)) = (crossings.first(), crossings.last()) else {
        return 0.0;
    };
    (crossings.len() - 1) as f64 * f64::from(rate) / (last - first)
}
