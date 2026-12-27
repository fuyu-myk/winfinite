//! Where widgets go. Everything is in pixels.

use winfinite_platform::pinned::Frame;

/// The nearest position where the widget is completely on the screen.
pub fn keep_inside(widget: Frame, room: Frame) -> Frame {
    Frame {
        x: widget.x.min(room.right() - widget.width).max(room.x),
        y: widget.y.min(room.bottom() - widget.height).max(room.y),
        ..widget
    }
}

/// Where a widget goes after the screen or its scale changed. It keeps its distance to the nearer
/// edges, enlarged by `factor`. `widget` has the place on the old screen and the new size.
pub fn carry_over(widget: Frame, old: Frame, new: Frame, factor: f64) -> Frame {
    let place = Frame {
        x: along(
            (widget.x, widget.width),
            (old.x, old.width),
            (new.x, new.width),
            factor,
        ),
        y: along(
            (widget.y, widget.height),
            (old.y, old.height),
            (new.y, new.height),
            factor,
        ),
        ..widget
    };
    keep_inside(place, new)
}

/// Every pair is a start and a length.
fn along(widget: (i32, i32), old: (i32, i32), new: (i32, i32), factor: f64) -> i32 {
    let [widget, old, new] =
        [widget, old, new].map(|(start, length)| (f64::from(start), f64::from(length)));
    let (at, length) = (widget.0 - old.0, widget.1 / factor);
    let start = if at + length / 2.0 > old.1 / 2.0 {
        new.1 - (old.1 - at - length) * factor - widget.1
    } else {
        at * factor
    };
    (new.0 + start).round() as i32
}

/// A widget on the screen that it belongs to now.
#[derive(Debug, Clone, Copy)]
pub struct Carried {
    pub frame: Frame,
    pub room: Frame,
    pub gap: i32,
    /// The screen or its scale isn't the one that the place was chosen on.
    pub is_changed: bool,
}

/// There may be less room than before. Then widgets that would cover earlier ones move to a free
/// place, which isn't where `island` is. Whatever was arranged on this screen stays as it is.
pub fn untangle(widgets: impl Iterator<Item = Carried>, island: Option<Frame>) -> Vec<Frame> {
    widgets.fold(Vec::new(), |mut placed, widget| {
        let Carried { frame, room, .. } = widget;
        let is_covering = placed.iter().any(|other| are_near(frame, *other, 0));
        let place = if widget.is_changed && is_covering {
            let others: Vec<Frame> = placed.iter().copied().chain(island).collect();
            first_free(frame, &others, room, widget.gap)
        } else {
            frame
        };
        placed.push(place);
        placed
    })
}

/// The first free place, from the top right corner down and then to the left.
pub fn first_free(widget: Frame, others: &[Frame], room: Frame, gap: i32) -> Frame {
    let at = |x, y| Frame { x, y, ..widget };
    let start = at(room.right() - gap - widget.width, room.y + gap);
    let mut candidates = vec![start];
    for other in others {
        candidates.push(at(other.right() - widget.width, other.bottom() + gap));
        candidates.push(at(other.x - gap - widget.width, other.y));
        candidates.push(at(other.x - gap - widget.width, room.y + gap));
    }
    let is_free = |place: &Frame| {
        keep_inside(*place, room) == *place
            && !others.iter().any(|other| are_near(*place, *other, gap))
    };
    candidates
        .into_iter()
        .filter(is_free)
        .max_by_key(|place| (place.right(), -place.y))
        .unwrap_or_else(|| keep_inside(start, room))
}

/// Lines the widget up with others and the edges of the screen when it is this close to them.
pub fn snap(widget: Frame, others: &[Frame], room: Frame, gap: i32, reach: i32) -> Frame {
    let near: Vec<Frame> = others
        .iter()
        .copied()
        .filter(|other| are_near(widget, *other, gap + reach))
        .collect();
    let columns = near.iter().flat_map(|other| {
        let beside = [other.right() + gap, other.x - gap - widget.width];
        [other.x, other.right() - widget.width]
            .into_iter()
            .chain(beside)
    });
    let rows = near.iter().flat_map(|other| {
        let below = [other.bottom() + gap, other.y - gap - widget.height];
        [other.y, other.bottom() - widget.height]
            .into_iter()
            .chain(below)
    });
    let sides = [room.x + gap, room.right() - gap - widget.width];
    let ends = [room.y + gap, room.bottom() - gap - widget.height];
    let snapped = Frame {
        x: nearest(widget.x, columns.chain(sides), reach),
        y: nearest(widget.y, rows.chain(ends), reach),
        ..widget
    };
    keep_inside(snapped, room)
}

fn nearest(value: i32, lines: impl Iterator<Item = i32>, reach: i32) -> i32 {
    lines
        .min_by_key(|line| line.abs_diff(value))
        .filter(|line| line.abs_diff(value) <= reach.unsigned_abs())
        .unwrap_or(value)
}

/// Whether less than this lies between them.
fn are_near(one: Frame, other: Frame, distance: i32) -> bool {
    one.x < other.right() + distance
        && other.x < one.right() + distance
        && one.y < other.bottom() + distance
        && other.y < one.bottom() + distance
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Frame = frame(0, 0, 1000, 700);

    const fn frame(x: i32, y: i32, width: i32, height: i32) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn widgets_stay_on_the_screen() {
        let inside = |x, y| {
            let kept = keep_inside(frame(x, y, 300, 100), ROOM);
            (kept.x, kept.y)
        };
        assert_eq!(inside(20, 30), (20, 30));
        assert_eq!(inside(-500, 5000), (0, 600));
        assert_eq!(inside(900, -20), (700, 0));
        // Larger than the screen: the top left corner stays visible.
        let large = keep_inside(frame(50, 50, 2000, 900), ROOM);
        assert_eq!((large.x, large.y), (0, 0));
    }

    /// Carries small and wide widgets over, and returns them in their new size.
    fn carried<const N: usize>(
        widgets: [(i32, i32, i32); N],
        (old, new): (Frame, Frame),
        factor: f64,
    ) -> [(i32, i32, i32); N] {
        widgets.map(|(x, y, width)| {
            let grown = |length: i32| (f64::from(length) * factor).round() as i32;
            let height = if factor > 1.0 { 172 } else { 344 };
            let widget = frame(x, y, grown(width), grown(height));
            let place = carry_over(widget, old, new, factor);
            (place.x, place.y, place.width)
        })
    }

    #[test]
    fn a_larger_scale_keeps_the_arrangement() {
        let room = frame(0, 0, 1920, 1040);
        let widgets = [(1732, 16, 172), (1544, 204, 360), (16, 852, 172)];
        let larger = carried(widgets, (room, room), 1.5);
        assert_eq!(larger, [(1638, 24, 258), (1356, 306, 540), (24, 758, 258)]);
        let place = frame(700, 333, 172, 172);
        assert_eq!(carry_over(place, room, room, 1.0), place);
    }

    #[test]
    fn another_screen_keeps_the_arrangement() {
        let (laptop, monitor) = (frame(0, 0, 2880, 1704), frame(0, 0, 1920, 1032));
        let column = [(2504, 32, 344), (2504, 408, 344), (2504, 784, 344)];
        let docked = carried(column, (laptop, monitor), 0.5);
        assert_eq!(
            docked,
            [(1732, 16, 172), (1732, 204, 172), (1732, 572, 172)]
        );
        let column = [(1732, 16, 172), (1732, 204, 172)];
        let undocked = carried(column, (monitor, laptop), 2.0);
        assert_eq!(undocked, [(2504, 32, 344), (2504, 408, 344)]);
        // The second screen is gone.
        let second = frame(1920, 0, 1920, 1032);
        let widget = frame(3652, 16, 172, 172);
        let moved = carry_over(widget, second, monitor, 1.0);
        assert_eq!((moved.x, moved.y), (1732, 16));
    }

    #[test]
    fn widgets_dont_cover_each_other_on_a_smaller_screen() {
        let old = frame(0, 0, 1920, 1032);
        let new = frame(0, 0, 2880, 1704);
        let untangled = |is_changed| {
            let widgets = [16, 204, 392, 580].map(|y| Carried {
                frame: carry_over(frame(1732, y, 344, 344), old, new, 2.0),
                room: new,
                gap: 32,
                is_changed,
            });
            untangle(widgets.into_iter(), None)
        };
        let rows: Vec<i32> = untangled(true).iter().map(|place| place.y).collect();
        assert_eq!(rows, [32, 408, 784, 1160]);
        // Someone wanted it like this.
        let rows: Vec<i32> = untangled(false).iter().map(|place| place.y).collect();
        assert!(rows[3] < 1128);
    }

    #[test]
    fn damaged_places_end_up_on_the_screen() {
        let extreme = [i32::MIN, 0, i32::MAX];
        for (x, y) in extreme.iter().zip(extreme.iter().rev()) {
            for (start, length) in extreme.iter().zip(extreme.iter().rev()) {
                let old = frame(*start, *start, *length, *length);
                let place = carry_over(frame(*x, *y, 172, 172), old, ROOM, 0.04);
                assert_eq!(keep_inside(place, ROOM), place);
            }
        }
    }

    #[test]
    fn new_widgets_fill_the_right_side_without_overlaps() {
        let mut placed: Vec<Frame> = Vec::new();
        for width in [100, 300, 300, 100, 300, 300, 100] {
            let place = first_free(frame(0, 0, width, 200), &placed, ROOM, 10);
            assert_eq!(keep_inside(place, ROOM), place);
            assert!(!placed.iter().any(|other| are_near(place, *other, 10)));
            placed.push(place);
        }
        let corners: Vec<_> = placed
            .iter()
            .map(|place| (place.right(), place.y))
            .collect();
        assert_eq!(corners[..3], [(990, 10), (990, 220), (990, 430)]);
        assert_eq!(corners[3].1, 10);
    }

    #[test]
    fn a_full_screen_still_gets_the_widget() {
        let wall = frame(0, 0, 1000, 700);
        let place = first_free(frame(0, 0, 300, 100), &[wall], ROOM, 10);
        assert_eq!(place, frame(690, 10, 300, 100));
    }

    #[test]
    fn widgets_line_up_when_they_are_close() {
        let other = frame(400, 300, 200, 100);
        let snapped = |x, y| {
            let place = snap(frame(x, y, 100, 100), &[other], ROOM, 10, 8);
            (place.x, place.y)
        };
        assert_eq!(snapped(615, 305), (610, 300));
        assert_eq!(snapped(404, 405), (400, 410));
        assert_eq!(snapped(503, 416), (500, 410));
        assert_eq!(snapped(630, 330), (630, 330));
        // Far away from the other one, only the edges count.
        assert_eq!(snapped(15, 295), (10, 295));
        assert_eq!(snapped(884, 597), (890, 590));
    }
}
