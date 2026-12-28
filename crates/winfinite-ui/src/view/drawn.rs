//! Shapes that text and boxes can't show.

use super::panels::{Event, rest_color, scale};
use crate::look::Look;
use iced::widget::canvas::{self, Action, Canvas, Frame, Geometry, LineCap, Path, Stroke};
use iced::{Color, Element, Event as Input, Fill, Point, Rectangle, Renderer, Size, Theme};
use iced::{mouse, touch};
use std::f32::consts::TAU;
use winfinite_platform::spectrum::{BANDS, Bands};

/// The length and the height of one swing.
const WAVE: Size = Size::new(15.0, 2.6);
/// Between two points of the line.
const STEP: f32 = 1.5;
const HANDLE: Size = Size::new(3.0, 15.0);

/// How far a piece of music is. It swings while the music plays, and can be held and moved.
pub struct Progress {
    /// In thousandths.
    pub share: u16,
    pub is_playing: bool,
    /// Moves the wave.
    pub beat: f32,
    pub color: Color,
    pub rest: Color,
    pub handle: Color,
    pub scale: f32,
}

impl Progress {
    pub fn view<'a>(self) -> Element<'a, Event> {
        let height = 20.0 * self.scale;
        Canvas::new(self).width(Fill).height(height).into()
    }

    fn wave(&self, end: f32, middle: f32) -> Path {
        let length = WAVE.width * self.scale;
        let height = if self.is_playing {
            WAVE.height * self.scale
        } else {
            0.0
        };
        // The line is calm at both ends, so that it starts and stops in the middle.
        let calm = |x: f32| (x.min(end - x) / (length / 2.0)).clamp(0.0, 1.0);
        let y = |x: f32| middle + height * calm(x) * ((x / length - self.beat * 0.6) * TAU).sin();
        Path::new(|path| {
            path.move_to(Point::new(0.0, middle));
            let steps = (end / STEP) as u32;
            for x in (1..=steps).map(|step| step as f32 * STEP) {
                path.line_to(Point::new(x, y(x)));
            }
        })
    }
}

fn share_of(cursor: mouse::Cursor, bounds: Rectangle) -> Option<u16> {
    let x = cursor.position()?.x - bounds.x;
    Some(((x / bounds.width).clamp(0.0, 1.0) * 1000.0) as u16)
}

impl canvas::Program<Event> for Progress {
    /// Whether it is held.
    type State = bool;

    fn update(
        &self,
        is_held: &mut bool,
        event: &Input,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Event>> {
        let event = match event {
            Input::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Input::Touch(touch::Event::FingerPressed { .. })
                if cursor.is_over(bounds) =>
            {
                *is_held = true;
                Event::SeekTo(share_of(cursor, bounds)?)
            }
            Input::Mouse(mouse::Event::CursorMoved { .. })
            | Input::Touch(touch::Event::FingerMoved { .. })
                if *is_held =>
            {
                Event::SeekTo(share_of(cursor, bounds)?)
            }
            Input::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Input::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
                if *is_held =>
            {
                *is_held = false;
                Event::SeekDone
            }
            _ => return None,
        };
        Some(Action::publish(event).and_capture())
    }

    fn draw(
        &self,
        _: &bool,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let middle = bounds.height / 2.0;
        let handle = HANDLE * self.scale;
        let end = f32::from(self.share) / 1000.0 * (bounds.width - handle.width);
        let line = |color| {
            Stroke::default()
                .with_color(color)
                .with_width(2.4 * self.scale)
                .with_line_cap(LineCap::Round)
        };
        let gap = 4.0 * self.scale;
        let rest = end + handle.width + gap;
        if rest < bounds.width {
            let rest = Path::line(
                Point::new(rest, middle),
                Point::new(bounds.width - self.scale, middle),
            );
            frame.stroke(&rest, line(self.rest));
        }
        if end > gap {
            frame.stroke(&self.wave(end - gap, middle), line(self.color));
        }
        let corner = Point::new(end, middle - handle.height / 2.0);
        let radius = (handle.width / 2.0).into();
        let handle = Path::rounded_rectangle(corner, handle, radius);
        frame.fill(&handle, self.handle);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        is_held: &bool,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if *is_held {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// The solid symbols of a player, which icon fonts only have as outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Player {
    Back,
    Play,
    Pause,
    Forward,
}

struct Symbol {
    kind: Player,
    color: Color,
}

pub fn player<'a, E: 'a>(kind: Player, side: f32, color: Color) -> Element<'a, E> {
    Canvas::new(Symbol { kind, color })
        .width(side)
        .height(side)
        .into()
}

impl<E> canvas::Program<E> for Symbol {
    type State = ();

    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        // The shapes below are drawn on a field of ten by ten.
        let unit = bounds.width / 10.0;
        let at = |x: f32, y: f32| Point::new(x * unit, y * unit);
        let triangle = |from: f32, to: f32, half: f32| {
            Path::new(|path| {
                path.move_to(at(from, 5.0 - half));
                path.line_to(at(to, 5.0));
                path.line_to(at(from, 5.0 + half));
                path.close();
            })
        };
        let bar = |x: f32| {
            let size = Size::new(2.4 * unit, 8.4 * unit);
            Path::rounded_rectangle(at(x, 0.8), size, (0.6 * unit).into())
        };
        let shapes = match self.kind {
            Player::Back => vec![triangle(5.2, 0.4, 3.2), triangle(9.8, 5.0, 3.2)],
            Player::Forward => vec![triangle(0.2, 5.0, 3.2), triangle(4.8, 9.6, 3.2)],
            Player::Play => vec![triangle(1.6, 9.2, 4.4)],
            Player::Pause => vec![bar(1.7), bar(5.9)],
        };
        // Outlines with round corners take the edge off the triangles.
        let edge = Stroke::default()
            .with_color(self.color)
            .with_width(0.7 * unit)
            .with_line_join(canvas::LineJoin::Round);
        for shape in &shapes {
            frame.fill(shape, self.color);
            if !matches!(self.kind, Player::Pause) {
                frame.stroke(shape, edge);
            }
        }
        vec![frame.into_geometry()]
    }
}

struct Spectrum {
    bands: Bands,
    color: Color,
    scale: f32,
}

/// The tones that play now, from low to high.
pub fn spectrum<'a, E: 'a>(bands: Bands, color: Color, look: &Look) -> Element<'a, E> {
    let scale = scale(look);
    let width = (BANDS as f32 * 7.0 - 3.0) * scale;
    Canvas::new(Spectrum {
        bands,
        color,
        scale,
    })
    .width(width)
    .height(26.0 * scale)
    .into()
}

impl<E> canvas::Program<E> for Spectrum {
    type State = ();

    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let width = 4.0 * self.scale;
        for (index, band) in self.bands.iter().enumerate() {
            let height = (width * 0.75).max(band.clamp(0.0, 1.0) * bounds.height);
            let corner = Point::new(index as f32 * 7.0 * self.scale, bounds.height - height);
            let radius = (width / 2.0).min(height / 2.0).into();
            let bar = Path::rounded_rectangle(corner, Size::new(width, height), radius);
            frame.fill(&bar, self.color);
        }
        vec![frame.into_geometry()]
    }
}

pub fn progress<'a>(
    share: u16,
    is_playing: bool,
    beat: f32,
    color: Color,
    look: &Look,
) -> Element<'a, Event> {
    Progress {
        share,
        is_playing,
        beat,
        color,
        rest: look.color(rest_color(look)),
        handle: look.color(look.palette().text),
        scale: scale(look),
    }
    .view()
}
