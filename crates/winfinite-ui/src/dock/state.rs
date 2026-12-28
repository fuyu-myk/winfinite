//! What moves on the dock: icons that grow, a dock that hides itself, and a pin that is dragged.

use super::layout::Touch;
use iced::Point;
use std::time::{Duration, Instant};

const GROWING: Duration = Duration::from_millis(130);
const SLIDING: Duration = Duration::from_millis(180);
/// The mouse may only have slipped off.
const PATIENCE: Duration = Duration::from_millis(400);
/// A click isn't a drag until the mouse moved this far.
const DRAG_START: f32 = 6.0;

/// A value on its way to another one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fade {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Fade {
    fn new(value: f32, now: Instant) -> Fade {
        Fade {
            from: value,
            to: value,
            start: now,
            duration: Duration::ZERO,
        }
    }

    fn at(&self, now: Instant) -> f32 {
        // It may wait for its start, and last no time at all.
        let share = if now < self.start {
            0.0
        } else if self.is_over(now) {
            1.0
        } else {
            (now - self.start).as_secs_f32() / self.duration.as_secs_f32()
        };
        let eased = 1.0 - (1.0 - share).powi(3);
        self.from + (self.to - self.from) * eased
    }

    fn is_over(&self, now: Instant) -> bool {
        now >= self.start + self.duration
    }

    fn go(&mut self, to: f32, now: Instant, delay: Duration, duration: Duration) {
        if self.to != to {
            *self = Fade {
                from: self.at(now),
                to,
                start: now + delay,
                duration,
            };
        }
    }
}

/// When the next picture is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Now,
    At(Instant),
    Never,
}

/// A button that is held down.
#[derive(Debug, Clone, PartialEq)]
pub struct Hold {
    /// Which program, or none for the other buttons.
    pub key: Option<String>,
    pub start: Point,
    pub is_dragged: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Where the mouse is while it is on the dock. It stays for a moment after the mouse left, so
    /// that the icons shrink where they are.
    mouse: Option<Point>,
    last: Point,
    /// Whether the last look found the mouse where it was before.
    is_still: bool,
    pub hold: Option<Hold>,
    /// A menu keeps the dock on the screen.
    pub has_menu: bool,
    grows: bool,
    hides_itself: bool,
    is_animated: bool,
    growth: Fade,
    slide: Fade,
}

impl State {
    pub fn new(now: Instant) -> State {
        State {
            mouse: None,
            last: Point::ORIGIN,
            is_still: true,
            hold: None,
            has_menu: false,
            grows: false,
            hides_itself: false,
            is_animated: true,
            growth: Fade::new(0.0, now),
            slide: Fade::new(1.0, now),
        }
    }

    /// Icons only grow, and the dock only hides itself, if that is wanted.
    pub fn set_up(&mut self, grows: bool, hides_itself: bool, is_animated: bool, now: Instant) {
        self.grows = grows;
        self.hides_itself = hides_itself;
        self.is_animated = is_animated;
        self.follow(now);
    }

    /// Where the mouse is, while it is on the dock.
    pub fn point(&self) -> Option<Point> {
        self.mouse
    }

    /// Whether the mouse has to be looked at again and again. While it rests, Windows tells when
    /// it moves.
    pub fn is_followed(&self) -> bool {
        self.mouse.is_some() && !self.is_still
    }

    /// Where icons grow, or still shrink, and how much.
    pub fn touch(&self, now: Instant) -> Option<Touch> {
        let strength = self.growth.at(now);
        (strength > 0.0).then_some(Touch {
            point: self.last,
            strength,
        })
    }

    /// The mouse is here now, or it left.
    pub fn point_at(&mut self, mouse: Option<Point>, now: Instant) {
        self.is_still = self.mouse == mouse;
        self.mouse = mouse;
        self.last = mouse.unwrap_or(self.last);
        if let (Some(hold), Some(mouse)) = (&mut self.hold, mouse) {
            hold.is_dragged |= hold.key.is_some() && hold.start.distance(mouse) > DRAG_START;
        }
        self.follow(now);
    }

    pub fn set_menu(&mut self, has_menu: bool, now: Instant) {
        self.has_menu = has_menu;
        self.follow(now);
    }

    pub fn press(&mut self, key: Option<String>, start: Point) {
        self.hold = Some(Hold {
            key,
            start,
            is_dragged: false,
        });
    }

    fn follow(&mut self, now: Instant) {
        let is_wanted = self.mouse.is_some() || self.hold.is_some() || self.has_menu;
        let time = |duration| {
            if self.is_animated {
                duration
            } else {
                Duration::ZERO
            }
        };
        let (growing, sliding) = (time(GROWING), time(SLIDING));
        let growth = if self.grows && self.mouse.is_some() {
            1.0
        } else {
            0.0
        };
        self.growth.go(growth, now, Duration::ZERO, growing);
        if is_wanted || !self.hides_itself {
            self.slide.go(1.0, now, Duration::ZERO, sliding);
        } else {
            self.slide.go(0.0, now, PATIENCE, sliding);
        }
    }

    /// How much of the dock is on the screen.
    pub fn shown(&self, now: Instant) -> f32 {
        self.slide.at(now)
    }

    /// What is dragged, once it is more than a click.
    pub fn dragged(&self) -> Option<&str> {
        let hold = self.hold.as_ref().filter(|hold| hold.is_dragged)?;
        hold.key.as_deref()
    }

    /// `follows_mouse` is set while the mouse changes more than what is highlighted.
    pub fn next(&self, now: Instant, follows_mouse: bool) -> Next {
        let is_followed = follows_mouse && self.is_followed();
        if is_followed || !self.growth.is_over(now) || self.dragged().is_some() {
            Next::Now
        } else if self.slide.is_over(now) {
            Next::Never
        } else if self.slide.start > now {
            Next::At(self.slide.start)
        } else {
            Next::Now
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPOT: Point = Point::new(100.0, 20.0);

    fn strength(state: &State, now: Instant) -> f32 {
        state.touch(now).map_or(0.0, |touch| touch.strength)
    }

    fn after(now: Instant, milliseconds: u64) -> Instant {
        now + Duration::from_millis(milliseconds)
    }

    #[test]
    fn icons_grow_and_shrink_and_then_everything_rests() {
        let now = Instant::now();
        let mut state = State::new(now);
        state.set_up(true, false, true, now);
        assert_eq!(state.next(now, true), Next::Never);
        state.point_at(Some(SPOT), now);
        assert_eq!(
            (strength(&state, now), state.next(now, false)),
            (0.0, Next::Now)
        );
        let grown = after(now, 200);
        assert_eq!(strength(&state, grown), 1.0);
        assert_eq!(state.next(grown, false), Next::Never);
        assert_eq!(state.next(grown, true), Next::Now);
        // The mouse rests, and everything is drawn where it is.
        state.point_at(Some(SPOT), grown);
        assert_eq!(state.next(grown, true), Next::Never);
        state.point_at(Some(Point::new(101.0, 20.0)), grown);
        assert_eq!(state.next(grown, true), Next::Now);
        state.point_at(Some(SPOT), grown);
        state.point_at(None, grown);
        let middle = state.touch(after(grown, 60)).unwrap();
        assert!(middle.strength < 1.0 && middle.point == SPOT);
        assert_eq!(state.touch(after(grown, 200)), None);
        assert_eq!(state.next(after(grown, 200), true), Next::Never);
    }

    #[test]
    fn a_dock_that_hides_waits_a_moment() {
        let now = Instant::now();
        let mut state = State::new(now);
        state.set_up(false, true, true, now);
        assert_eq!(state.next(now, true), Next::At(after(now, 400)));
        assert_eq!(state.shown(after(now, 399)), 1.0);
        let hidden = after(now, 600);
        assert_eq!(
            (state.shown(hidden), state.next(hidden, true)),
            (0.0, Next::Never)
        );
        state.point_at(Some(SPOT), hidden);
        assert_eq!(state.shown(after(hidden, 200)), 1.0);
        state.set_menu(true, after(hidden, 200));
        state.point_at(None, after(hidden, 200));
        assert_eq!(state.shown(after(hidden, 5000)), 1.0);
        state.set_menu(false, after(hidden, 5000));
        assert_eq!(state.shown(after(hidden, 6000)), 0.0);
        state.set_up(false, false, true, after(hidden, 6000));
        assert_eq!(state.shown(after(hidden, 7000)), 1.0);
    }

    #[test]
    fn nothing_moves_without_animation() {
        let now = Instant::now();
        let mut state = State::new(now);
        state.set_up(true, false, false, now);
        state.point_at(Some(SPOT), now);
        assert_eq!(
            (strength(&state, now), state.next(now, false)),
            (1.0, Next::Never)
        );
    }

    #[test]
    fn a_dock_hides_without_animation_too() {
        let now = Instant::now();
        let mut state = State::new(now);
        state.set_up(false, true, false, now);
        assert_eq!(state.shown(now), 1.0);
        assert_eq!(state.next(now, false), Next::At(after(now, 400)));
        assert_eq!(state.shown(after(now, 399)), 1.0);
        let hidden = after(now, 400);
        assert_eq!(
            (state.shown(hidden), state.next(hidden, false)),
            (0.0, Next::Never)
        );
    }

    #[test]
    fn icons_that_never_grow_need_no_pictures() {
        let now = Instant::now();
        let mut state = State::new(now);
        state.point_at(Some(SPOT), now);
        assert_eq!(
            (state.touch(now), state.next(now, false)),
            (None, Next::Never)
        );
        assert_eq!(state.touch(after(now, 500)), None);
    }

    #[test]
    fn a_click_is_no_drag_and_only_programs_are_dragged() {
        let now = Instant::now();
        let mut state = State::new(now);
        state.press(Some("a".to_owned()), SPOT);
        state.point_at(Some(Point::new(104.0, 20.0)), now);
        assert_eq!(state.dragged(), None);
        state.point_at(Some(Point::new(120.0, 20.0)), now);
        state.point_at(Some(SPOT), now);
        assert_eq!(state.dragged(), Some("a"));
        state.press(None, SPOT);
        state.point_at(Some(Point::new(190.0, 20.0)), now);
        assert_eq!(state.dragged(), None);
    }
}
