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

/// Where a widget goes after everything was enlarged by this factor. It keeps its distance to the
/// nearer edges of the screen, which grows as well. `widget` has the old place and the new size.
pub fn enlarge(widget: Frame, room: Frame, factor: f64) -> Frame {
    let along = |at: i32, size: i32, start: i32, length: i32| {
        let (at, size) = (f64::from(at) - f64::from(start), f64::from(size));
        let (old, length) = (size / factor, f64::from(length));
        let new = if at + old / 2.0 > length / 2.0 {
            length - (length - at - old) * factor - size
        } else {
            at * factor
        };
        (new + f64::from(start)).round() as i32
    };
    let place = Frame {
        x: along(widget.x, widget.width, room.x, room.width),
        y: along(widget.y, widget.height, room.y, room.height),
        ..widget
    };
    keep_inside(place, room)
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

    #[test]
    fn a_larger_scale_keeps_the_arrangement() {
        let room = frame(0, 0, 1920, 1040);
        let column = [
            (1732, 16, 172, 172),
            (1544, 204, 360, 172),
            (16, 852, 172, 172),
        ];
        let larger = column.map(|(x, y, width, height)| {
            let grown = frame(x, y, width * 3 / 2, height * 3 / 2);
            enlarge(grown, room, 1.5)
        });
        let expected = [
            frame(1638, 24, 258, 258),
            frame(1356, 306, 540, 258),
            frame(24, 758, 258, 258),
        ];
        assert_eq!(larger, expected);
        let back = larger.map(|place| {
            let shrunk = Frame {
                width: place.width * 2 / 3,
                height: place.height * 2 / 3,
                ..place
            };
            let place = enlarge(shrunk, room, 1.0 / 1.5);
            (place.x, place.y, place.width, place.height)
        });
        assert_eq!(back, column);
        let far = enlarge(frame(i32::MIN, i32::MAX, 172, 172), room, 10.0);
        assert_eq!((far.x, far.y), (0, 868));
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
