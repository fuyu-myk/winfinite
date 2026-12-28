//! Draws the dock and tells what the mouse does there.

use super::panels::{battery_symbol, symbol};
use crate::dock::colors::Colors;
use crate::dock::icons::Icons;
use crate::dock::layout::{Layout, Slot, Spot, Texts, text_width};
use crate::dock::options::{Edge, Growth, Mark, Options};
use crate::dock::programs::Button;
use iced::advanced::image::{FilterMethod, Handle, Image, Renderer as _};
use iced::advanced::layout::{Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{Alignment, LineHeight, Renderer as _, Shaping, Text, Wrapping};
use iced::advanced::widget::Tree;
use iced::advanced::{self, Clipboard, Renderer as _, Shell, Widget, mouse};
use iced::alignment::Vertical;
use iced::font::Weight;
use iced::{Border, Color, Element, Event as Input, Font, Length, Pixels, Point, Rectangle};
use iced::{Renderer, Size, Theme, border};
use winfinite_platform::window::Handle as Window;

const SYMBOLS: Font = if cfg!(windows) {
    Font::with_name("Segoe Fluent Icons")
} else {
    Font::DEFAULT
};
/// An arrow that points up.
const UP: char = '\u{e70e}';

/// What the mouse did, and where in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Moved(Point),
    Left,
    Pressed(Point),
    Released(Point),
    /// The middle button.
    Middle(Point),
    Menu(Point),
}

/// Which moves of the mouse are worth a new picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wakes {
    /// Only those to another button.
    ForSlots,
    Always,
    /// Someone else looks at the mouse already.
    Never,
}

/// Everything that is shown.
pub struct Scene<'a> {
    pub layout: Layout,
    pub buttons: &'a [Button],
    pub texts: &'a Texts,
    pub icons: &'a Icons,
    pub options: &'a Options,
    pub colors: Colors,
    pub front: Option<Window>,
    /// How many news every button has.
    pub badges: Vec<u32>,
    /// The spot under the mouse.
    pub hovered: Option<usize>,
    /// The button that is moved, and the mouse.
    pub dragged: Option<(usize, Point)>,
    pub has_label: bool,
    pub wakes: Wakes,
    pub font: Font,
    /// Pixels for each logical one.
    pub scale: f32,
}

impl<'a> From<Scene<'a>> for Element<'a, Event> {
    fn from(scene: Scene<'a>) -> Self {
        Element::new(scene)
    }
}

impl Widget<Event, Theme, Renderer> for Scene<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &Limits) -> Node {
        Node::new(limits.max())
    }

    fn update(
        &mut self,
        _: &mut Tree,
        input: &Input,
        _: advanced::Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Event>,
        _: &Rectangle,
    ) {
        let point = cursor.position();
        let event = match input {
            Input::Mouse(mouse::Event::CursorLeft) => Some(Event::Left),
            Input::Mouse(mouse::Event::CursorMoved { position }) => self
                .is_worth_a_picture(*position)
                .then_some(Event::Moved(*position)),
            Input::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                point.map(Event::Pressed)
            }
            Input::Mouse(mouse::Event::ButtonReleased(button)) => {
                point.and_then(|point| match button {
                    mouse::Button::Left => Some(Event::Released(point)),
                    mouse::Button::Middle => Some(Event::Middle(point)),
                    mouse::Button::Right => Some(Event::Menu(point)),
                    _ => None,
                })
            }
            _ => None,
        };
        if let Some(event) = event {
            shell.publish(event);
        }
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: advanced::Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.draw_bar(renderer);
        for (index, spot) in self.layout.spots.iter().enumerate() {
            self.draw_spot(renderer, index, spot);
        }
        // Everything in a layer lies above the icons of the one before.
        renderer.with_layer(*viewport, |renderer| {
            for spot in &self.layout.spots {
                self.draw_badge(renderer, spot);
            }
            self.draw_label(renderer);
        });
        renderer.with_layer(*viewport, |renderer| self.draw_dragged(renderer));
    }
}

fn paint(color: winfinite_theme::Color) -> Color {
    Color::from_rgba8(color.red, color.green, color.blue, color.opacity())
}

fn fill(renderer: &mut Renderer, bounds: Rectangle, radius: f32, color: winfinite_theme::Color) {
    let quad = Quad {
        bounds,
        border: border::rounded(radius),
        ..Quad::default()
    };
    renderer.fill_quad(quad, paint(color));
}

/// One line of text.
struct Line {
    content: String,
    size: f32,
    font: Font,
    color: winfinite_theme::Color,
}

impl Line {
    /// Writes it into the middle of an area.
    fn draw(self, renderer: &mut Renderer, area: Rectangle) {
        let text = Text {
            content: self.content,
            bounds: Size::new(area.width + 40.0, area.height + 10.0),
            size: Pixels(self.size),
            line_height: LineHeight::default(),
            font: self.font,
            align_x: Alignment::Center,
            align_y: Vertical::Center,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        };
        renderer.fill_text(text, area.center(), paint(self.color), Rectangle::INFINITE);
    }
}

impl Scene<'_> {
    fn is_worth_a_picture(&self, point: Point) -> bool {
        match self.wakes {
            Wakes::Never => false,
            Wakes::Always => true,
            Wakes::ForSlots => self.layout.hit(point) != self.hovered,
        }
    }

    fn line(&self, content: impl Into<String>, size: f32, color: winfinite_theme::Color) -> Line {
        Line {
            content: content.into(),
            size,
            font: self.font,
            color,
        }
    }

    fn symbol(&self, symbol: char, size: f32) -> Line {
        Line {
            font: SYMBOLS,
            ..self.line(symbol, size, self.colors.text)
        }
    }

    fn draw_bar(&self, renderer: &mut Renderer) {
        let bar = self.layout.bar;
        let radius = f32::from(self.options.radius).min(bar.width.min(bar.height) / 2.0);
        let quad = Quad {
            bounds: bar,
            border: Border {
                color: paint(self.colors.border),
                width: if self.options.has_border { 1.0 } else { 0.0 },
                radius: self.corners(radius),
            },
            ..Quad::default()
        };
        renderer.fill_quad(quad, paint(self.colors.bar));
    }

    /// Corners at the edge of the screen are square.
    fn corners(&self, radius: f32) -> border::Radius {
        if self.options.is_floating {
            return border::radius(radius);
        }
        match self.options.edge {
            Edge::Bottom => border::top(radius),
            Edge::Left => border::right(radius),
            Edge::Right => border::left(radius),
        }
    }

    fn draw_spot(&self, renderer: &mut Renderer, index: usize, spot: &Spot) {
        // Growing shows it already.
        let is_hovered = self.hovered == Some(index) && self.options.growth == Growth::Off;
        let radius = 0.19 * spot.cell.width.min(spot.cell.height);
        let is_front = matches!(spot.slot, Slot::Program(button) if self.is_front(button));
        let is_button = !matches!(spot.slot, Slot::Divider | Slot::Battery);
        if is_button && (is_hovered || is_front) {
            let color = if is_front {
                self.colors.selection
            } else {
                self.colors.hover
            };
            let square = self.square(spot).intersection(&self.layout.bar);
            fill(renderer, square.unwrap_or_default(), radius, color);
        }
        let texts = self.texts;
        let icon = spot.icon.width;
        match spot.slot {
            Slot::Start => self.draw_start(renderer, spot.icon),
            Slot::Search => self
                .symbol(symbol::SEARCH, icon * 0.86)
                .draw(renderer, spot.icon),
            Slot::Program(button) => self.draw_program(renderer, button, spot),
            Slot::Divider => fill(
                renderer,
                self.layout.divider(spot),
                0.0,
                self.colors.text.with_opacity(0.28),
            ),
            Slot::Arrow => self
                .symbol(UP, self.layout.sizes.icon * 0.5)
                .draw(renderer, spot.cell),
            Slot::Battery => self.draw_battery(renderer, spot.cell),
            Slot::Clock => {
                let size = self.layout.sizes.clock_text(texts);
                let time = self.line(&texts.time, size, self.colors.text);
                let date = self.line(&texts.date, size, self.colors.muted);
                draw_two(renderer, spot.cell, time, date);
            }
        }
    }

    /// Texts get a square that is as deep as those of the icons.
    fn square(&self, spot: &Spot) -> Rectangle {
        let sizes = &self.layout.sizes;
        let extra = (sizes.depth - sizes.cell) / 2.0;
        match spot.slot {
            Slot::Arrow | Slot::Battery | Slot::Clock => {
                if spot.cell.height > sizes.cell && spot.cell.height >= sizes.depth {
                    spot.cell.shrink([extra, 0.0]).expand([0.0, 6.0])
                } else {
                    spot.cell.shrink([0.0, extra / 2.0]).expand([3.0, 0.0])
                }
            }
            _ => spot.cell,
        }
    }

    /// Four small squares.
    fn draw_start(&self, renderer: &mut Renderer, icon: Rectangle) {
        let side = (icon.width * 0.36).round();
        let space = (icon.width * 0.09).round().max(1.0);
        let start = Point::new(
            (icon.center_x() - side - space / 2.0).round(),
            (icon.center_y() - side - space / 2.0).round(),
        );
        for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let corner = Point::new(
                start.x + column * (side + space),
                start.y + row * (side + space),
            );
            let square = Rectangle::new(corner, Size::new(side, side));
            fill(renderer, square, side * 0.22, self.colors.accent);
        }
    }

    fn is_front(&self, button: usize) -> bool {
        let button = self.buttons.get(button);
        button.is_some_and(|button| {
            self.front
                .is_some_and(|front| button.windows.contains(&front))
        })
    }

    fn draw_program(&self, renderer: &mut Renderer, index: usize, spot: &Spot) {
        let Some(button) = self.buttons.get(index) else {
            return;
        };
        let is_dragged = self.dragged.is_some_and(|(dragged, _)| dragged == index);
        if !is_dragged {
            self.draw_icon(renderer, button, spot.icon, spot.scale, 1.0);
        }
        if button.windows.is_empty() {
            return;
        }
        let is_front = self.is_front(index);
        let (length, thickness) = match (self.options.mark, is_front) {
            (Mark::None, _) => return,
            (Mark::Dot, false) => (0.3, 0.13),
            (Mark::Dot, true) => (0.8, 0.13),
            (Mark::Line, false) => (0.6, 0.08),
            (Mark::Line, true) => (1.2, 0.1),
        };
        let mark = self.layout.mark(spot, length, thickness);
        let color = if is_front {
            self.colors.accent
        } else {
            self.colors.muted
        };
        fill(renderer, mark, mark.width.min(mark.height) / 2.0, color);
    }

    fn draw_icon(
        &self,
        renderer: &mut Renderer,
        button: &Button,
        area: Rectangle,
        scale: f32,
        opacity: f32,
    ) {
        let Some(picture) = self.icons.get(&button.key()) else {
            let letter = button.name.chars().next().unwrap_or('?').to_uppercase();
            fill(renderer, area, area.width * 0.2, self.colors.hover);
            let line = self.line(letter.to_string(), area.width * 0.55, self.colors.text);
            return line.draw(renderer, area);
        };
        // At its own size every pixel stays as it is.
        let is_resting = scale <= 1.001 && self.is_exact(&picture.rest, area);
        let (handle, filter, corner) = if is_resting {
            let snap = |value: f32| (value * self.scale).round() / self.scale;
            let corner = Point::new(snap(area.x), snap(area.y));
            (&picture.rest, FilterMethod::Nearest, corner)
        } else {
            (&picture.grown, FilterMethod::Linear, area.position())
        };
        let image = Image::from(handle)
            .filter_method(filter)
            .opacity(opacity)
            .snap(is_resting);
        let bounds = Rectangle::new(corner, area.size());
        renderer.draw_image(image, bounds, Rectangle::INFINITE);
    }

    /// The size was just changed otherwise, and the new pictures are on their way.
    fn is_exact(&self, picture: &Handle, area: Rectangle) -> bool {
        let side = (area.width * self.scale).round() as u32;
        matches!(picture, Handle::Rgba { width, height, .. } if side == *width.max(height))
    }

    fn draw_battery(&self, renderer: &mut Renderer, cell: Rectangle) {
        let Some(battery) = self.texts.battery else {
            return;
        };
        let size = self.layout.sizes.text;
        let glyph = self.symbol(battery_symbol(battery), size * 1.35);
        let percent = self.line(format!("{}%", battery.percent), size, self.colors.text);
        if cell.height < self.layout.sizes.depth {
            return draw_two(renderer, cell, glyph, percent);
        }
        let left = Rectangle {
            width: size * 1.6,
            ..cell
        };
        let right = Rectangle {
            x: left.x + left.width,
            width: cell.width - left.width,
            ..cell
        };
        glyph.draw(renderer, left);
        percent.draw(renderer, right);
    }

    fn draw_badge(&self, renderer: &mut Renderer, spot: &Spot) {
        const MOST: u32 = 99;
        let Slot::Program(button) = spot.slot else {
            return;
        };
        let is_dragged = self.dragged.is_some_and(|(dragged, _)| dragged == button);
        let count = self.badges.get(button).copied().unwrap_or(0);
        if count == 0 || is_dragged {
            return;
        }
        let content = if count > MOST {
            format!("{MOST}+")
        } else {
            count.to_string()
        };
        let icon = spot.icon;
        let height = (icon.width * 0.62).round();
        let size = height * 0.68;
        let width = (text_width(&content, size) + height * 0.45)
            .max(height)
            .round();
        let corner = Point::new(
            (icon.x + icon.width * 0.92 - width / 2.0).round(),
            (icon.y + icon.height * 0.1 - height / 2.0).round(),
        );
        let area = Rectangle::new(corner, Size::new(width, height));
        fill(renderer, area, height / 2.0, self.colors.badge);
        let line = Line {
            font: Font {
                weight: Weight::Bold,
                ..self.font
            },
            ..self.line(content, size, self.colors.badge_text)
        };
        line.draw(renderer, area);
    }

    fn draw_label(&self, renderer: &mut Renderer) {
        const SIZE: f32 = 13.0;
        const MARGIN: f32 = 12.0;
        let spot = self.hovered.and_then(|index| self.layout.spots.get(index));
        let Some(spot) = spot.filter(|_| self.has_label && self.dragged.is_none()) else {
            return;
        };
        let name = match spot.slot {
            Slot::Start => "Start",
            Slot::Search => "Search",
            Slot::Arrow => "Windows taskbar",
            Slot::Program(button) => match self.buttons.get(button) {
                Some(button) => &button.name,
                None => return,
            },
            Slot::Battery | Slot::Clock | Slot::Divider => return,
        };
        let content = shorten(name, SIZE, 216.0);
        let width = text_width(&content, SIZE) + 2.0 * MARGIN;
        let area = self.layout.label(spot, width);
        let quad = Quad {
            bounds: area,
            border: Border {
                color: paint(self.colors.border),
                width: 1.0,
                radius: border::radius(8),
            },
            ..Quad::default()
        };
        renderer.fill_quad(quad, paint(self.colors.label));
        self.line(content, SIZE, self.colors.text)
            .draw(renderer, area);
    }

    fn draw_dragged(&self, renderer: &mut Renderer) {
        let Some((index, mouse)) = self.dragged else {
            return;
        };
        if let Some(button) = self.buttons.get(index) {
            let side = self.layout.sizes.icon;
            let corner = Point::new(mouse.x - side / 2.0, mouse.y - side / 2.0);
            let area = Rectangle::new(corner, Size::new(side, side));
            self.draw_icon(renderer, button, area, 1.0, 0.85);
        }
    }
}

fn draw_two(renderer: &mut Renderer, area: Rectangle, first: Line, second: Line) {
    let distance = first.size.max(second.size) * 0.64;
    let part = |offset: f32| Rectangle {
        y: (area.y + offset).round(),
        ..area
    };
    first.draw(renderer, part(-distance));
    second.draw(renderer, part(distance));
}

fn shorten(text: &str, size: f32, width: f32) -> String {
    if text_width(text, size) <= width {
        return text.to_owned();
    }
    let mut short = String::new();
    for letter in text.chars() {
        short.push(letter);
        if text_width(&short, size) > width - size * 1.5 {
            break;
        }
    }
    format!("{}...", short.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_are_cut() {
        assert_eq!(shorten("Notes", 13.0, 200.0), "Notes");
        let short = shorten(&"Notes ".repeat(20), 13.0, 200.0);
        assert!(short.ends_with("...") && text_width(&short, 13.0) <= 205.0);
    }
}
