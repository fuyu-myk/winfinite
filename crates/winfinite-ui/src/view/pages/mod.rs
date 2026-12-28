//! The pages of the open island.

mod clipboard;
mod music;
mod notifications;
mod overview;
mod reminders;
mod shelf;

pub use clipboard::{CARDS as CLIPBOARD_CARDS, Event as ClipboardEvent};
pub use notifications::Event as NoticeEvent;
pub use overview::Event as OverviewEvent;
pub use reminders::Event as ReminderEvent;
pub use shelf::Event as ShelfEvent;

use super::fit::{shorten, shorten_as};
use super::panels::{self, Facts, glyph, scale, small};
use crate::icon_store::IconStore;
use crate::island::Tab;
use crate::island::pages::Pages;
use crate::look::Look;
use iced::font::Weight;
use iced::widget::text::{IntoFragment, Wrapping};
use iced::widget::{Text, button, container, scrollable, text};
use iced::{Background, Border, Center, Color, Element, Fill, Font, Size, border};

/// Room for the pages between the tabs and the lower edge.
pub const WIDTH: f32 = 560.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Open(Tab),
    Panel(panels::Event),
    Reminders(ReminderEvent),
    Notices(NoticeEvent),
    Overview(OverviewEvent),
    Clipboard(ClipboardEvent),
    Shelf(ShelfEvent),
}

/// What the pages are drawn from.
#[derive(Clone, Copy)]
pub struct Contents<'a> {
    pub pages: &'a Pages,
    pub facts: Facts<'a>,
    pub icons: &'a IconStore,
}

/// Without the tabs, for text of the normal size.
pub fn height(tab: Tab, pages: &Pages, has_battery: bool) -> f32 {
    match tab {
        Tab::Overview => overview::height(pages, has_battery),
        Tab::Music if pages.music.lyrics.is_some() => 186.0,
        Tab::Music => 148.0,
        Tab::Timer => 128.0,
        Tab::Reminders => 230.0,
        Tab::Clipboard | Tab::Shelf | Tab::Notifications => 214.0,
    }
}

pub const TALLEST: f32 = 230.0;

pub fn view<'a>(tab: Tab, contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    match tab {
        Tab::Overview => overview::view(contents, look),
        Tab::Music => music::view(contents, look).map(Event::Panel),
        Tab::Timer => panels::timer(contents.facts, 18.0, look).map(Event::Panel),
        Tab::Notifications => notifications::view(contents, look).map(Event::Notices),
        Tab::Reminders => reminders::view(contents, look).map(Event::Reminders),
        Tab::Clipboard => clipboard::view(contents, look).map(Event::Clipboard),
        Tab::Shelf => shelf::view(contents, look).map(Event::Shelf),
    }
}

fn bold_font(look: &Look) -> Font {
    Font {
        weight: Weight::Semibold,
        ..look.font
    }
}

/// `size` is relative to small text.
fn bold<'a>(content: impl IntoFragment<'a>, size: f32, look: &Look) -> Text<'a> {
    text(content)
        .size(look.resolved.theme.text.detail * size)
        .font(bold_font(look))
        .color(look.color(look.palette().text))
        .wrapping(Wrapping::None)
}

/// As [`bold`], shortened to a width for text of the normal size.
fn bold_within<'a>(content: &str, size: f32, width: f32, look: &Look) -> Text<'a> {
    let real_size = look.resolved.theme.text.detail * size;
    let short = shorten_as(content, width * scale(look), real_size, bold_font(look));
    bold(short, size, look)
}

fn small_within<'a>(content: &str, width: f32, look: &Look) -> Text<'a> {
    small(shorten(content, width * scale(look), look), look)
}

fn muted(look: &Look) -> Color {
    look.color(look.palette().muted)
}

fn note<'a, E: 'a>(content: &'a str, look: &'a Look) -> Element<'a, E> {
    container(small(content, look).color(muted(look)))
        .center(Fill)
        .into()
}

/// A slightly lighter ground for things that belong together.
fn card(look: &Look) -> container::Style {
    container::Style {
        background: Some(Background::Color(look.color(look.palette().chip))),
        border: border::rounded(12.0 * scale(look)),
        ..container::Style::default()
    }
}

/// A round button that only shows its ground under the mouse.
fn quiet<'a, E: Clone + 'a>(symbol: char, event: E, look: &'a Look) -> Element<'a, E> {
    small_button(glyph(symbol, look), event, look)
}

/// As [`quiet`], in a colour that says something.
fn tinted<'a, E: Clone + 'a>(
    symbol: char,
    color: Color,
    event: E,
    look: &'a Look,
) -> Element<'a, E> {
    small_button(glyph(symbol, look).color(color), event, look)
}

fn small_button<'a, E: Clone + 'a>(symbol: Text<'a>, event: E, look: &'a Look) -> Element<'a, E> {
    let side = 24.0 * scale(look);
    button(container(symbol.size(look.resolved.theme.text.detail)).center(Fill))
        .width(side)
        .height(side)
        .padding(0)
        .style(move |_, status| {
            let mut style = look.link(status);
            if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                style.background = Some(Background::Color(look.color(look.palette().chip)));
            }
            style.border = border::rounded(side / 2.0);
            style
        })
        .on_press(event)
        .into()
}

/// How a button with round ends looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ground {
    Always,
    /// Only while the mouse is over it, for what can be chosen.
    Hovered,
    Chosen,
}

impl Ground {
    fn of(is_chosen: bool) -> Ground {
        if is_chosen {
            Ground::Chosen
        } else {
            Ground::Hovered
        }
    }
}

/// A button with a text and round ends.
fn pill<'a, E: Clone + 'a>(
    content: impl Into<Element<'a, E>>,
    ground: Ground,
    event: E,
    look: &'a Look,
) -> Element<'a, E> {
    let height = 26.0 * scale(look);
    button(container(content).center_y(Fill))
        .height(height)
        .padding([0.0, 13.0 * scale(look)])
        .style(move |_, status| {
            let palette = look.palette();
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let color = match ground {
                Ground::Chosen if look.is_high_contrast() => Some(palette.selection),
                Ground::Chosen => Some(palette.accent.with_opacity(0.32)),
                _ if is_hovered => Some(palette.selection),
                Ground::Always => Some(palette.chip),
                Ground::Hovered => None,
            };
            let edge = look.is_high_contrast() && ground != Ground::Hovered;
            button::Style {
                background: color.map(|color| Background::Color(look.color(color))),
                text_color: look.color(palette.text),
                border: Border {
                    color: look.color(palette.accent),
                    width: f32::from(u8::from(edge)),
                    radius: border::radius(height / 2.0),
                },
                ..button::Style::default()
            }
        })
        .on_press(event)
        .into()
}

/// A list that shows how far it goes only by its content.
fn scroll<'a, E: 'a>(content: impl Into<Element<'a, E>>) -> Element<'a, E> {
    let bar = scrollable::Scrollbar::new().width(0).scroller_width(0);
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar))
        .width(Fill)
        .height(Fill)
        .into()
}

/// How long ago something was, in one short word.
fn age(seconds: u64) -> String {
    match seconds {
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

fn boxed<'a, E: 'a>(
    content: impl Into<Element<'a, E>>,
    size: Size,
    look: &'a Look,
) -> Element<'a, E> {
    container(content)
        .width(size.width)
        .height(size.height)
        .align_y(Center)
        .clip(true)
        .style(move |_| card(look))
        .into()
}

#[cfg(test)]
mod tests {
    use super::age;

    #[test]
    fn ages_are_short() {
        let ages = [0, 59, 60, 3599, 3600, 86_399, 86_400, 900_000].map(age);
        assert_eq!(ages, ["now", "now", "1m", "59m", "1h", "23h", "1d", "10d"]);
    }
}
