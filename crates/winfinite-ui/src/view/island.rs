use crate::icon_store::IconStore;
use crate::island::motion::Shape;
use crate::island::reveal::Reveal;
use crate::island::timer::{PRESETS, clock, countdown};
use crate::island::{Activity, Face, Island};
use crate::launcher::Launcher;
use crate::look::{Look, line};
use crate::view::launcher;
use iced::advanced::text::{Paragraph as _, Renderer as TextRenderer};
use iced::alignment::Vertical;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, image, mouse_area, row, slider, stack, text};
use iced::{Background, Border, Center, Color, Element, Fill, Font, Size, border, mouse};
use jiff::Zoned;
use std::time::{Duration, Instant};
use winfinite_platform::media::{MediaCommand, Track};
use winfinite_platform::power::Battery;

/// Between the island and the edge of the screen.
pub const GAP: f32 = 8.0;
/// Room for shapes that swing past their target.
const SWING: f32 = 24.0;
/// The sizes below are meant for small text of this size, and grow with it.
const NORMAL_TEXT: f32 = 12.0;
const PILL: f32 = 36.0;
const PANEL: Size = Size::new(420.0, 212.0);
const RADIUS: f32 = 28.0;
const BUBBLE_GAP: f32 = 6.0;
const LONGEST_TITLE: f32 = 150.0;
const BAR_HEIGHTS: [f32; 4] = [0.9, 1.7, 1.2, 2.1];

const SYMBOLS: Font = if cfg!(windows) {
    Font::with_name("Segoe Fluent Icons")
} else {
    Font::DEFAULT
};

mod symbol {
    pub const MUSIC: char = '\u{ec4f}';
    pub const TIMER: char = '\u{e916}';
    pub const SEARCH: char = '\u{e721}';
    pub const SETTINGS: char = '\u{e713}';
    pub const PLAY: char = '\u{e768}';
    pub const PAUSE: char = '\u{e769}';
    pub const PREVIOUS: char = '\u{e892}';
    pub const NEXT: char = '\u{e893}';
    pub const STOP: char = '\u{e711}';
    pub const LESS: char = '\u{e738}';
    pub const MORE: char = '\u{e710}';
}

#[derive(Debug, Clone)]
pub enum Event {
    Launcher(launcher::Event),
    Pressed,
    Released,
    AskToHide(Activity),
    Open(Activity),
    Search,
    Settings,
    Media(MediaCommand),
    SeekTo(u16),
    SeekDone,
    Timer(TimerEvent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerEvent {
    Minutes(u64),
    Add(i64),
    Toggle,
    Cancel,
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
    pub battery: Option<Battery>,
    pub cover: Option<&'a image::Handle>,
    pub seek: Option<u16>,
    pub beat: f32,
    pub now: Instant,
    pub time: &'a Zoned,
    pub launcher: &'a Launcher,
    pub icons: &'a IconStore,
}

pub fn scale(look: &Look) -> f32 {
    look.resolved.theme.text.detail / NORMAL_TEXT
}

/// Drawn back into the edge of the screen.
pub fn gone(look: &Look) -> Shape {
    Shape::new(120.0 * scale(look), 0.0, 0.0)
}

pub fn shape(face: Face, pill: &Pill, launcher: &Launcher, look: &Look) -> Shape {
    let scale = scale(look);
    match face {
        Face::Pill => Shape {
            bubble: pill.second.map_or(0.0, |_| (PILL + BUBBLE_GAP) * scale),
            ..Shape::new(pill.width.ceil(), PILL * scale, PILL * scale / 2.0)
        },
        Face::Panel(_) => Shape::new(PANEL.width * scale, PANEL.height * scale, RADIUS),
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
        (search.width.max(PANEL.width * scale) + 2.0 * SWING).ceil(),
        (search.height.max(PANEL.height * scale) + GAP + SWING).ceil(),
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
            Face::Pill => Size::new(scene.pill.width.ceil(), PILL * scale),
            _ => PANEL * scale,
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

fn background(look: &Look, radius: f32) -> container::Style {
    let palette = look.palette();
    container::Style {
        background: Some(Background::Color(look.color(palette.background))),
        border: Border {
            color: look.color(palette.border),
            width: look.resolved.theme.shape.border,
            radius: border::radius(radius),
        },
        ..container::Style::default()
    }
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
        .on_press(Event::Open(activity))
        .on_right_press(Event::AskToHide(activity));
    row![Space::new().width(room - side), circle].into()
}

fn face<'a>(scene: &Scene<'a>, face: Face, look: &'a Look) -> Element<'a, Event> {
    match face {
        Face::Pill => pill(scene, look),
        Face::Panel(activity) => panel(scene, activity, look),
        Face::Search => launcher::view(scene.launcher, scene.icons, look).map(Event::Launcher),
    }
}

fn pill<'a>(scene: &Scene<'a>, look: &'a Look) -> Element<'a, Event> {
    let first = scene.pill.first;
    let pieces = scene.pill.pieces.iter().map(|(piece, width)| {
        let content: Element<'a, Event> = match piece {
            Piece::Cover => cover(scene, *width, look),
            Piece::Symbol(symbol) => glyph(*symbol, look).into(),
            Piece::Text(content) => small(content.as_str(), look).into(),
            Piece::Number(content) => small(content.as_str(), look)
                .color(look.color(look.palette().accent))
                .into(),
            Piece::Bars => bars(scene, look),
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

fn panel<'a>(scene: &Scene<'a>, activity: Activity, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let content = match (activity, scene.island.track()) {
        (Activity::Music, Some(track)) => music(scene, track, look),
        (Activity::Music, None) => {
            let note = small("Nothing is playing", look).color(look.color(look.palette().muted));
            container(note).center(Fill).into()
        }
        (Activity::Timer, _) => timer(scene, look),
    };
    column![header(scene, activity, look), content]
        .spacing(12.0 * scale)
        .padding([14.0 * scale, 20.0 * scale])
        .into()
}

fn header<'a>(scene: &Scene<'a>, shown: Activity, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let tab = |symbol, is_active, event| {
        button(container(glyph(symbol, look)).center(Fill))
            .width(34.0 * scale)
            .height(28.0 * scale)
            .padding(0)
            .style(move |_, status| tab_style(look, is_active, status))
            .on_press(event)
    };
    let tabs = Activity::ALL.map(|activity| {
        let symbol = activity_symbol(activity);
        tab(symbol, activity == shown, Event::Open(activity)).into()
    });
    let muted = look.color(look.palette().muted);
    let mut facts = row![].spacing(8.0 * scale).align_y(Center);
    if let Some(battery) = scene.battery {
        facts = facts.push(glyph(battery_symbol(battery), look).color(muted));
        facts = facts.push(small(format!("{}%", battery.percent), look).color(muted));
    }
    facts = facts.push(small(scene.time.strftime("%a %-d %b").to_string(), look).color(muted));
    facts = facts.push(small(scene.time.strftime("%H:%M").to_string(), look));
    row![
        row(tabs).spacing(4.0 * scale),
        tab(symbol::SEARCH, false, Event::Search),
        tab(symbol::SETTINGS, false, Event::Settings),
        Space::new().width(Fill),
        facts,
    ]
    .spacing(4.0 * scale)
    .align_y(Center)
    .into()
}

fn music<'a>(scene: &Scene<'a>, track: &'a Track, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let muted = look.color(look.palette().muted);
    let names = column![
        text(&track.title)
            .size(look.resolved.theme.text.name * 1.15)
            .font(look.font)
            .wrapping(Wrapping::None),
        small(track.artist.as_str(), look).color(muted),
    ]
    .spacing(4.0 * scale);
    let names = container(names).width(Fill).clip(true);
    let piece = row![cover(scene, 68.0 * scale, look), names, bars(scene, look)]
        .spacing(14.0 * scale)
        .align_y(Center);
    let toggle = if track.is_playing {
        symbol::PAUSE
    } else {
        symbol::PLAY
    };
    let controls = row![
        round(symbol::PREVIOUS, Event::Media(MediaCommand::Previous), look),
        round(toggle, Event::Media(MediaCommand::Toggle), look),
        round(symbol::NEXT, Event::Media(MediaCommand::Next), look),
    ]
    .spacing(16.0 * scale);
    column![
        piece,
        progress(scene, track, look),
        container(controls).center_x(Fill)
    ]
    .spacing(10.0 * scale)
    .into()
}

/// Some programs don't tell how long a piece is, such as radio stations.
fn progress<'a>(scene: &Scene<'a>, track: &Track, look: &'a Look) -> Element<'a, Event> {
    let height = line(look.resolved.theme.text.detail);
    if track.length.is_zero() {
        return Space::new().height(height).into();
    }
    let now = track.position(scene.now);
    let share = (now.as_secs_f32() / track.length.as_secs_f32() * 1000.0) as u16;
    let share = scene.seek.unwrap_or(share);
    let position = scene
        .seek
        .map_or(now, |share| track.length * u32::from(share) / 1000);
    let muted = look.color(look.palette().muted);
    let time = |time: Duration| small(clock(time.as_secs()), look).color(muted);
    let rail = slider(0..=1000, share, Event::SeekTo)
        .on_release(Event::SeekDone)
        .height(14.0 * scale(look))
        .style(move |_, _| rail_style(look));
    row![time(position), rail, time(track.length)]
        .spacing(10.0 * scale(look))
        .height(height)
        .align_y(Center)
        .into()
}

fn timer<'a>(scene: &Scene<'a>, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let timer = scene.island.timer();
    let palette = look.palette();
    let left = text(countdown(timer.left(scene.now)))
        .size(look.resolved.theme.text.query * 2.0)
        .font(look.font)
        .color(look.color(if timer.is_active() {
            palette.accent
        } else {
            palette.text
        }));
    let toggle = if timer.is_running() {
        symbol::PAUSE
    } else {
        symbol::PLAY
    };
    let event = |event| Event::Timer(event);
    let mut controls = row![
        round(symbol::LESS, event(TimerEvent::Add(-1)), look),
        round(symbol::MORE, event(TimerEvent::Add(1)), look),
        round(toggle, event(TimerEvent::Toggle), look),
    ]
    .spacing(8.0 * scale);
    if timer.is_active() {
        controls = controls.push(round(symbol::STOP, event(TimerEvent::Cancel), look));
    }
    // A part without any width would take all of it.
    let share = ((timer.progress(scene.now) * 1000.0) as u16).clamp(1, 999);
    let done = container(Space::new().width(Fill).height(4.0 * scale))
        .style(move |_| bar_style(look.color(look.palette().accent)));
    let rest = container(Space::new().width(Fill).height(4.0 * scale))
        .style(move |_| bar_style(look.color(rest_color(look))));
    let bar = row![
        container(done).width(iced::FillPortion(share)),
        container(rest).width(iced::FillPortion(1000 - share)),
    ];
    let presets = PRESETS.map(|minutes| {
        let is_chosen = timer.length() == Duration::from_secs(minutes * 60);
        button(container(small(format!("{minutes} min"), look)).center(Fill))
            .width(Fill)
            .height(30.0 * scale)
            .padding(0)
            .style(move |_, status| look.chip(is_chosen, status))
            .on_press(event(TimerEvent::Minutes(minutes)))
            .into()
    });
    column![
        row![left, Space::new().width(Fill), controls].align_y(Center),
        bar,
        row(presets).spacing(8.0 * scale),
    ]
    .spacing(25.0 * scale)
    .into()
}

fn cover<'a>(scene: &Scene<'a>, side: f32, look: &'a Look) -> Element<'a, Event> {
    let radius = side * 0.18;
    if let Some(cover) = scene.cover {
        let picture = image(cover.clone())
            .width(side)
            .height(side)
            .border_radius(radius)
            .opacity(look.strength);
        return container(picture).center(side).into();
    }
    container(glyph(symbol::MUSIC, look))
        .center(side)
        .style(move |_| container::Style {
            border: border::rounded(radius),
            ..look.icon_placeholder()
        })
        .into()
}

fn bars_width(look: &Look) -> f32 {
    let count = BAR_HEIGHTS.len() as f32;
    (count * 3.0 + (count - 1.0) * 2.0) * scale(look)
}

/// Moves while music plays. It doesn't listen to the sound.
fn bars<'a>(scene: &Scene<'a>, look: &'a Look) -> Element<'a, Event> {
    let is_playing = scene.island.track().is_some_and(|track| track.is_playing);
    let scale = scale(look);
    let bars = BAR_HEIGHTS.iter().enumerate().map(|(index, speed)| {
        let swing = if is_playing {
            (scene.beat * speed * 4.0 + index as f32 * 1.3).sin().abs()
        } else {
            0.0
        };
        container(
            Space::new()
                .width(3.0 * scale)
                .height((3.0 + 11.0 * swing) * scale),
        )
        .style(move |_| bar_style(look.color(look.palette().accent)))
        .into()
    });
    row(bars)
        .spacing(2.0 * scale)
        .height(14.0 * scale)
        .align_y(Center)
        .into()
}

fn round(symbol: char, event: Event, look: &Look) -> Element<'_, Event> {
    let side = 38.0 * scale(look);
    button(container(glyph(symbol, look)).center(Fill))
        .width(side)
        .height(side)
        .padding(0)
        .style(move |_, status| {
            let palette = look.palette();
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let mut style = look.chip(false, status);
            style.text_color = look.color(palette.text);
            style.border.radius = border::radius(side / 2.0);
            if is_hovered {
                style.background = Some(Background::Color(look.color(palette.selection)));
            }
            style
        })
        .on_press(event)
        .into()
}

fn tab_style(look: &Look, is_active: bool, status: button::Status) -> button::Style {
    let palette = look.palette();
    let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let mut style = look.link(status);
    if is_active {
        style.text_color = look.color(palette.accent);
    }
    if is_active || is_hovered {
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

fn rail_style(look: &Look) -> slider::Style {
    let palette = look.palette();
    let handle = look.color(palette.text);
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(look.color(palette.accent)),
                Background::Color(look.color(rest_color(look))),
            ),
            width: 4.0,
            border: border::rounded(2),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 5.0 },
            background: Background::Color(handle),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// The part of a bar that isn't filled yet.
fn rest_color(look: &Look) -> winfinite_theme::Color {
    if look.is_high_contrast() {
        look.palette().muted.with_opacity(0.4)
    } else {
        look.palette().selection
    }
}

fn bar_style(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(color)),
        border: border::rounded(2),
        ..container::Style::default()
    }
}

fn small<'a>(content: impl text::IntoFragment<'a>, look: &Look) -> iced::widget::Text<'a> {
    text(content)
        .size(look.resolved.theme.text.detail)
        .font(look.font)
        .color(look.color(look.palette().text))
        .wrapping(Wrapping::None)
}

fn glyph<'a>(symbol: char, look: &Look) -> iced::widget::Text<'a> {
    text(symbol)
        .size(look.resolved.theme.text.detail * 1.25)
        .font(SYMBOLS)
}

fn activity_symbol(activity: Activity) -> char {
    match activity {
        Activity::Music => symbol::MUSIC,
        Activity::Timer => symbol::TIMER,
    }
}

/// The icon font has a picture for every tenth.
fn battery_symbol(battery: Battery) -> char {
    let (tenths, first, last) = if battery.is_charging {
        ([0xe862, 0xe83e], 0xe85a, 0xea93)
    } else {
        ([0xe858, 0xe859], 0xe850, 0xe83f)
    };
    let code = match u32::from(battery.percent.min(100)) / 10 {
        10 => last,
        9 => tenths[1],
        8 => tenths[0],
        tenth => first + tenth,
    };
    char::from_u32(code).unwrap_or(' ')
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

    #[test]
    fn batteries_have_a_symbol_for_every_level() {
        let symbol = |percent, is_charging| {
            u32::from(battery_symbol(Battery {
                percent,
                is_charging,
            }))
        };
        assert_eq!((symbol(0, false), symbol(100, false)), (0xe850, 0xe83f));
        assert_eq!((symbol(85, false), symbol(99, false)), (0xe858, 0xe859));
        assert_eq!((symbol(5, true), symbol(100, true)), (0xe85a, 0xea93));
        assert_eq!((symbol(89, true), symbol(95, true)), (0xe862, 0xe83e));
    }
}
