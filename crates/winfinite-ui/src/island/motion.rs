use std::time::{Duration, Instant};

/// How fast the spring swings, in radians per second.
const SPEED: f32 = 20.0;
/// 1 stops without going past the target. Slightly less feels alive.
const DAMPING: f32 = 0.82;
const DURATION: Duration = Duration::from_millis(420);
/// The spring goes past its target by less than this share of the way.
const OVERSHOOT: f32 = 0.02;

/// The outline of the island in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    /// The room that a small circle on the right takes, or 0 without one.
    pub bubble: f32,
}

impl Shape {
    pub const fn new(width: f32, height: f32, radius: f32) -> Shape {
        Shape {
            width,
            height,
            radius,
            bubble: 0.0,
        }
    }

    fn mix(self, other: Shape, share: f32) -> Shape {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        Shape {
            width: mix(self.width, other.width).max(0.0),
            height: mix(self.height, other.height).max(0.0),
            radius: mix(self.radius, other.radius).max(0.0),
            bubble: mix(self.bubble, other.bubble).max(0.0),
        }
    }
}

/// Changes one shape into another like a spring. A new target can be set at any time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    from: Shape,
    to: Shape,
    started: Option<Instant>,
}

impl Motion {
    pub fn resting(shape: Shape) -> Motion {
        Motion {
            from: shape,
            to: shape,
            started: None,
        }
    }

    pub fn target(&self) -> Shape {
        self.to
    }

    pub fn is_moving(&self) -> bool {
        self.started.is_some()
    }

    #[must_use]
    pub fn towards(self, shape: Shape, now: Instant) -> Motion {
        if shape == self.to {
            return self;
        }
        Motion {
            from: self.shape(now),
            to: shape,
            started: Some(now),
        }
    }

    /// Comes to rest once the time is over.
    #[must_use]
    pub fn advance(self, now: Instant) -> Motion {
        if self.progress(now) < 1.0 {
            self
        } else {
            Motion::resting(self.to)
        }
    }

    /// The share of the time that is over, from 0 to 1.
    pub fn progress(&self, now: Instant) -> f32 {
        self.started.map_or(1.0, |started| {
            let passed = now.saturating_duration_since(started);
            (passed.as_secs_f32() / DURATION.as_secs_f32()).min(1.0)
        })
    }

    pub fn shape(&self, now: Instant) -> Shape {
        match self.started {
            Some(started) if self.progress(now) < 1.0 => {
                let passed = now.saturating_duration_since(started).as_secs_f32();
                self.from.mix(self.to, spring(passed))
            }
            _ => self.to,
        }
    }

    /// Everything the shape can cover until it rests.
    pub fn bounds(&self) -> Shape {
        let widest = |from: f32, to: f32| from.max(to + (to - from).max(0.0) * OVERSHOOT).ceil();
        Shape {
            width: widest(self.from.width, self.to.width),
            height: widest(self.from.height, self.to.height),
            bubble: widest(self.from.bubble, self.to.bubble),
            ..self.to
        }
    }
}

/// Replaces one content with another while the shape changes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fade(Option<Instant>);

impl Fade {
    pub fn start(now: Instant) -> Fade {
        Fade(Some(now))
    }

    fn share(&self, now: Instant) -> f32 {
        self.0.map_or(1.0, |started| {
            now.saturating_duration_since(started).as_secs_f32() / DURATION.as_secs_f32()
        })
    }

    pub fn is_moving(&self) -> bool {
        self.0.is_some()
    }

    #[must_use]
    pub fn advance(self, now: Instant) -> Fade {
        if self.entering(now) < 1.0 {
            self
        } else {
            Fade(None)
        }
    }

    /// How visible the old content still is.
    pub fn leaving(&self, now: Instant) -> f32 {
        (1.0 - self.share(now) / 0.3).max(0.0)
    }

    pub fn entering(&self, now: Instant) -> f32 {
        ((self.share(now) - 0.2) / 0.4).clamp(0.0, 1.0)
    }
}

fn spring(seconds: f32) -> f32 {
    let swing = SPEED * (1.0 - DAMPING * DAMPING).sqrt();
    let fade = (-DAMPING * SPEED * seconds).exp();
    let angle = swing * seconds;
    1.0 - fade * (angle.cos() + DAMPING * SPEED / swing * angle.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILL: Shape = Shape::new(240.0, 36.0, 18.0);
    const PANEL: Shape = Shape::new(420.0, 200.0, 28.0);

    #[test]
    fn it_starts_and_ends_at_the_exact_shapes() {
        let now = Instant::now();
        let motion = Motion::resting(PILL).towards(PANEL, now);
        assert_eq!(motion.shape(now), PILL);
        assert!(motion.is_moving());
        let done = motion.advance(now + DURATION);
        assert_eq!((done.shape(now), done.is_moving()), (PANEL, false));
    }

    #[test]
    fn it_never_leaves_its_bounds_and_ends_without_a_jump() {
        let now = Instant::now();
        for (from, to) in [(PILL, PANEL), (PANEL, PILL)] {
            let motion = Motion::resting(from).towards(to, now);
            let bounds = motion.bounds();
            for step in 0..=420 {
                let shape = motion.shape(now + Duration::from_millis(step));
                assert!(shape.width <= bounds.width && shape.height <= bounds.height);
            }
            let last = motion.shape(now + DURATION - Duration::from_millis(1));
            assert!((last.width - to.width).abs() < 0.5, "{last:?}");
            assert!((last.height - to.height).abs() < 0.5, "{last:?}");
        }
    }

    #[test]
    fn a_new_target_continues_from_where_it_is() {
        let now = Instant::now();
        let halfway = now + Duration::from_millis(60);
        let motion = Motion::resting(PILL).towards(PANEL, now);
        let shape = motion.shape(halfway);
        let back = motion.towards(PILL, halfway);
        assert_eq!(back.shape(halfway), shape);
        assert_eq!(back.target(), PILL);
        assert_eq!(back.towards(PILL, now + DURATION), back);
    }

    #[test]
    fn contents_never_disappear_both() {
        let now = Instant::now();
        let fade = Fade::start(now);
        assert_eq!((fade.leaving(now), fade.entering(now)), (1.0, 0.0));
        for step in 0..420 {
            let time = now + Duration::from_millis(step);
            assert!(fade.leaving(time) + fade.entering(time) > 0.2, "{step}");
        }
        let done = fade.advance(now + DURATION);
        assert_eq!((done.is_moving(), done.entering(now)), (false, 1.0));
    }
}
