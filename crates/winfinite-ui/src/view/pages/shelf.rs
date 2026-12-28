use super::{Contents, Ground, bold, card, muted, note, pill, scroll, small_within};
use crate::look::Look;
use crate::shelf::{FileKind, Item};
use crate::view::panels::{glyph, scale, small, symbol};
use iced::widget::{Space, button, column, container, image, mouse_area, row, stack};
use iced::{Background, Center, Color, ContentFit, Element, Fill, border, mouse};
use std::path::PathBuf;
use winfinite_platform::drag::Effect;

const COLUMNS: usize = 5;
const GAP: f32 = 8.0;
const TILE: f32 = 84.0;
const PICTURE: f32 = 40.0;
const NAME: f32 = 82.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The mouse holds one file, or all of them.
    Drag(Option<PathBuf>),
    Choose(Effect),
    Remove(PathBuf),
    Clear,
}

pub fn view<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let tray = &contents.pages.tray;
    let items = tray.shelf.items();
    if items.is_empty() {
        return note("Drop files here to keep them at hand", look);
    }
    let scale = scale(look);
    let choice = |name, effect| {
        let ground = Ground::of(tray.effect == effect);
        pill(small(name, look), ground, Event::Choose(effect), look)
    };
    let choices = row![choice("Copy", Effect::Copy), choice("Move", Effect::Move)];
    let choices = container(choices).style(move |_| container::Style {
        border: border::rounded(13.0 * scale),
        ..card(look)
    });
    let count = if contents.pages.tray.shelf.is_full() {
        format!("The shelf is full with {}", items.len())
    } else {
        format!("{} on the shelf", items.len())
    };
    let bar = row![
        bold(count, 1.05, look),
        Space::new().width(Fill),
        choices,
        drag_all(look),
        pill(small("Clear", look), Ground::Always, Event::Clear, look),
    ]
    .spacing(8.0 * scale)
    .align_y(Center);
    let rows = items.chunks(COLUMNS).map(|items| {
        let tiles = items.iter().map(|item| tile(item, contents, look));
        // Empty places keep the others from growing.
        let rest = (items.len()..COLUMNS).map(|_| Space::new().width(Fill).into());
        row(tiles.chain(rest)).spacing(GAP * scale).into()
    });
    column![bar, scroll(column(rows).spacing(GAP * scale))]
        .spacing(10.0 * scale)
        .into()
}

/// Reacts to the press itself, because the drag starts with it.
fn drag_all(look: &Look) -> Element<'_, Event> {
    let scale = scale(look);
    let content = row![
        glyph(symbol::DRAG, look)
            .size(look.resolved.theme.text.detail)
            .color(look.color(look.palette().accent)),
        small("Drag all", look),
    ]
    .spacing(8.0 * scale)
    .align_y(Center);
    let content = container(content)
        .center_y(26.0 * scale)
        .padding([0.0, 13.0 * scale])
        .style(move |_| container::Style {
            border: border::rounded(13.0 * scale),
            ..card(look)
        });
    mouse_area(content)
        .interaction(mouse::Interaction::Grab)
        .on_press(Event::Drag(None))
        .into()
}

fn tile<'a>(item: &'a Item, contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let side = PICTURE * scale;
    let strength = if item.is_missing { 0.4 } else { 1.0 };
    let picture: Element<'a, Event> = match contents.pages.tray.thumbnail(&item.path) {
        Some(picture) => image(picture.clone())
            .width(side * 1.2)
            .height(side)
            .content_fit(ContentFit::Contain)
            .opacity(look.strength * strength)
            .into(),
        None => badge(item.kind(), strength, look),
    };
    let name = if item.is_missing {
        small("Not there", look).color(muted(look))
    } else {
        small_within(&item.name(), NAME, look)
    };
    let content = column![picture, container(name).center_x(Fill).clip(true)]
        .spacing(6.0 * scale)
        .align_x(Center);
    let content = container(content)
        .width(Fill)
        .center_y(TILE * scale)
        .padding([0.0, 6.0 * scale])
        .style(move |_| card(look));
    let content = mouse_area(content)
        .interaction(mouse::Interaction::Grab)
        .on_press(Event::Drag(Some(item.path.clone())));
    let corner = 20.0 * scale;
    let remove = button(container(glyph(symbol::STOP, look).size(8.0 * scale)).center(Fill))
        .width(corner)
        .height(corner)
        .padding(0)
        .style(move |_, status| look.link(status))
        .on_press(Event::Remove(item.path.clone()));
    stack![content, container(remove).align_right(Fill)]
        .width(Fill)
        .into()
}

/// A coloured square that tells what kind of file it is.
fn badge<'a>(kind: FileKind, strength: f32, look: &'a Look) -> Element<'a, Event> {
    let side = PICTURE * scale(look);
    let (symbol, [red, green, blue]) = match kind {
        FileKind::Picture => (symbol::PICTURE, [0x3a, 0x8f, 0xa8]),
        FileKind::Document => (symbol::TEXT, [0x3f, 0x7b, 0xd0]),
        FileKind::Table => (symbol::TABLE, [0x3d, 0x8b, 0x57]),
        FileKind::Music => (symbol::MUSIC, [0xcb, 0x5a, 0x86]),
        FileKind::Video => (symbol::VIDEO, [0x86, 0x5a, 0xc8]),
        FileKind::Pdf => (symbol::PDF, [0xc4, 0x43, 0x3d]),
        FileKind::Folder => (symbol::FOLDER, [0xdc, 0xa6, 0x48]),
        FileKind::Archive => (symbol::ARCHIVE, [0x9a, 0x70, 0x4c]),
        FileKind::Code => (symbol::CODE, [0x2f, 0x8c, 0x86]),
        FileKind::Program => (symbol::PROGRAM, [0x5b, 0x67, 0xc9]),
        FileKind::Other => (symbol::FILE, [0x68, 0x72, 0x80]),
    };
    let strength = strength * look.strength;
    let white = Color::from_rgba(1.0, 1.0, 1.0, strength);
    let ground = Color {
        a: strength,
        ..Color::from_rgb8(red, green, blue)
    };
    container(glyph(symbol, look).size(side * 0.5).color(white))
        .center(side)
        .style(move |_| container::Style {
            background: Some(Background::Color(ground)),
            border: border::rounded(side * 0.27),
            ..container::Style::default()
        })
        .into()
}
