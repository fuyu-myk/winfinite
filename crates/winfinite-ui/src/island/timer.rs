use std::time::{Duration, Instant};

const MINUTE: Duration = Duration::from_secs(60);
pub const PRESETS: [u64; 4] = [5, 10, 25, 45];
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Running { ends: Instant },
    Paused { left: Duration },
    Done,
}

/// A countdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    length: Duration,
    state: State,
}

impl Default for Timer {
    fn default() -> Self {
        Timer {
            length: 25 * MINUTE,
            state: State::Ready,
        }
    }
}

impl Timer {
    pub fn is_active(&self) -> bool {
        self.state != State::Ready
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, State::Running { .. })
    }

    pub fn is_done(&self) -> bool {
        self.state == State::Done
    }

    pub fn ends(&self) -> Option<Instant> {
        match self.state {
            State::Running { ends } => Some(ends),
            _ => None,
        }
    }

    pub fn length(&self) -> Duration {
        self.length
    }

    pub fn left(&self, now: Instant) -> Duration {
        match self.state {
            State::Ready => self.length,
            State::Running { ends } => ends.saturating_duration_since(now),
            State::Paused { left } => left,
            State::Done => Duration::ZERO,
        }
    }

    /// Chooses the length and stops a countdown that is under way.
    #[must_use]
    pub fn set_minutes(self, minutes: u64) -> Timer {
        Timer {
            length: MINUTE * u32::try_from(minutes).unwrap_or(1).clamp(1, 24 * 60),
            state: State::Ready,
        }
    }

    /// Adds or removes minutes, also while it runs. At least one minute stays in the first case
    /// and nothing below zero in the second.
    #[must_use]
    pub fn add_minutes(self, minutes: i64, now: Instant) -> Timer {
        let change = MINUTE * u32::try_from(minutes.unsigned_abs()).unwrap_or(0);
        let moved = |from: Duration, least: Duration| {
            let to = if minutes < 0 {
                from.saturating_sub(change)
            } else {
                from.saturating_add(change)
            };
            to.clamp(least, LONGEST)
        };
        let state = match self.state {
            State::Ready | State::Done => {
                return Timer {
                    length: moved(self.length, MINUTE),
                    state: State::Ready,
                };
            }
            State::Running { .. } => State::Running {
                ends: now + moved(self.left(now), Duration::ZERO),
            },
            State::Paused { left } => State::Paused {
                left: moved(left, Duration::ZERO),
            },
        };
        let length = self.length.max(Timer { state, ..self }.left(now));
        Timer { length, state }
    }

    /// Starts, pauses, goes on, or starts again after the end.
    #[must_use]
    pub fn toggle(self, now: Instant) -> Timer {
        let state = match self.state {
            State::Ready | State::Done => State::Running {
                ends: now + self.length,
            },
            State::Running { .. } => State::Paused {
                left: self.left(now),
            },
            State::Paused { left } => State::Running { ends: now + left },
        };
        Timer { state, ..self }
    }

    #[must_use]
    pub fn cancel(self) -> Timer {
        Timer {
            state: State::Ready,
            ..self
        }
    }

    /// Notices the end.
    #[must_use]
    pub fn advance(self, now: Instant) -> Timer {
        if self.is_running() && self.left(now).is_zero() {
            Timer {
                state: State::Done,
                ..self
            }
        } else {
            self
        }
    }

    /// The share that is over, from 0 to 1.
    pub fn progress(&self, now: Instant) -> f32 {
        1.0 - (self.left(now).as_secs_f32() / self.length.as_secs_f32()).clamp(0.0, 1.0)
    }
}

/// Such as `24:59` or `1:05:00`. Part of a second counts as a whole one, as on every countdown.
pub fn countdown(left: Duration) -> String {
    clock(left.as_secs() + u64::from(left.subsec_nanos() > 0))
}

/// Such as `3:07`.
pub fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn it_counts_down_pauses_and_ends() {
        let start = Instant::now();
        let timer = Timer::default().set_minutes(5).toggle(start);
        assert_eq!(countdown(timer.left(after(start, 1))), "4:59");
        let paused = timer.toggle(after(start, 60));
        assert_eq!(countdown(paused.left(after(start, 500))), "4:00");
        assert_eq!(paused.ends(), None);
        let again = paused.toggle(after(start, 500));
        assert_eq!(again.ends(), Some(after(start, 740)));
        assert!(again.advance(after(start, 739)).is_running());
        let done = again.advance(after(start, 740));
        assert!(done.is_done() && done.is_active());
        assert_eq!(
            (done.progress(start), done.left(start)),
            (1.0, Duration::ZERO)
        );
        assert!(done.toggle(after(start, 800)).is_running());
        assert_eq!(done.cancel(), Timer::default().set_minutes(5));
    }

    #[test]
    fn minutes_can_change_at_any_time() {
        let start = Instant::now();
        let ready = Timer::default().set_minutes(5);
        assert_eq!(countdown(ready.add_minutes(-5, start).left(start)), "1:00");
        assert_eq!(countdown(ready.add_minutes(5, start).left(start)), "10:00");
        let running = ready.toggle(start);
        let longer = running.add_minutes(5, start);
        assert_eq!(countdown(longer.left(start)), "10:00");
        assert_eq!(longer.progress(start), 0.0);
        let over = running.add_minutes(-5, start);
        assert!(over.advance(start).is_done());
        let most = ready
            .add_minutes(i64::MAX, start)
            .add_minutes(100_000, start);
        assert_eq!(most.left(start), LONGEST);
    }

    #[test]
    fn times_are_short() {
        let cases = [(0, "0:00"), (59, "0:59"), (600, "10:00"), (3900, "1:05:00")];
        for (seconds, expected) in cases {
            assert_eq!(clock(seconds), expected);
        }
        assert_eq!(countdown(Duration::from_millis(1)), "0:01");
    }
}
