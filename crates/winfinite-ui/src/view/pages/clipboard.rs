use super::{Contents, Ground, age, bold, card, muted, note, pill, quiet};
use crate::clipboard::{Entry, Kind, host};
use crate::look::Look;
use crate::view::panels::{glyph, scale, small, symbol};
use iced::mouse::{self, ScrollDelta};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, column, container, image, mouse_area, row, scrollable, text_input,
};
use iced::{Center, ContentFit, Element, Fill, border};
use jiff::Timestamp;
use winfinite_platform::clipboard::Copied;

pub const CARDS: &str = "clipboard-cards";
const CARD: f32 = 136.0;
/// More doesn't fit on a card.
const LETTERS: usize = 160;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Starts to remember what is copied.
    Remember,
    Pause,
    Choose(Option<Kind>),
    Typed(String),
    /// Copies it again.
    Use(u64),
    Pin(u64),
    Remove(u64),
    Clear,
    /// The wheel was turned over the cards.
    Turned(ScrollDelta),
}

pub fn view<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let clips = &contents.pages.clips;
    if !clips.is_on {
        return off(look);
    }
    let now = contents.facts.time.timestamp();
    let cards = clips.shown().map(|entry| card_of(entry, contents, now, look));
    let mut cards = cards.peekable();
    let cards = if cards.peek().is_none() {
        note(empty(contents), look)
    } else {
        let bar = scrollable::Scrollbar::new().width(0).scroller_width(0);
        let cards = scrollable(row(cards).spacing(10.0 * scale(look)).height(Fill))
            .id(CARDS)
            .direction(scrollable::Direction::Horizontal(bar))
            .width(Fill)
            .height(Fill);
        mouse_area(cards).on_scroll(Event::Turned).into()
    };
    column![bar(contents, look), cards]
        .spacing(10.0 * scale(look))
        .into()
}

fn empty(contents: Contents<'_>) -> &'static str {
    let clips = &contents.pages.clips;
    if !clips.history().is_empty() {
        "Nothing like that"
    } else if clips.is_paused {
        "Paused"
    } else {
        "What you copy appears here"
    }
}

fn off(look: &Look) -> Element<'_, Event> {
    let text = "Remembers what you copy until you quit. Only pinned entries are saved.";
    let action = small("Remember what I copy", look);
    let content = column![
        small(text, look).color(muted(look)),
        pill(action, Ground::Always, Event::Remember, look),
    ]
    .spacing(14.0 * scale(look))
    .align_x(Center);
    container(content).center(Fill).into()
}

fn bar<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let clips = &contents.pages.clips;
    let scale = scale(look);
    let size = look.resolved.theme.text.detail;
    let kinds = [
        ("All", None),
        ("Text", Some(Kind::Text)),
        ("Links", Some(Kind::Link)),
        ("Images", Some(Kind::Picture)),
        ("Files", Some(Kind::Files)),
    ];
    let kinds = kinds.into_iter().map(|(name, kind)| {
        let ground = Ground::of(clips.kind() == kind);
        pill(small(name, look), ground, Event::Choose(kind), look)
    });
    let input = text_input("Search", clips.search())
        .size(size)
        .font(look.font)
        .padding(0)
        .on_input(Event::Typed)
        .style(move |_, _| look.query());
    let height = 26.0 * scale;
    let search = row![glyph(symbol::SEARCH, look).size(size).color(muted(look)), input]
        .spacing(8.0 * scale)
        .align_y(Center);
    let search = container(search)
        .width(150.0 * scale)
        .center_y(height)
        .padding([0.0, 12.0 * scale])
        .style(move |_| container::Style {
            border: border::rounded(height / 2.0),
            ..card(look)
        });
    let pause = if clips.is_paused {
        symbol::PLAY
    } else {
        symbol::PAUSE
    };
    row(kinds)
        .push(Space::new().width(Fill))
        .push(search)
        .push(quiet(pause, Event::Pause, look))
        .push(quiet(symbol::DELETE, Event::Clear, look))
        .spacing(4.0 * scale)
        .align_y(Center)
        .into()
}

fn card_of<'a>(
    entry: &'a Entry,
    contents: Contents<'a>,
    now: Timestamp,
    look: &'a Look,
) -> Element<'a, Event> {
    let scale = scale(look);
    let passed = now.duration_since(entry.copied).as_secs();
    let pin = if entry.is_pinned {
        symbol::PINNED
    } else {
        symbol::PIN
    };
    let color = if entry.is_pinned {
        look.color(look.palette().accent)
    } else {
        muted(look)
    };
    let footer = row![
        glyph(kind_symbol(entry.kind()), look)
            .size(look.resolved.theme.text.detail)
            .color(muted(look)),
        small(age(passed.unsigned_abs()), look).color(muted(look)),
        Space::new().width(Fill),
        super::tinted(pin, color, Event::Pin(entry.id), look),
        quiet(symbol::DELETE, Event::Remove(entry.id), look),
    ]
    .spacing(4.0 * scale)
    .align_y(Center);
    let content = container(content(entry, contents, look))
        .width(Fill)
        .height(Fill)
        .clip(true);
    let content = mouse_area(content)
        .interaction(mouse::Interaction::Pointer)
        .on_press(Event::Use(entry.id));
    container(column![content, footer].spacing(2.0 * scale))
        .width(CARD * scale)
        .height(Fill)
        .padding(iced::Padding {
            top: 4.0 * scale,
            right: 4.0 * scale,
            bottom: 4.0 * scale,
            left: 4.0 * scale,
        })
        .style(move |_| card(look))
        .into()
}

fn content<'a>(entry: &'a Entry, contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let accent = look.color(look.palette().accent);
    let wrapped = |text: String| small(text, look).wrapping(Wrapping::WordOrGlyph);
    let padded = |content: Element<'a, Event>| container(content).padding(8.0 * scale);
    match (&entry.content, entry.kind()) {
        (Copied::Text(text), Kind::Link) => {
            let host = host(text).unwrap_or_default();
            let content = column![
                glyph(symbol::LINK, look).color(accent),
                bold(host, 1.05, look),
                wrapped(first(text)).color(accent),
            ];
            padded(content.spacing(8.0 * scale).into()).into()
        }
        (Copied::Text(text), _) => {
            let text = wrapped(first(text.trim()));
            padded(text.into()).center_y(Fill).into()
        }
        (Copied::Picture(_), _) => match contents.pages.clips.preview(entry.id) {
            Some(preview) => image(preview.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Cover)
                .border_radius(9.0 * scale)
                .opacity(look.strength)
                .into(),
            None => Space::new().into(),
        },
        (Copied::Files(files), _) => {
            let name = files.first().and_then(|file| file.file_name());
            let name = name.unwrap_or_default().to_string_lossy().into_owned();
            let mut content = column![
                glyph(symbol::FOLDER, look)
                    .size(look.resolved.theme.text.detail * 2.0)
                    .color(accent),
                bold(name, 1.0, look).wrapping(Wrapping::WordOrGlyph),
            ]
            .spacing(10.0 * scale);
            if files.len() > 1 {
                let more = format!("and {} more", files.len() - 1);
                content = content.push(small(more, look).color(muted(look)));
            }
            padded(content.into()).into()
        }
    }
}

/// Laying out a long text takes time, and only its beginning is seen.
fn first(text: &str) -> String {
    text.chars().take(LETTERS).collect()
}

fn kind_symbol(kind: Kind) -> char {
    match kind {
        Kind::Text => symbol::TEXT,
        Kind::Link => symbol::LINK,
        Kind::Picture => symbol::PICTURE,
        Kind::Files => symbol::FOLDER,
    }
}
