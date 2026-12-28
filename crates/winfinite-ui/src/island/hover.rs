use super::Face;
use std::time::{Duration, Instant};

/// The mouse has to rest this long, so that it can also pass by.
const OPENS: Duration = Duration::from_millis(140);
/// Time to come back.
const CLOSES: Duration = Duration::from_millis(350);

/// Opens the island for a mouse that rests on it, and closes it when the mouse is gone.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hover {
    is_inside: bool,
    due: Option<Instant>,
    has_opened: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Open,
    Close,
}

impl Hover {
    pub fn enter(&mut self, now: Instant) {
        if !self.is_inside {
            self.is_inside = true;
            self.due = Some(now + OPENS);
        }
    }

    pub fn leave(&mut self, now: Instant) {
        if self.is_inside {
            self.is_inside = false;
            self.due = Some(now + CLOSES);
        }
    }

    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// `is_kept` is set once the island was clicked, or while something is held.
    pub fn wish(&mut self, now: Instant, face: Face, is_kept: bool) -> Option<Wish> {
        self.has_opened &= matches!(face, Face::Open(_)) && !is_kept;
        self.due.take_if(|due| *due <= now)?;
        match face {
            Face::Pill if self.is_inside => {
                self.has_opened = true;
                Some(Wish::Open)
            }
            Face::Open(_) if !self.is_inside && self.has_opened => {
                self.has_opened = false;
                Some(Wish::Close)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::Tab;

    const OPEN: Face = Face::Open(Tab::Music);

    fn after(now: Instant, milliseconds: u64) -> Instant {
        now + Duration::from_millis(milliseconds)
    }

    #[test]
    fn it_opens_after_a_moment_and_closes_when_the_mouse_is_gone() {
        let now = Instant::now();
        let mut hover = Hover::default();
        hover.enter(now);
        assert_eq!(hover.wish(after(now, 100), Face::Pill, false), None);
        assert_eq!(hover.due(), Some(after(now, 140)));
        assert_eq!(
            hover.wish(after(now, 140), Face::Pill, false),
            Some(Wish::Open)
        );
        assert_eq!(hover.wish(after(now, 900), OPEN, false), None);
        hover.leave(after(now, 1000));
        assert_eq!(hover.wish(after(now, 1300), OPEN, false), None);
        assert_eq!(hover.wish(after(now, 1350), OPEN, false), Some(Wish::Close));
        assert_eq!(hover.due(), None);
    }

    #[test]
    fn a_mouse_that_passes_by_changes_nothing() {
        let now = Instant::now();
        let mut hover = Hover::default();
        hover.enter(now);
        hover.leave(after(now, 50));
        for time in (0..1000).step_by(50) {
            assert_eq!(hover.wish(after(now, time), Face::Pill, false), None);
        }
    }

    #[test]
    fn it_stays_open_for_whoever_comes_back_or_clicked() {
        let now = Instant::now();
        let mut hover = Hover::default();
        hover.enter(now);
        hover.wish(after(now, 200), Face::Pill, false);
        hover.leave(after(now, 300));
        hover.enter(after(now, 400));
        assert_eq!(hover.wish(after(now, 900), OPEN, false), None);
        assert_eq!(hover.wish(after(now, 1000), OPEN, true), None);
        hover.leave(after(now, 1100));
        assert_eq!(hover.wish(after(now, 2000), OPEN, false), None);
    }

    #[test]
    fn what_was_opened_with_a_click_stays() {
        let now = Instant::now();
        let mut hover = Hover::default();
        hover.enter(now);
        assert_eq!(hover.wish(after(now, 200), OPEN, false), None);
        hover.leave(after(now, 300));
        assert_eq!(hover.wish(after(now, 900), OPEN, false), None);
    }
}
