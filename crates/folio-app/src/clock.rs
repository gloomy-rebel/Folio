//! Measures reading time: the time a reader window is in front and in use.

use std::time::{Duration, Instant};

/// How often reading time is recorded.
pub const TICK: Duration = Duration::from_secs(15);
/// Without any activity for this long, nobody is reading. Generous, because a
/// two-page spread takes a few minutes.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// Longest time counted at once: a longer gap means the computer slept.
const LONGEST_STEP: Duration = Duration::from_secs(45);

/// Reading time of the reader window in front.
#[derive(Debug, Default)]
pub struct Clock {
    /// Until when time has been counted; `None` while no reader is in front.
    counted: Option<Instant>,
    last_activity: Option<Instant>,
    /// Counted time below a whole second.
    rest: Duration,
}

impl Clock {
    /// A reader came to the front.
    pub fn start(&mut self, now: Instant) {
        self.counted = Some(now);
        self.last_activity = Some(now);
        self.rest = Duration::ZERO;
    }

    /// The reader was used.
    pub fn activity(&mut self, now: Instant) {
        if self.counted.is_some() {
            // Time away does not count, even if it was shorter than a tick.
            if self.is_idle(now) {
                self.counted = Some(now);
            }
            self.last_activity = Some(now);
        }
    }

    fn is_idle(&self, now: Instant) -> bool {
        self.last_activity
            .is_none_or(|last| now.saturating_duration_since(last) > IDLE)
    }

    /// Whole seconds read since the last call.
    pub fn take(&mut self, now: Instant) -> u32 {
        let Some(counted) = self.counted.replace(now) else {
            self.counted = None;
            return 0;
        };
        let elapsed = now.saturating_duration_since(counted);
        if self.is_idle(now) || elapsed > LONGEST_STEP {
            return 0;
        }
        let total = self.rest + elapsed;
        self.rest = Duration::from_nanos(u64::from(total.subsec_nanos()));
        u32::try_from(total.as_secs()).unwrap_or(0)
    }

    /// The reader left the front. Returns the seconds read since the last call.
    pub fn stop(&mut self, now: Instant) -> u32 {
        let seconds = self.take(now);
        self.counted = None;
        seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn counts_time_in_front_without_losing_fractions() {
        let t = Instant::now();
        let mut clock = Clock::default();
        assert_eq!(clock.take(t), 0, "nothing before a reader is in front");
        clock.start(t);
        assert_eq!(clock.take(after(t, 15_600)), 15);
        assert_eq!(clock.take(after(t, 31_000)), 16);
        assert_eq!(clock.stop(after(t, 35_000)), 4);
        assert_eq!(clock.take(after(t, 60_000)), 0, "stopped");
    }

    #[test]
    fn pauses_when_idle_and_resumes_with_activity() {
        let t = Instant::now();
        let mut clock = Clock::default();
        clock.start(t);
        let mut total = 0;
        // Ten minutes of ticks without touching anything: five count.
        for i in 1..=40 {
            total += clock.take(after(t, i * 15_000));
        }
        assert_eq!(total, 300);
        clock.activity(after(t, 605_000));
        assert_eq!(clock.take(after(t, 615_000)), 10);
    }

    #[test]
    fn sleep_does_not_count() {
        let t = Instant::now();
        let mut clock = Clock::default();
        clock.start(t);
        assert_eq!(clock.take(after(t, 200_000)), 0);
        assert_eq!(clock.take(after(t, 210_000)), 10);
    }
}
