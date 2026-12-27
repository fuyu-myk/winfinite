//! What each widget on the desktop shows. The window is exactly as large as the widget.

use crate::look::Look;
use crate::view::panels::{
    self, Facts, background, battery_symbol, filled_bar, glyph, scale, small,
};
use crate::widget::Kind;
use crate::widget::month::{letters, weeks};
use iced::widget::text::Wrapping;
use iced::widget::{Space, column, container, mouse_area, row, text};
use iced::{Background, Center, Element, Fill, Size, border};
use jiff::civil::Weekday;

const SIDE: f32 = 172.0;
/// Two small widgets and the gap between them.
const WIDE: f32 = 2.0 * SIDE + GAP;
pub const GAP: f32 = 16.0;
const RADIUS: f32 = 28.0;
const DAY: Size = Size::new(25.0, 20.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The mouse button went down where nothing else is.
    Held,
    Released,
    AskToRemove,
    Panel(panels::Event),
}

pub fn size(kind: Kind, look: &Look) -> Size {
    let width = match kind {
        Kind::Clock | Kind::Battery => SIDE,
        Kind::Calendar | Kind::Music | Kind::Timer => WIDE,
    };
    Size::new((width * scale(look)).ceil(), (SIDE * scale(look)).ceil())
}

pub fn view<'a>(
    kind: Kind,
    facts: Facts<'a>,
    week_start: Weekday,
    look: &'a Look,
) -> Element<'a, Event> {
    let content = match kind {
        Kind::Clock => clock(facts, look),
        Kind::Calendar => calendar(facts, week_start, look),
        Kind::Music => music(facts, look),
        Kind::Timer => panels::timer(facts, 20.0, look).map(Event::Panel),
        Kind::Battery => battery(facts, look),
    };
    let widget = container(content)
        .padding([14.0 * scale(look), 18.0 * scale(look)])
        .center_y(Fill)
        .width(Fill)
        .clip(true)
        .style(move |_| background(look, RADIUS));
    mouse_area(widget)
        .on_press(Event::Held)
        .on_release(Event::Released)
        .on_right_press(Event::AskToRemove)
        .into()
}

fn large<'a>(content: String, look: &Look) -> iced::widget::Text<'a> {
    text(content)
        .size(look.resolved.theme.text.detail * 3.6)
        .font(look.font)
        .color(look.color(look.palette().text))
        .wrapping(Wrapping::None)
}

fn clock<'a>(facts: Facts<'a>, look: &'a Look) -> Element<'a, Event> {
    let palette = look.palette();
    let day = facts.time.strftime("%A").to_string();
    let date = facts.time.strftime("%-d %B").to_string();
    column![
        small(day, look).color(look.color(palette.accent)),
        Space::new().height(Fill),
        large(facts.time.strftime("%H:%M").to_string(), look),
        Space::new().height(Fill),
        small(date, look).color(look.color(palette.muted)),
    ]
    .into()
}

fn calendar<'a>(facts: Facts<'a>, start: Weekday, look: &'a Look) -> Element<'a, Event> {
    let palette = look.palette();
    let today = facts.time.date();
    let muted = look.color(palette.muted);
    let title = column![
        small(facts.time.strftime("%A").to_string(), look).color(look.color(palette.accent)),
        Space::new().height(Fill),
        large(today.day().to_string(), look),
        Space::new().height(Fill),
        small(facts.time.strftime("%B %Y").to_string(), look).color(muted),
    ];
    let names =
        letters(start).map(|letter| day(small(letter.to_string(), look).color(muted), look));
    let rows = weeks(today, start).into_iter().map(|week| {
        row(week.map(|number| match number {
            Some(number) if number == today.day() => marked(number, look),
            Some(number) => day(small(number.to_string(), look), look),
            None => day(Space::new(), look),
        }))
        .into()
    });
    let month = column![row(names)].extend(rows);
    row![container(title).width(Fill), month]
        .align_y(Center)
        .into()
}

fn day<'a>(content: impl Into<Element<'a, Event>>, look: &Look) -> Element<'a, Event> {
    container(content)
        .center_x(DAY.width * scale(look))
        .center_y(DAY.height * scale(look))
        .into()
}

fn marked<'a>(number: i8, look: &'a Look) -> Element<'a, Event> {
    let palette = look.palette();
    let color = look.color(palette.background.with_opacity(1.0));
    let height = DAY.height * scale(look);
    let mark = container(small(number.to_string(), look).color(color))
        .center_x(DAY.width * scale(look) - 1.0)
        .center_y(height)
        .style(move |_| container::Style {
            background: Some(Background::Color(look.color(palette.accent))),
            border: border::rounded(height / 2.0),
            ..container::Style::default()
        });
    day(mark, look)
}

fn music<'a>(facts: Facts<'a>, look: &'a Look) -> Element<'a, Event> {
    match facts.track {
        Some(track) => panels::music(facts, track, look).map(Event::Panel),
        None => {
            let note = small("Nothing is playing", look).color(look.color(look.palette().muted));
            row![panels::cover(facts, 68.0 * scale(look), look), note]
                .spacing(14.0 * scale(look))
                .align_y(Center)
                .into()
        }
    }
}

fn battery<'a>(facts: Facts<'a>, look: &'a Look) -> Element<'a, Event> {
    let muted = look.color(look.palette().muted);
    let Some(battery) = facts.battery else {
        let note = small("No battery", look).color(muted);
        return container(note).center(Fill).into();
    };
    let state = if battery.is_charging {
        "Charging"
    } else {
        "Battery"
    };
    column![
        row![
            glyph(battery_symbol(battery), look).color(look.color(look.palette().accent)),
            small(state, look).color(muted),
        ]
        .spacing(8.0 * scale(look))
        .align_y(Center),
        Space::new().height(Fill),
        large(format!("{}%", battery.percent), look),
        Space::new().height(Fill),
        filled_bar(f32::from(battery.percent) / 100.0, look),
    ]
    .into()
}
