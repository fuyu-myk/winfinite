use crate::icon_store::IconStore;
use crate::island::motion::Shape;
use crate::island::pages::Pages;
use crate::island::reveal::Reveal;
use crate::island::timer::countdown;
use crate::island::{Activity, Face, Island, Tab};
use crate::launcher::Launcher;
use crate::look::Look;
use crate::view::launcher;
use crate::view::pages::{self, Contents};
use crate::view::panels::{
    Facts, background, bars, bars_width, battery_symbol, cover, glyph, scale, small, symbol,
};
use iced::advanced::text::{Paragraph as _, Renderer as TextRenderer};
use iced::alignment::Vertical;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{Background, Border, Center, Element, Fill, Font, Size, border, mouse};
use jiff::Zoned;
use std::time::Instant;
use winfinite_platform::power::Battery;

/// Between the island and the edge of the screen.
pub const GAP: f32 = 8.0;
/// Room for shapes that swing past their target.
const SWING: f32 = 24.0;
const PILL: f32 = 36.0;
/// The room beside the pages, and above and below them.
pub const SIDE: f32 = 22.0;
const EDGE: f32 = 14.0;
const TABS: f32 = 38.0;
const RADIUS: f32 = 28.0;
const BUBBLE_GAP: f32 = 6.0;
const LONGEST_TITLE: f32 = 150.0;
const LONGEST_NEWS: f32 = 230.0;

#[derive(Debug, Clone)]
pub enum Event {
    Launcher(launcher::Event),
    Pressed,
    Released,
    AskToHide(Activity),
    Open(Tab),
    Search,
    Settings,
    Page(pages::Event),
}

/// One part of the pill.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Cover,
    Symbol(char),
    Text(String),
    /// Text in the accent colour.
    Number(String),
    Bars,
    /// Separates what is going on from the clock.
    Gap,
}

/// What the pill shows, already measured.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pill {
    pieces: Vec<(Piece, f32)>,
    width: f32,
    first: Option<Activity>,
    second: Option<Activity>,
    has_battery: bool,
}

impl Pill {
    pub fn new(
        island: &Island,
        battery: Option<Battery>,
        time: &Zoned,
        now: Instant,
        look: &Look,
    ) -> Pill {
        let activities = island.activities(now);
        let first = activities.first().copied();
        let mut pieces = match first {
            Some(Activity::Music) => {
                let title = island.track().map_or("", |track| &track.title);
                let title = shorten(title, LONGEST_TITLE * scale(look), look);
                vec![Piece::Cover, Piece::Text(title), Piece::Bars, Piece::Gap]
            }
            Some(Activity::Timer) => {
                let left = if island.timer().is_done() {
                    "Time is up".to_owned()
                } else {
                    countdown(island.timer().left(now))
                };
                let symbol = Piece::Symbol(symbol::TIMER);
                vec![symbol, Piece::Number(left), Piece::Gap]
            }
            Some(Activity::Reminder) => told(symbol::BELL, island.reminder(), look),
            Some(Activity::Notice) => told(symbol::BELL, island.notice(), look),
            None => Vec::new(),
        };
        if let Some(battery) = battery {
            pieces.push(Piece::Symbol(battery_symbol(battery)));
            pieces.push(Piece::Text(format!("{}%", battery.percent)));
        }
        pieces.push(Piece::Text(time.strftime("%H:%M").to_string()));
        let pieces: Vec<(Piece, f32)> = pieces
            .into_iter()
            .map(|piece| {
                let width = piece.width(look);
                (piece, width)
            })
            .collect();
        let gaps = pieces.len().saturating_sub(1) as f32 * Pill::spacing(look);
        let padding = 2.0 * Pill::padding(first, look);
        Pill {
            width: pieces.iter().map(|(_, width)| width).sum::<f32>() + gaps + padding,
            pieces,
            first,
            second: activities.get(1).copied(),
            has_battery: battery.is_some(),
        }
    }

    fn spacing(look: &Look) -> f32 {
        8.0 * scale(look)
    }

    /// A cover follows the round end of the pill.
    fn padding(first: Option<Activity>, look: &Look) -> f32 {
        let padding = if first == Some(Activity::Music) {
            7.0
        } else {
            16.0
        };
        padding * scale(look)
    }

    pub fn has_bars(&self) -> bool {
        self.first == Some(Activity::Music)
    }
}

impl Piece {
    fn width(&self, look: &Look) -> f32 {
        let size = look.resolved.theme.text.detail;
        match self {
            Piece::Cover => 22.0 * scale(look),
            Piece::Symbol(_) => 16.0 * scale(look),
            Piece::Text(content) | Piece::Number(content) => measure(content, size, look.font),
            Piece::Bars => bars_width(look),
            Piece::Gap => 10.0 * scale(look),
        }
    }
}

/// Something that wants to be read.
fn told(symbol: char, text: Option<&str>, look: &Look) -> Vec<Piece> {
    let text = shorten(text.unwrap_or_default(), LONGEST_NEWS * scale(look), look);
    vec![Piece::Symbol(symbol), Piece::Number(text), Piece::Gap]
}

/// Everything that is needed for one picture.
pub struct Scene<'a> {
    pub island: &'a Island,
    pub shape: Shape,
    /// The shape that belongs to the present face.
    pub goal: Shape,
    pub window: Size,
    pub ground: &'a Look,
    pub look: &'a Look,
    pub leaving: Option<(Face, &'a Look)>,
    pub pill: &'a Pill,
    pub pages: &'a Pages,
    pub facts: Facts<'a>,
    pub launcher: &'a Launcher,
    pub icons: &'a IconStore,
}

/// What the pill covers at most, from the upper edge of the screen.
pub fn reach(look: &Look) -> Size {
    Size::new(400.0 * scale(look), GAP + PILL * scale(look))
}

/// Drawn back into the edge of the screen.
pub fn gone(look: &Look) -> Shape {
    Shape::new(120.0 * scale(look), 0.0, 0.0)
}

/// The size of a page with its tabs.
fn page_size(tab: Tab, pages: &Pages, has_battery: bool, look: &Look) -> Size {
    let height = pages::height(tab, pages, has_battery);
    Size::new(pages::WIDTH, TABS + height + 2.0 * EDGE) * scale(look)
}

pub fn shape(face: Face, pill: &Pill, pages: &Pages, launcher: &Launcher, look: &Look) -> Shape {
    let scale = scale(look);
    match face {
        Face::Pill => Shape {
            bubble: pill.second.map_or(0.0, |_| (PILL + BUBBLE_GAP) * scale),
            ..Shape::new(pill.width.ceil(), PILL * scale, PILL * scale / 2.0)
        },
        Face::Open(tab) => {
            let size = page_size(tab, pages, pill.has_battery, look);
            Shape::new(size.width, size.height, RADIUS)
        }
        Face::Search => {
            let size = launcher::size(launcher, look);
            Shape::new(size.width, size.height, RADIUS.min(size.height / 2.0))
        }
    }
}

/// How large the window has to be for every shape.
pub fn window(look: &Look) -> Size {
    let search = launcher::tallest(look);
    let scale = scale(look);
    Size::new(
        (search.width.max(pages::WIDTH * scale) + 2.0 * SWING).ceil(),
        (search
            .height
            .max((TABS + pages::TALLEST + 2.0 * EDGE) * scale)
            + GAP
            + SWING)
            .ceil(),
    )
}

pub fn view<'a>(scene: &Scene<'a>) -> Element<'a, Event> {
    let shape = scene.shape;
    let size = Size::new(shape.width, shape.height);
    let goal = Size::new(scene.goal.width, scene.goal.height);
    let mut layers = stack![Reveal::new(
        face(scene, scene.island.face(), scene.look),
        goal,
        size
    )];
    if let Some((face, look)) = scene.leaving {
        let scale = scale(look);
        let own = match face {
            Face::Open(tab) => page_size(tab, scene.pages, scene.pill.has_battery, look),
            _ => Size::new(scene.pill.width.ceil(), PILL * scale),
        };
        layers = layers.push(Reveal::new(self::face(scene, face, look), own, size).inactive());
    }
    let ground = scene.ground;
    let island = container(layers)
        .width(shape.width)
        .height(shape.height)
        .style(move |_| background(ground, shape.radius));
    // The gap closes when the island is drawn back.
    let pill = PILL * scale(ground);
    let gap = GAP * (shape.height / pill).min(1.0);
    let room = Space::new().width(shape.bubble);
    container(row![room, island, bubble(scene)])
        .padding(iced::padding::top(gap))
        .center_x(Fill)
        .into()
}

fn bubble<'a>(scene: &Scene<'a>) -> Element<'a, Event> {
    let look = scene.ground;
    let room = scene.shape.bubble;
    let side = room - BUBBLE_GAP * scale(look);
    let Some(activity) = scene.pill.second.filter(|_| side > 1.0) else {
        return Space::new().width(room).into();
    };
    let content: Element<'a, Event> = if side > 20.0 * scale(look) {
        glyph(activity_symbol(activity), look)
            .color(look.color(look.palette().accent))
            .into()
    } else {
        Space::new().into()
    };
    let circle = container(content)
        .center(side)
        .clip(true)
        .style(move |_| background(look, side / 2.0));
    let circle = mouse_area(circle)
        .interaction(mouse::Interaction::Pointer)
        .on_press(Event::Open(activity.tab()))
        .on_right_press(Event::AskToHide(activity));
    row![Space::new().width(room - side), circle].into()
}

fn face<'a>(scene: &Scene<'a>, face: Face, look: &'a Look) -> Element<'a, Event> {
    match face {
        Face::Pill => pill(scene, look),
        Face::Open(tab) => page(scene, tab, look),
        Face::Search => launcher::view(scene.launcher, scene.icons, look).map(Event::Launcher),
    }
}

fn pill<'a>(scene: &Scene<'a>, look: &'a Look) -> Element<'a, Event> {
    let first = scene.pill.first;
    let pieces = scene.pill.pieces.iter().map(|(piece, width)| {
        let content: Element<'a, Event> = match piece {
            Piece::Cover => cover(scene.facts, *width, look),
            Piece::Symbol(symbol) => glyph(*symbol, look).into(),
            Piece::Text(content) => small(content.as_str(), look).into(),
            Piece::Number(content) => small(content.as_str(), look)
                .color(look.color(look.palette().accent))
                .into(),
            Piece::Bars => bars(scene.facts, look),
            Piece::Gap => return Space::new().width(Fill).into(),
        };
        container(content).width(*width).into()
    });
    let content = row(pieces)
        .spacing(Pill::spacing(look))
        .padding([0.0, Pill::padding(first, look)])
        .height(Fill)
        .align_y(Center);
    let mut area = mouse_area(content)
        .interaction(mouse::Interaction::Pointer)
        .on_press(Event::Pressed)
        .on_release(Event::Released);
    if let Some(activity) = first {
        area = area.on_right_press(Event::AskToHide(activity));
    }
    area.into()
}

fn page<'a>(scene: &Scene<'a>, tab: Tab, look: &'a Look) -> Element<'a, Event> {
    let contents = Contents {
        pages: scene.pages,
        facts: scene.facts,
        icons: scene.icons,
    };
    let scale = scale(look);
    let page = pages::view(tab, contents, look).map(Event::Page);
    column![tabs(scene, tab, look), container(page).height(Fill)]
        .padding([EDGE * scale, SIDE * scale])
        .into()
}

fn tabs<'a>(scene: &Scene<'a>, shown: Tab, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let tab = |symbol, is_active: bool, event| -> Element<'a, Event> {
        let button = button(container(glyph(symbol, look)).center(Fill))
            .width(34.0 * scale)
            .height(24.0 * scale)
            .padding(0)
            .style(move |_, status| tab_style(look, is_active, status))
            .on_press(event);
        let side = 4.0 * scale;
        let dot = container(Space::new().width(side).height(side)).style(move |_| {
            let color = look.color(look.palette().text);
            container::Style {
                background: is_active.then_some(Background::Color(color)),
                border: border::rounded(side / 2.0),
                ..container::Style::default()
            }
        });
        column![button, dot].align_x(Center).into()
    };
    let pages = scene.pages.tabs.iter().map(|page| {
        let event = Event::Open(*page);
        tab(tab_symbol(*page), *page == shown, event)
    });
    let content = row(pages)
        .push(tab(symbol::SEARCH, false, Event::Search))
        .push(tab(symbol::SETTINGS, false, Event::Settings))
        .spacing(4.0 * scale);
    let edit = (shown == Tab::Overview).then(|| {
        let event = Event::Page(pages::Event::Overview(pages::OverviewEvent::Arrange));
        container(tab(symbol::EDIT, false, event)).align_right(Fill)
    });
    stack![container(content).center_x(Fill)]
        .push(edit)
        .height(TABS * scale)
        .into()
}

fn tab_style(look: &Look, is_active: bool, status: button::Status) -> button::Style {
    let palette = look.palette();
    let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let mut style = look.link(status);
    if is_active {
        style.text_color = look.color(palette.text);
    }
    if is_hovered {
        style.background = Some(Background::Color(look.color(palette.chip)));
    }
    style.border = Border {
        color: look.color(palette.accent),
        width: if is_active && look.is_high_contrast() {
            1.0
        } else {
            0.0
        },
        radius: border::radius(look.resolved.theme.shape.row_radius),
    };
    style
}

fn activity_symbol(activity: Activity) -> char {
    match activity {
        Activity::Reminder => symbol::BELL,
        _ => tab_symbol(activity.tab()),
    }
}

fn tab_symbol(tab: Tab) -> char {
    match tab {
        Tab::Overview => symbol::OVERVIEW,
        Tab::Music => symbol::MUSIC,
        Tab::Clipboard => symbol::CLIPBOARD,
        Tab::Shelf => symbol::SHELF,
        Tab::Notifications => symbol::BELL,
        Tab::Reminders => symbol::CALENDAR,
        Tab::Timer => symbol::TIMER,
    }
}

fn measure(content: &str, size: f32, font: Font) -> f32 {
    type Paragraph = <iced::Renderer as TextRenderer>::Paragraph;
    let text = iced::advanced::Text {
        content,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Default,
        align_y: Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: Wrapping::None,
    };
    Paragraph::with_text(text).min_width().ceil() + 1.0
}

/// Drops the end of a text that is too wide.
fn shorten(content: &str, width: f32, look: &Look) -> String {
    let size = look.resolved.theme.text.detail;
    let whole = measure(content, size, look.font);
    if whole <= width {
        return content.to_owned();
    }
    let count = content.chars().count();
    let mut kept = (count as f32 * width / whole) as usize + 1;
    loop {
        let start: String = content.chars().take(kept).collect();
        let short = format!("{}\u{2026}", start.trim_end());
        if kept <= 1 || measure(&short, size, look.font) <= width {
            return short;
        }
        kept -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winfinite_theme::{Environment, Library, resolve};

    fn look() -> Look {
        let theme = Library::new("missing").load("midnight").unwrap();
        Look::new(resolve(&theme, &Environment::default())).on_island(None)
    }

    #[test]
    fn long_titles_fit_into_the_pill() {
        let look = look();
        assert_eq!(shorten("Short", 150.0, &look), "Short");
        for title in [
            "A title that goes on and on and on and on",
            &"会議".repeat(40),
        ] {
            let short = shorten(title, 150.0, &look);
            assert!(short.ends_with('\u{2026}') && short.chars().count() > 5);
            assert!(measure(&short, 12.0, look.font) <= 150.0, "{short}");
        }
    }
}
