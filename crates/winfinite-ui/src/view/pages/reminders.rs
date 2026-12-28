use super::{Contents, bold, muted, quiet, scroll, small_within};
use crate::look::Look;
use crate::reminders::Reminder;
use crate::reminders::calendar::Zoom;
use crate::view::panels::{glyph, scale, small, symbol};
use iced::widget::{Space, button, column, container, row, text_input};
use iced::{Background, Center, Color, Element, Fill, FillPortion, Padding, border};
use jiff::civil::{Date, Weekday};
use std::collections::BTreeSet;

/// How wide the text of a reminder can be.
const TEXT: f32 = 122.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Typed(String),
    Add,
    Remove(Reminder),
    Choose(Date),
    /// One step with the arrows.
    Turn {
        is_forward: bool,
    },
    ZoomOut,
    OpenMonth(i8),
    OpenYear(i16),
}

pub fn view<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    row![
        container(day(contents, look)).width(FillPortion(10)),
        container(calendar(contents, look)).width(FillPortion(13)),
    ]
    .spacing(22.0 * scale(look))
    .into()
}

fn day<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let accent = look.color(look.palette().accent);
    let now = contents.facts.time;
    let chosen = contents.pages.calendar.chosen;
    let week = chosen.iso_week_date().week();
    let mut names = column![
        bold(chosen.strftime("%A").to_string(), 1.15, look).color(accent),
        small(
            format!("{}  \u{b7}  W{week}", distance(now.date(), chosen)),
            look
        )
        .color(muted(look)),
    ]
    .spacing(1.0 * scale);
    if chosen == now.date() {
        names = names.push(bold(now.strftime("%H:%M").to_string(), 1.1, look));
    }
    let title = row![bold(chosen.day().to_string(), 3.6, look), names]
        .spacing(12.0 * scale)
        .height(54.0 * scale)
        .align_y(Center);
    let mut entries = contents.pages.reminders.on(chosen).peekable();
    let list: Element<'a, Event> = if entries.peek().is_none() {
        small("No reminders", look).color(muted(look)).into()
    } else {
        let entries = entries.map(|reminder| entry(reminder, look));
        scroll(column(entries).spacing(2.0 * scale))
    };
    column![title, container(list).height(Fill), add(contents, look)]
        .spacing(8.0 * scale)
        .into()
}

fn entry<'a>(reminder: &'a Reminder, look: &'a Look) -> Element<'a, Event> {
    let palette = look.palette();
    let (mark, text) = if reminder.is_over {
        (palette.muted, palette.muted)
    } else {
        (palette.accent, palette.text)
    };
    let time = reminder.at.strftime("%H:%M").to_string();
    row![
        glyph(symbol::BELL, look)
            .size(look.resolved.theme.text.detail)
            .color(look.color(mark)),
        bold(time, 1.0, look).color(look.color(text)),
        container(small_within(&reminder.text, TEXT, look).color(look.color(text)))
            .width(Fill)
            .clip(true),
        quiet(symbol::STOP, Event::Remove(reminder.clone()), look),
    ]
    .spacing(8.0 * scale(look))
    .align_y(Center)
    .into()
}

/// The field for a new one, and what was understood so far.
fn add<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let pages = contents.pages;
    let size = look.resolved.theme.text.detail;
    let input = text_input("call mum 6pm", &pages.draft)
        .size(size)
        .font(look.font)
        .padding(0)
        .on_input(Event::Typed)
        .on_submit(Event::Add)
        .style(move |_, _| look.query());
    let height = 30.0 * scale;
    let accent = look.color(look.palette().accent);
    let field = row![
        button(glyph(symbol::MORE, look).size(size).color(accent))
            .padding(0)
            .style(move |_, status| look.link(status))
            .on_press(Event::Add),
        input
    ]
    .spacing(10.0 * scale)
    .align_y(Center);
    let field = container(field)
        .center_y(height)
        .padding(Padding::from([0.0, 14.0 * scale]))
        .style(move |_| container::Style {
            background: Some(Background::Color(look.color(look.palette().chip))),
            border: border::rounded(height / 2.0),
            ..container::Style::default()
        });
    let hint =
        pages
            .understood(contents.facts.time.datetime())
            .map(|understood| match understood {
                Ok(draft) => draft.at.strftime("%a %-d %b, %H:%M").to_string(),
                Err(problem) => problem.to_string(),
            });
    let hint: Element<'a, Event> = match hint {
        Some(hint) => container(small(hint, look).color(muted(look)))
            .padding([0.0, 14.0 * scale])
            .into(),
        // Without it, the field would move to another place in the column and lose the keyboard.
        None => Space::new().into(),
    };
    column![hint, field]
        .spacing(4.0 * scale)
        .into()
}

fn distance(today: Date, day: Date) -> String {
    let days = day.since(today).map_or(0, |span| span.get_days());
    match days {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        -1 => "Yesterday".to_owned(),
        2.. => format!("In {days} days"),
        _ => format!("{} days ago", -days),
    }
}

fn calendar<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let calendar = &contents.pages.calendar;
    let title = button(bold(calendar.title(), 1.2, look))
        .padding([2.0 * scale, 8.0 * scale])
        .style(move |_, status| {
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let ground = Background::Color(look.color(look.palette().chip));
            button::Style {
                background: is_hovered.then_some(ground),
                border: border::rounded(8.0 * scale),
                ..button::Style::default()
            }
        })
        .on_press(Event::ZoomOut);
    let title = row![
        title,
        Space::new().width(Fill),
        quiet(symbol::LEFT, Event::Turn { is_forward: false }, look),
        quiet(symbol::RIGHT, Event::Turn { is_forward: true }, look),
    ]
    .spacing(4.0 * scale)
    .align_y(Center);
    let body = match calendar.zoom {
        Zoom::Days => days(contents, look),
        Zoom::Months => {
            let shown = calendar.shown();
            let today = contents.facts.time.date();
            choices(
                (1..=12).filter_map(|month| {
                    let first = Date::new(shown.year(), month, 1).ok()?;
                    let is_now = first == today.first_of_month();
                    let name = first.strftime("%b").to_string();
                    Some((name, is_now, Event::OpenMonth(month)))
                }),
                look,
            )
        }
        Zoom::Years => {
            let this = contents.facts.time.year();
            choices(
                calendar
                    .years()
                    .map(|year| (year.to_string(), year == this, Event::OpenYear(year))),
                look,
            )
        }
    };
    column![title, body].spacing(4.0 * scale).into()
}

/// Months or years, four in a row.
fn choices<'a>(
    choices: impl Iterator<Item = (String, bool, Event)>,
    look: &'a Look,
) -> Element<'a, Event> {
    let choices: Vec<_> = choices.collect();
    let rows = choices.chunks(4).map(|choices| {
        row(choices.iter().map(|(name, is_now, event)| {
            let color = if *is_now {
                look.palette().accent
            } else {
                look.palette().text
            };
            let name = small(name.clone(), look).color(look.color(color));
            cell(
                container(name).center(Fill).into(),
                None,
                event.clone(),
                look,
            )
        }))
        .height(Fill)
        .into()
    });
    column(rows).height(Fill).into()
}

fn days<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let pages = contents.pages;
    let today = contents.facts.time.date();
    let marked = pages.reminders.days();
    let names = names(pages.start).map(|name| {
        container(small(name, look).color(muted(look)))
            .center_x(Fill)
            .into()
    });
    let days: Vec<Date> = pages.calendar.days(pages.start).collect();
    let weeks = days.chunks(7).map(|week| {
        row(week
            .iter()
            .map(|day| number(*day, today, &marked, pages, look)))
        .height(Fill)
        .into()
    });
    column![row(names)].extend(weeks).height(Fill).into()
}

fn names(start: Weekday) -> [&'static str; 7] {
    const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let first = usize::from(start.to_monday_zero_offset().unsigned_abs());
    std::array::from_fn(|index| NAMES[(first + index) % 7])
}

fn number<'a>(
    day: Date,
    today: Date,
    marked: &BTreeSet<Date>,
    pages: &crate::island::pages::Pages,
    look: &'a Look,
) -> Element<'a, Event> {
    let palette = look.palette();
    let is_today = day == today;
    let is_other_month = day.month() != pages.calendar.shown().month();
    let color = if is_today {
        look.color(palette.background.with_opacity(1.0))
    } else if is_other_month {
        look.color(palette.muted.with_opacity(0.45))
    } else {
        look.color(palette.text)
    };
    let scale = scale(look);
    let dot = marked.contains(&day).then_some(if is_today {
        color
    } else {
        look.color(palette.accent)
    });
    let dot = container(Space::new())
        .width(3.5 * scale)
        .height(3.5 * scale)
        .style(move |_| container::Style {
            background: dot.map(Background::Color),
            border: border::rounded(2.0 * scale),
            ..container::Style::default()
        });
    let number = small(day.day().to_string(), look).color(color);
    let content = column![Space::new().height(3.0 * scale), number, dot].align_x(Center);
    let ground = if is_today {
        Some(look.color(palette.accent))
    } else if day == pages.calendar.chosen {
        Some(look.color(palette.selection))
    } else {
        None
    };
    let content = container(content).center(Fill).into();
    cell(content, ground, Event::Choose(day), look)
}

fn cell<'a>(
    content: Element<'a, Event>,
    ground: Option<Color>,
    event: Event,
    look: &'a Look,
) -> Element<'a, Event> {
    let radius = 13.0 * scale(look);
    let button = button(content)
        .width(30.0 * scale(look))
        .height(Fill)
        .padding(0)
        .style(move |_, status| {
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let hovered = is_hovered.then(|| look.color(look.palette().chip));
            button::Style {
                background: ground.or(hovered).map(Background::Color),
                border: border::rounded(radius),
                ..button::Style::default()
            }
        })
        .on_press(event);
    container(button)
        .center_x(Fill)
        .height(Fill)
        .width(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn days_are_told_by_their_distance() {
        let today = date(2026, 12, 7);
        let told = |day| distance(today, day);
        assert_eq!(told(today), "Today");
        assert_eq!(told(date(2026, 12, 8)), "Tomorrow");
        assert_eq!(told(date(2026, 12, 6)), "Yesterday");
        assert_eq!(told(date(2027, 2, 7)), "In 62 days");
        assert_eq!(told(date(2026, 11, 7)), "30 days ago");
    }

    #[test]
    fn weeks_start_where_the_person_lives() {
        assert_eq!(names(Weekday::Sunday)[0], "Sun");
        assert_eq!(names(Weekday::Monday)[6], "Sun");
    }
}
