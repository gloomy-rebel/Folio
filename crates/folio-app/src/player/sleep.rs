//! The sleep timer.

use std::time::Duration;

/// The last moments before it stops, which get quieter.
const FADE: Duration = Duration::from_secs(8);

/// When listening ends by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sleep {
    #[default]
    Off,
    /// After so much more listening.
    After(Duration),
    /// At the end of the chapter.
    Chapter,
}

impl Sleep {
    /// Offered times in minutes.
    pub const MINUTES: [u64; 7] = [5, 10, 15, 20, 30, 45, 60];

    /// Some more was heard. Returns whether time is up.
    pub fn listened(&mut self, time: Duration) -> bool {
        let Self::After(left) = self else {
            return false;
        };
        *left = left.saturating_sub(time);
        let over = left.is_zero();
        if over {
            *self = Self::Off;
        }
        over
    }

    /// How loud it should be, from 0 to 1.
    pub fn fade(self) -> f32 {
        match self {
            Self::After(left) if left < FADE => left.as_secs_f32() / FADE.as_secs_f32(),
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_out_and_ends_once() {
        let second = Duration::from_secs(1);
        let mut sleep = Sleep::After(second * 60);
        for _ in 0..52 {
            assert!(!sleep.listened(second));
        }
        assert!((sleep.fade() - 1.0).abs() < 1e-6);
        sleep.listened(second * 4);
        assert!((sleep.fade() - 0.5).abs() < 1e-6);
        assert!(sleep.listened(second * 10));
        assert_eq!(sleep, Sleep::Off);
        assert!(!sleep.listened(second));
        assert!((sleep.fade() - 1.0).abs() < 1e-6, "ready for the next time");
    }

    #[test]
    fn the_end_of_a_chapter_does_not_count_time() {
        let mut sleep = Sleep::Chapter;
        assert!(!sleep.listened(Duration::from_secs(9999)));
        assert_eq!(sleep, Sleep::Chapter);
    }
}
