use super::music::press;
use super::{
    Contents, Event as PageEvent, Ground, bold, bold_within, boxed, muted, pill, quiet, scroll,
    small_within,
};
use crate::island::Tab;
use crate::island::pages::Pages;
use crate::island::tile::{COLUMNS, Tile};
use crate::island::timer::countdown;
use crate::look::Look;
use crate::view::drawn::Player;
use crate::view::panels::{
    self, TimerEvent, battery_symbol, cover, filled_bar, glyph, scale, small, symbol,
};
use iced::widget::{Row, Space, button, column, container, image, mouse_area, row};
use iced::{Center, Element, Fill, Size, mouse};
use winfinite_platform::clipboard::Copied;
use winfinite_platform::media::MediaCommand;

const GAP: f32 = 10.0;
const CELL: f32 = 94.0;
/// How wide texts can be beside something, and on their own.
const NAMES: f32 = 146.0;
const WHOLE: f32 = 226.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Opens or closes the choice of tiles.
    Arrange,
    Toggle(Tile),
    /// By how often pages are opened, or by the own choice.
    MostUsed(bool),
    /// Starts the program at this place in the list.
    Launch(usize),
}

pub fn height(pages: &Pages, has_battery: bool) -> f32 {
    let rows = if pages.is_arranging {
        2
    } else {
        pages.rows(has_battery).len().max(1)
    };
    rows as f32 * (CELL + GAP) - GAP
}

pub fn view<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    if contents.pages.is_arranging {
        return choice(contents.pages, look).map(PageEvent::Overview);
    }
    let scale = scale(look);
    let rows = contents.pages.rows(contents.facts.battery.is_some());
    if rows.is_empty() {
        return super::note("Choose what to see here with the pencil", look);
    }
    let rows = rows.into_iter().map(|tiles| {
        row(tiles.into_iter().map(|tile| place(tile, contents, look)))
            .spacing(GAP * scale)
            .into()
    });
    column(rows).spacing(GAP * scale).into()
}

fn place<'a>(tile: Tile, contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let scale = scale(look);
    let room = super::WIDTH - 2.0 * super::super::island::SIDE;
    let cell = (room - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let width = cell * tile.width() as f32 + GAP * (tile.width() - 1) as f32;
    let content = container(fill(tile, contents, look)).padding(12.0 * scale);
    let content = boxed(content, Size::new(width, CELL) * scale, look);
    match tile.tab().filter(|tab| contents.pages.tabs.contains(tab)) {
        Some(tab) => mouse_area(content)
            .interaction(mouse::Interaction::Pointer)
            .on_press(PageEvent::Open(tab))
            .into(),
        None => content,
    }
}

fn fill<'a>(tile: Tile, contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let facts = contents.facts;
    let accent = look.color(look.palette().accent);
    let time = facts.time;
    match tile {
        Tile::Clock => stacked(
            small(time.strftime("%A").to_string(), look).color(accent),
            bold(time.strftime("%H:%M").to_string(), 2.4, look),
            look,
        ),
        Tile::Day => stacked(
            small(time.strftime("%B").to_string(), look).color(accent),
            bold(time.day().to_string(), 2.4, look),
            look,
        ),
        Tile::Battery => battery(contents, look),
        Tile::Timer => timer(contents, look),
        Tile::Music => music(contents, look),
        Tile::Reminders => reminders(contents, look),
        Tile::Apps => apps(contents, look),
        Tile::Notifications => notifications(contents, look),
        Tile::Clipboard => clipboard(contents, look),
        Tile::Shelf => stacked(
            titled(symbol::SHELF, "Shelf", look),
            bold(
                contents.pages.tray.shelf.items().len().to_string(),
                1.9,
                look,
            ),
            look,
        ),
    }
}

fn notifications<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let newest = contents.pages.notices.first();
    let text = match newest {
        _ if contents.pages.access.is_none() => "Switched off",
        Some(notice) => notice.title.as_str(),
        None => "Nothing new",
    };
    let count = contents.pages.notices.len();
    let title = titled(symbol::BELL, "Notifications", look)
        .push(Space::new().width(Fill))
        .push(small(count.to_string(), look).color(muted(look)));
    stacked(title, small_within(text, WHOLE, look), look)
}

fn clipboard<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let clips = &contents.pages.clips;
    let newest = clips.history().filter(None, "").next();
    let content = match newest.map(|entry| &entry.content) {
        _ if !clips.is_on => "Switched off".to_owned(),
        Some(Copied::Text(text)) => text.chars().take(80).collect(),
        Some(Copied::Picture(_)) => "A picture".to_owned(),
        Some(Copied::Files(files)) => format!("{} files", files.len()),
        None => "Nothing copied yet".to_owned(),
    };
    let content = content.replace(['\n', '\r'], " ");
    let title = titled(symbol::CLIPBOARD, "Clipboard", look);
    stacked(title, small_within(&content, WHOLE, look), look)
}

fn titled<'a>(symbol: char, name: &'a str, look: &'a Look) -> Row<'a, PageEvent> {
    row![
        glyph(symbol, look).color(look.color(look.palette().accent)),
        small(name, look).color(muted(look)),
    ]
    .spacing(8.0 * scale(look))
    .align_y(Center)
}

fn stacked<'a>(
    title: impl Into<Element<'a, PageEvent>>,
    content: impl Into<Element<'a, PageEvent>>,
    look: &Look,
) -> Element<'a, PageEvent> {
    column![title.into(), Space::new().height(Fill), content.into()]
        .spacing(4.0 * scale(look))
        .width(Fill)
        .height(Fill)
        .into()
}

fn battery<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let Some(battery) = contents.facts.battery else {
        return small("No battery", look).color(muted(look)).into();
    };
    let accent = look.color(look.palette().accent);
    let content = column![
        bold(format!("{}%", battery.percent), 1.8, look),
        filled_bar(f32::from(battery.percent) / 100.0, look),
    ]
    .spacing(8.0 * scale(look));
    stacked(
        glyph(battery_symbol(battery), look).color(accent),
        content,
        look,
    )
}

fn timer<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let timer = contents.facts.timer;
    let accent = look.color(look.palette().accent);
    let toggle = PageEvent::Panel(panels::Event::Timer(TimerEvent::Toggle));
    let icon = if timer.is_running() {
        symbol::PAUSE
    } else {
        symbol::PLAY
    };
    let title = row![
        glyph(symbol::TIMER, look).color(accent),
        Space::new().width(Fill),
        quiet(icon, toggle, look),
    ]
    .align_y(Center);
    let left = countdown(timer.left(contents.facts.now));
    stacked(title, bold(left, 1.9, look), look)
}

fn music<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let scale = scale(look);
    let Some(track) = contents.facts.track else {
        return super::note("Nothing is playing", look);
    };
    let toggle = if track.is_playing {
        Player::Pause
    } else {
        Player::Play
    };
    let controls = row![
        press(Player::Back, 13.0, MediaCommand::Previous, look),
        press(toggle, 16.0, MediaCommand::Toggle, look),
        press(Player::Forward, 13.0, MediaCommand::Next, look),
    ];
    let names = column![
        bold_within(&track.title, 1.05, NAMES, look),
        small_within(&track.artist, NAMES, look).color(muted(look)),
        Element::from(controls).map(PageEvent::Panel),
    ]
    .spacing(2.0 * scale);
    row![
        cover(contents.facts, 68.0 * scale, look),
        container(names).width(Fill).clip(true)
    ]
    .spacing(12.0 * scale)
    .align_y(Center)
    .into()
}

fn reminders<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let scale = scale(look);
    let accent = look.color(look.palette().accent);
    let today = contents.facts.time.date();
    let waiting = contents.pages.reminders.waiting().take(3).map(|reminder| {
        let form = if reminder.at.date() == today {
            "%H:%M"
        } else {
            "%a %-d"
        };
        let text = container(small_within(&reminder.text, NAMES, look));
        row![
            glyph(symbol::BELL, look)
                .size(look.resolved.theme.text.detail)
                .color(accent),
            bold(reminder.at.strftime(form).to_string(), 1.0, look),
            text.width(Fill).clip(true),
        ]
        .spacing(8.0 * scale)
        .align_y(Center)
        .into()
    });
    let list: Vec<Element<'a, PageEvent>> = waiting.collect();
    if list.is_empty() {
        return super::note("No reminders", look);
    }
    column(list).spacing(7.0 * scale).into()
}

fn apps<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, PageEvent> {
    let scale = scale(look);
    let side = 36.0 * scale;
    let icons = contents.pages.apps.iter().enumerate().map(|(index, app)| {
        let icon: Element<'a, PageEvent> = match contents.icons.get(app) {
            Some(icon) => image(icon.clone())
                .width(side)
                .height(side)
                .opacity(look.strength)
                .into(),
            None => container(Space::new())
                .width(side)
                .height(side)
                .style(move |_| look.icon_placeholder())
                .into(),
        };
        button(icon)
            .padding(5.0 * scale)
            .style(move |_, status| look.row(false, status))
            .on_press(PageEvent::Overview(Event::Launch(index)))
            .into()
    });
    container(row(icons).spacing(2.0 * scale))
        .center(Fill)
        .into()
}

/// All tiles, with a mark on those that were chosen.
fn choice<'a>(pages: &'a Pages, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let overview = &pages.overview;
    let mode = |name, is_most_used: bool| {
        let ground = Ground::of(overview.is_most_used == is_most_used);
        pill(
            small(name, look),
            ground,
            Event::MostUsed(is_most_used),
            look,
        )
    };
    let title = row![
        bold("Show on this page", 1.15, look),
        Space::new().width(Fill),
        mode("My choice", false),
        mode("Most used", true),
        pill(small("Done", look), Ground::Always, Event::Arrange, look),
    ]
    .spacing(6.0 * scale)
    .align_y(Center);
    if overview.is_most_used {
        let note = "The pages that you open most often come first.";
        return column![title, super::note(note, look)].into();
    }
    let tiles = Tile::ALL
        .into_iter()
        .filter(|tile| tile.tab().is_none_or(|tab: Tab| pages.tabs.contains(&tab)))
        .map(|tile| chip(tile, overview.tiles.contains(&tile), look));
    let tiles = row(tiles).spacing(8.0 * scale).wrap();
    column![title, scroll(tiles.vertical_spacing(8.0 * scale))]
        .spacing(14.0 * scale)
        .into()
}

fn chip<'a>(tile: Tile, is_shown: bool, look: &'a Look) -> Element<'a, Event> {
    let palette = look.palette();
    let (mark, color, ground) = if is_shown {
        (symbol::DONE, palette.accent, Ground::Chosen)
    } else {
        (symbol::MORE, palette.muted, Ground::Always)
    };
    let content = row![
        glyph(mark, look)
            .size(look.resolved.theme.text.detail)
            .color(look.color(color)),
        small(tile.name(), look),
    ]
    .spacing(8.0 * scale(look))
    .align_y(Center);
    pill(content, ground, Event::Toggle(tile), look)
}
