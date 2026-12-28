//! Where everything on the dock goes, in logical pixels.
//!
//! Lengths run along the edge of the screen and depths away from it, so that all three edges share
//! the same rules.

use super::options::{Align, Edge, Options, Part};
use iced::{Point, Rectangle, Size};
use std::f32::consts::FRAC_PI_2;
use winfinite_platform::power::Battery;

/// Between a floating dock and what is around it.
const GAP: f32 = 8.0;
const SMALLEST_ICON: f32 = 16.0;
const LARGEST_TEXT: f32 = 20.0;
/// Room for labels: their height above a dock, or their width beside one.
const LABEL_HEIGHT: f32 = 30.0;
const LABEL_WIDTH: f32 = 240.0;
/// How far the mouse makes icons grow, counted in buttons.
const REACH: f32 = 2.6;
const LINE: f32 = 1.35;

/// Something with a place on the dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Start,
    Search,
    Program(usize),
    /// Separates the programs from what tells or shows something.
    Divider,
    Arrow,
    Battery,
    Clock,
}

impl Slot {
    fn is_square(self) -> bool {
        matches!(self, Slot::Start | Slot::Search | Slot::Program(_))
    }
}

/// What the parts without an icon tell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Texts {
    pub time: String,
    pub date: String,
    pub battery: Option<Battery>,
}

/// Everything that is shown, in its order.
pub fn slots(options: &Options, programs: usize, has_battery: bool) -> Vec<Slot> {
    let mut slots = Vec::new();
    let is_told = |slot: &Slot| !slot.is_square();
    for part in options.parts.iter().filter(|part| options.is_shown(**part)) {
        let new: Vec<Slot> = match part {
            Part::Start => vec![Slot::Start],
            Part::Search => vec![Slot::Search],
            Part::Programs => (0..programs).map(Slot::Program).collect(),
            Part::Arrow => vec![Slot::Arrow],
            Part::Battery if has_battery => vec![Slot::Battery],
            Part::Battery => Vec::new(),
            Part::Clock => vec![Slot::Clock],
        };
        let sides = slots.last().zip(new.first());
        if sides.is_some_and(|(before, after)| is_told(before) != is_told(after)) {
            slots.push(Slot::Divider);
        }
        slots.extend(new);
    }
    slots
}

/// The sizes that follow from the options and from how much room there is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    edge: Edge,
    align: Align,
    pub window: Size,
    pub icon: f32,
    /// The square around an icon.
    pub cell: f32,
    pub depth: f32,
    pub text: f32,
    spacing: f32,
    gap: f32,
    growth: f32,
}

impl Sizes {
    fn new(options: &Options, window: Size, icon: f32, text_scale: f32) -> Sizes {
        let cell = icon + 2.0 * (icon * 0.2).round();
        let depth = cell + 2.0 * (9.0 + icon * 0.2).round();
        // Two lines have to fit.
        let text = (depth * 0.21 * text_scale).min((depth - 8.0) / (2.0 * LINE));
        Sizes {
            edge: options.edge,
            align: options.align,
            window,
            icon,
            cell,
            depth,
            text: text.min(LARGEST_TEXT * text_scale),
            spacing: f32::from(options.spacing),
            gap: if options.is_floating { GAP } else { 0.0 },
            growth: options.growth.factor(),
        }
    }

    /// Makes the icons smaller if there are too many of them.
    pub fn fitting(
        options: &Options,
        window: Size,
        text_scale: f32,
        slots: &[Slot],
        texts: &Texts,
    ) -> Sizes {
        let mut icon = f32::from(options.icon);
        loop {
            let sizes = Sizes::new(options, window, icon, text_scale);
            let (length, _) = sizes.across(window);
            if icon <= SMALLEST_ICON || sizes.length(slots, texts) + 2.0 * sizes.gap <= length {
                return sizes;
            }
            icon -= 1.0;
        }
    }

    fn is_upright(&self) -> bool {
        self.edge != Edge::Bottom
    }

    /// A size as its length and depth.
    fn across(&self, size: Size) -> (f32, f32) {
        if self.is_upright() {
            (size.height, size.width)
        } else {
            (size.width, size.height)
        }
    }

    /// Free space at both ends of the dock.
    fn margin(&self) -> f32 {
        (self.depth - self.cell) / 2.0
    }

    /// The size of the clock's text. Beside the screen it has to be narrow.
    pub fn clock_text(&self, texts: &Texts) -> f32 {
        let widest = text_width(&texts.time, 1.0).max(text_width(&texts.date, 1.0));
        if self.is_upright() {
            self.text.min((self.depth - 8.0) / widest.max(1.0))
        } else {
            self.text
        }
    }

    fn slot_length(&self, slot: Slot, texts: &Texts) -> f32 {
        let two_lines = 2.0 * LINE * self.text;
        match slot {
            Slot::Divider => 1.0,
            Slot::Arrow => self.cell * 0.7,
            Slot::Battery | Slot::Clock if self.is_upright() => two_lines,
            Slot::Battery => self.text * 1.6 + text_width("100%", self.text),
            Slot::Clock => {
                let size = self.clock_text(texts);
                text_width(&texts.time, size).max(text_width(&texts.date, size))
            }
            _ => self.cell,
        }
    }

    fn length(&self, slots: &[Slot], texts: &Texts) -> f32 {
        let slots_length: f32 = slots
            .iter()
            .map(|slot| self.slot_length(*slot, texts))
            .sum();
        let spaces = slots.len().saturating_sub(1) as f32;
        slots_length + spaces * self.spacing + 2.0 * self.margin()
    }

    fn area(&self, start: f32, from_edge: f32, length: f32, depth: f32) -> Rectangle {
        let Size { width, height } = self.window;
        let (x, y, size) = match self.edge {
            Edge::Bottom => (start, height - from_edge - depth, Size::new(length, depth)),
            Edge::Left => (from_edge, start, Size::new(depth, length)),
            Edge::Right => (width - from_edge - depth, start, Size::new(depth, length)),
        };
        Rectangle::new(Point::new(x, y), size)
    }

    /// The part of the window that shows something while the mouse is on the dock.
    pub fn whole(&self) -> Rectangle {
        Rectangle::with_size(self.window)
    }

    /// Where the mouse calls a dock that hides itself.
    pub fn doorstep(&self, bar: Rectangle) -> Rectangle {
        const DEPTH: f32 = 2.0;
        let (start, length) = if self.is_upright() {
            (bar.y, bar.height)
        } else {
            (bar.x, bar.width)
        };
        self.area(start, 0.0, length, DEPTH)
    }
}

/// How much the window reaches into the screen: the dock, what grows out of it and the labels.
pub fn window_depth(options: &Options) -> f32 {
    let sizes = Sizes::new(options, Size::ZERO, f32::from(options.icon), 1.0);
    let label = match (options.has_labels, options.edge) {
        (false, _) => 0.0,
        (true, Edge::Bottom) => LABEL_HEIGHT + GAP,
        (true, _) => LABEL_WIDTH + GAP,
    };
    let grown = sizes.cell * (sizes.growth - 1.0);
    (sizes.gap + sizes.depth + grown + label).ceil()
}

/// How much of the screen other windows leave free.
pub fn reserved_depth(options: &Options) -> f32 {
    if options.hides_itself {
        return 0.0;
    }
    let sizes = Sizes::new(options, Size::ZERO, f32::from(options.icon), 1.0);
    sizes.depth + 2.0 * sizes.gap
}

/// Close enough for text that has to fit, without asking the font.
pub fn text_width(text: &str, size: f32) -> f32 {
    let width = |c: char| match c {
        ':' | '.' | ',' | ' ' | '/' | '-' | 'i' | 'l' | '|' | '\'' => 0.36,
        'a'..='z' | '0'..='9' => 0.57,
        '%' | 'A'..='Z' => 0.8,
        _ if c.is_ascii() => 0.65,
        _ => 1.0,
    };
    text.chars().map(width).sum::<f32>() * size
}

/// Where one slot is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub slot: Slot,
    /// The square behind an icon, or everything else as it is.
    pub cell: Rectangle,
    pub icon: Rectangle,
    /// 1 at rest, and more under the mouse.
    pub scale: f32,
}

/// The mouse on the dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    pub point: Point,
    /// How far the icons have grown, from 0 to 1.
    pub strength: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub sizes: Sizes,
    pub bar: Rectangle,
    pub spots: Vec<Spot>,
}

impl Layout {
    /// `shown` is less than 1 while the dock slides out of the screen.
    pub fn new(
        sizes: Sizes,
        slots: &[Slot],
        texts: &Texts,
        touch: Option<Touch>,
        shown: f32,
    ) -> Layout {
        let lengths: Vec<f32> = slots
            .iter()
            .map(|slot| sizes.slot_length(*slot, texts))
            .collect();
        let length = sizes.length(slots, texts);
        let (room, _) = sizes.across(sizes.window);
        let start = match sizes.align {
            Align::Centre => ((room - length) / 2.0).max(sizes.gap).round(),
            Align::Start => sizes.gap,
        };
        let mouse = touch.map(|touch| {
            let along = if sizes.is_upright() {
                touch.point.y
            } else {
                touch.point.x
            };
            ((along - start).clamp(0.0, length), touch.strength)
        });
        let scales = grow(&sizes, slots, &lengths, mouse);
        let from_edge = sizes.gap - (1.0 - shown) * (sizes.gap + sizes.depth);
        // What is under the mouse stays there.
        let moved = mouse.map_or(0.0, |(at, _)| {
            at - grown_place(&sizes, &lengths, &scales, at)
        });
        let mut along = start + moved;
        let bar_start = along;
        along += sizes.margin();
        let mut spots = Vec::with_capacity(slots.len());
        for ((slot, length), scale) in slots.iter().zip(&lengths).zip(&scales) {
            spots.push(sizes.spot(*slot, along, from_edge, length * scale, *scale));
            along += length * scale + sizes.spacing;
        }
        if !slots.is_empty() {
            along -= sizes.spacing;
        }
        let bar_length = along + sizes.margin() - bar_start;
        Layout {
            bar: sizes.area(bar_start, from_edge, bar_length, sizes.depth),
            sizes,
            spots,
        }
    }

    /// What is under the mouse. The space between two buttons belongs to the nearer one.
    pub fn hit(&self, point: Point) -> Option<usize> {
        if !self.contains(point) {
            return None;
        }
        let distance = |spot: &Spot| {
            let (cell, along) = (spot.cell, self.along(point));
            let start = self.along(cell.position());
            let (length, _) = self.sizes.across(cell.size());
            (start - along).max(along - start - length).max(0.0)
        };
        let spots = self.spots.iter().enumerate();
        spots
            .filter(|(_, spot)| spot.slot != Slot::Divider)
            .map(|(index, spot)| (index, distance(spot)))
            .filter(|(_, distance)| *distance <= self.sizes.spacing / 2.0 + 1.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    /// Whether the mouse is on the dock, down to the edge of the screen.
    pub fn contains(&self, point: Point) -> bool {
        let bar = self.bar;
        let (length, _) = self.sizes.across(bar.size());
        let base = self.sizes.area(
            self.along(bar.position()),
            0.0,
            length,
            self.sizes.gap + self.sizes.depth,
        );
        base.contains(point) || self.spots.iter().any(|spot| spot.cell.contains(point))
    }

    fn along(&self, point: Point) -> f32 {
        if self.sizes.is_upright() {
            point.y
        } else {
            point.x
        }
    }

    /// The mark under a program. `length` and `thickness` are shares of the icon.
    pub fn mark(&self, spot: &Spot, length: f32, thickness: f32) -> Rectangle {
        let sizes = &self.sizes;
        let thickness = (sizes.icon * thickness).clamp(2.0, 6.0).round();
        let length = (sizes.icon * length).round();
        let (cell, _) = sizes.across(spot.cell.size());
        let start = self.along(spot.cell.position()) + (cell - length) / 2.0;
        // The same as for the bar, which may be on its way out.
        let base = match sizes.edge {
            Edge::Bottom => sizes.window.height - self.bar.y - self.bar.height,
            Edge::Left => self.bar.x,
            Edge::Right => sizes.window.width - self.bar.x - self.bar.width,
        };
        let from_edge = base + (sizes.margin() * 0.53 - thickness / 2.0).round();
        sizes.area(start, from_edge, length, thickness)
    }

    /// The divider is shorter than the dock is deep.
    pub fn divider(&self, spot: &Spot) -> Rectangle {
        let shorter = 0.6 * self.sizes.depth / 2.0;
        if self.sizes.is_upright() {
            spot.cell.shrink([0.0, shorter])
        } else {
            spot.cell.shrink([shorter, 0.0])
        }
    }

    /// Beside the button, on the side that is away from the edge.
    pub fn label(&self, spot: &Spot, width: f32) -> Rectangle {
        let Size {
            width: window_width,
            height: window_height,
        } = self.sizes.window;
        let width = width.min(LABEL_WIDTH).min(window_width);
        let middle = spot.cell.center();
        let (x, y) = match self.sizes.edge {
            Edge::Bottom => (
                middle.x - width / 2.0,
                spot.cell.y.min(self.bar.y) - GAP - LABEL_HEIGHT,
            ),
            Edge::Left => (
                (spot.cell.x + spot.cell.width).max(self.bar.x + self.bar.width) + GAP,
                middle.y - LABEL_HEIGHT / 2.0,
            ),
            Edge::Right => (
                spot.cell.x.min(self.bar.x) - GAP - width,
                middle.y - LABEL_HEIGHT / 2.0,
            ),
        };
        let point = Point::new(
            x.clamp(0.0, (window_width - width).max(0.0)).round(),
            y.clamp(0.0, (window_height - LABEL_HEIGHT).max(0.0))
                .round(),
        );
        Rectangle::new(point, Size::new(width, LABEL_HEIGHT))
    }

    /// Where a menu about a button opens.
    pub fn beside(&self, spot: &Spot) -> Point {
        let (bar, middle) = (self.bar, spot.cell.center());
        match self.sizes.edge {
            Edge::Bottom => Point::new(middle.x, bar.y - 4.0),
            Edge::Left => Point::new(bar.x + bar.width + 4.0, middle.y),
            Edge::Right => Point::new(bar.x - 4.0, middle.y),
        }
    }
}

impl Sizes {
    fn spot(&self, slot: Slot, start: f32, from_edge: f32, length: f32, scale: f32) -> Spot {
        let (depth, from_edge) = if slot.is_square() {
            (self.cell * scale, from_edge + self.margin())
        } else {
            (self.depth, from_edge)
        };
        let cell = self.area(start, from_edge, length, depth);
        let side = self.icon * scale;
        let middle = cell.center();
        let corner = Point::new(middle.x - side / 2.0, middle.y - side / 2.0);
        Spot {
            slot,
            cell,
            icon: Rectangle::new(corner, Size::new(side, side)),
            scale,
        }
    }
}

/// The nearer a button is to the mouse, the larger it gets.
fn grow(sizes: &Sizes, slots: &[Slot], lengths: &[f32], mouse: Option<(f32, f32)>) -> Vec<f32> {
    let reach = REACH * (sizes.cell + sizes.spacing);
    let mut along = sizes.margin();
    let slots = slots.iter().zip(lengths);
    slots
        .map(|(slot, length)| {
            let middle = along + length / 2.0;
            along += length + sizes.spacing;
            let Some((at, strength)) = mouse.filter(|_| slot.is_square()) else {
                return 1.0;
            };
            let nearness = 1.0 - ((at - middle).abs() / reach).min(1.0);
            let share = (nearness * FRAC_PI_2).sin().powi(2);
            1.0 + (sizes.growth - 1.0) * strength * share
        })
        .collect()
}

/// Where a point of the resting dock is after its buttons grew.
fn grown_place(sizes: &Sizes, lengths: &[f32], scales: &[f32], at: f32) -> f32 {
    let (mut before, mut after) = (sizes.margin(), sizes.margin());
    if at <= before {
        return at;
    }
    for (length, scale) in lengths.iter().zip(scales) {
        if at < before + length {
            return after + (at - before) * scale;
        }
        before += length;
        after += length * scale;
        if at < before + sizes.spacing {
            break;
        }
        before += sizes.spacing;
        after += sizes.spacing;
    }
    after + at - before
}

#[cfg(test)]
mod tests {
    use super::super::options::Growth;
    use super::*;

    const WINDOW: Size = Size::new(1920.0, 160.0);

    fn texts() -> Texts {
        Texts {
            time: "18:24".to_owned(),
            date: "07-12-2026".to_owned(),
            battery: Some(Battery {
                percent: 84,
                is_charging: false,
            }),
        }
    }

    fn layout(options: &Options, window: Size, touch: Option<Touch>) -> Layout {
        let (slots, texts) = (slots(options, 8, true), texts());
        let sizes = Sizes::fitting(options, window, 1.0, &slots, &texts);
        Layout::new(sizes, &slots, &texts, touch, 1.0)
    }

    fn at(x: f32) -> Option<Touch> {
        Some(Touch {
            point: Point::new(x, 120.0),
            strength: 1.0,
        })
    }

    #[test]
    fn it_has_the_measures_of_the_picture() {
        let layout = layout(&Options::default(), WINDOW, None);
        let bar = layout.bar;
        assert_eq!((bar.height, bar.y + bar.height), (72.0, 152.0));
        // The one in the picture has a microphone too.
        assert!((770.0..=850.0).contains(&bar.width), "{}", bar.width);
        assert!((bar.center().x - 960.0).abs() < 1.0);
        let step = layout.spots[3].icon.x - layout.spots[2].icon.x;
        assert_eq!((layout.sizes.cell, step), (42.0, 54.0));
        assert_eq!(reserved_depth(&Options::default()), 88.0);
    }

    #[test]
    fn dividers_only_stand_between_buttons_and_texts() {
        let mut options = Options::default();
        let count = |options: &Options, programs| {
            let slots = slots(options, programs, true);
            slots.iter().filter(|slot| **slot == Slot::Divider).count()
        };
        assert_eq!((count(&options, 3), count(&options, 0)), (1, 1));
        for part in [Part::Arrow, Part::Battery, Part::Clock] {
            options.show(part, false);
        }
        assert_eq!(count(&options, 3), 0);
        options.show(Part::Clock, true);
        while options.parts[0] != Part::Clock {
            options.shift(Part::Clock, false);
        }
        assert_eq!(slots(&options, 1, false)[..2], [Slot::Clock, Slot::Divider]);
        assert!(!slots(&Options::default(), 1, false).contains(&Slot::Battery));
    }

    #[test]
    fn every_edge_shows_the_same_dock() {
        let bottom = layout(&Options::default(), WINDOW, None);
        for edge in [Edge::Left, Edge::Right] {
            let options = Options {
                edge,
                ..Options::default()
            };
            let side = layout(&options, Size::new(340.0, 1080.0), None);
            let expected = if edge == Edge::Left { 8.0 } else { 260.0 };
            assert_eq!((side.bar.x, side.bar.width), (expected, 72.0));
            assert_eq!(side.spots.len(), bottom.spots.len());
            assert!(side.spots.iter().all(|spot| {
                let cell = spot.cell;
                side.bar.x <= cell.x && cell.x + cell.width <= side.bar.x + side.bar.width
            }));
        }
        let attached = Options {
            is_floating: false,
            align: Align::Start,
            ..Options::default()
        };
        let bar = layout(&attached, WINDOW, None).bar;
        assert_eq!((bar.x, bar.y + bar.height), (0.0, 160.0));
    }

    #[test]
    fn too_many_programs_make_it_smaller() {
        let slots = slots(&Options::default(), 40, true);
        let sizes = Sizes::fitting(&Options::default(), WINDOW, 1.0, &slots, &texts());
        let layout = Layout::new(sizes, &slots, &texts(), None, 1.0);
        assert!(sizes.icon < 30.0);
        assert!(layout.bar.x >= 0.0 && layout.bar.x + layout.bar.width <= WINDOW.width);
    }

    #[test]
    fn what_is_under_the_mouse_stays_there_while_icons_grow() {
        let options = Options {
            growth: Growth::Lot,
            ..Options::default()
        };
        let rest = layout(&options, WINDOW, None);
        for x in (540..1380).step_by(7) {
            let x = x as f32;
            let grown = layout(&options, WINDOW, at(x));
            let point = Point::new(x, 120.0);
            assert_eq!(rest.hit(point), grown.hit(point), "at {x}");
        }
        let middle = rest.spots[5].icon.center();
        let grown = layout(&options, WINDOW, at(middle.x));
        assert!((grown.spots[5].icon.center().x - middle.x).abs() < 0.01);
        assert!((grown.spots[5].scale - 1.8).abs() < 0.01);
        assert!(grown.spots[4].scale > 1.3 && grown.spots[4].scale < 1.8);
        assert_eq!(grown.spots[0].cell.y + grown.spots[0].cell.height, 137.0);
        assert!(grown.spots[5].cell.y < grown.bar.y);
    }

    #[test]
    fn everything_stays_inside_the_window() {
        for growth in [Growth::Off, Growth::Lot] {
            for icon in [24, 30, 72] {
                let options = Options {
                    growth,
                    icon,
                    ..Options::default()
                };
                let window = Size::new(2560.0, window_depth(&options));
                let middle = window.width / 2.0;
                let layout = layout(&options, window, at(middle));
                let index = layout.hit(Point::new(middle, window.height - 30.0));
                let spot = layout.spots[index.unwrap()];
                assert!(layout.label(&spot, 100.0).y >= 0.0);
                assert!(spot.cell.y >= LABEL_HEIGHT, "{growth:?} {icon}");
            }
        }
    }

    #[test]
    fn the_mouse_finds_buttons_down_to_the_edge() {
        let layout = layout(&Options::default(), WINDOW, None);
        let spot = layout.spots[2];
        let x = spot.cell.center().x;
        assert_eq!(layout.hit(Point::new(x, 159.5)), Some(2));
        assert_eq!(layout.hit(Point::new(x, layout.bar.y - 1.0)), None);
        assert_eq!(layout.hit(Point::new(spot.cell.x - 5.0, 120.0)), Some(2));
        let end = layout.bar.x + layout.bar.width;
        assert_eq!(layout.hit(Point::new(end - 1.0, 120.0)), None);
    }

    #[test]
    fn a_hidden_dock_is_outside_of_the_screen() {
        let (slots, texts) = (slots(&Options::default(), 3, true), texts());
        let sizes = Sizes::fitting(&Options::default(), WINDOW, 1.0, &slots, &texts);
        let hidden = Layout::new(sizes, &slots, &texts, None, 0.0);
        assert_eq!(hidden.bar.y, WINDOW.height);
        let step = sizes.doorstep(hidden.bar);
        assert_eq!((step.y, step.height), (158.0, 2.0));
        assert_eq!(step.width, hidden.bar.width);
    }

    #[test]
    fn a_narrow_dock_makes_the_date_smaller() {
        let options = Options {
            edge: Edge::Left,
            icon: 24,
            ..Options::default()
        };
        let slots = slots(&options, 1, true);
        let window = Size::new(300.0, 1080.0);
        let sizes = Sizes::fitting(&options, window, 1.5, &slots, &texts());
        let size = sizes.clock_text(&texts());
        assert!(text_width(&texts().date, size) <= sizes.depth - 7.9);
        assert!(2.0 * LINE * sizes.text <= sizes.depth);
    }
}
