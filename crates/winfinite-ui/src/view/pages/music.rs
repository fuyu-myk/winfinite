use super::{Contents, bold_within, muted, note, quiet, small_within};
use crate::island::timer::clock;
use crate::look::Look;
use crate::view::drawn::{self, Player};
use crate::view::panels::{Event, cover, rail_style, scale, small, symbol};
use iced::widget::{Space, button, column, container, image, row, slider, stack};
use iced::{Background, Border, Bottom, Center, Color, Element, Fill, Right, border};
use winfinite_platform::media::{MediaCommand, Track};
use winfinite_platform::volume::Level;

const COVER: f32 = 84.0;
const BADGE: f32 = 26.0;
/// How wide the names can be.
const NAMES: f32 = 256.0;
const BYLINE: f32 = 1.1;
const LINE: f32 = 510.0;

pub fn view<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let facts = contents.facts;
    let Some(track) = facts.track else {
        return note("Nothing is playing", look);
    };
    let known = &contents.pages.music;
    let scale = scale(look);
    let accent = look.color(known.accent.unwrap_or(look.palette().accent));
    let picture = stack![
        container(cover(facts, COVER * scale, look)),
        container(badge(contents, look))
            .align_right(Fill)
            .align_bottom(Fill)
    ]
    .width((COVER + 7.0) * scale)
    .height((COVER + 5.0) * scale);
    let names = column![
        bold_within(&track.title, 1.4, NAMES, look),
        small_within(&byline(track), NAMES / BYLINE, look)
            .size(look.resolved.theme.text.detail * BYLINE)
            .color(accent),
        Space::new().height(Fill),
        drawn::spectrum(facts.bands.unwrap_or_default(), accent, look),
    ]
    .spacing(4.0 * scale)
    .height((COVER - 4.0) * scale);
    let names = container(names).width(Fill).clip(true);
    let controls = column![buttons(track, look), volume(known.level, accent, look)]
        .spacing(12.0 * scale)
        .align_x(Center);
    let mut page = column![
        row![picture, names, controls]
            .spacing(16.0 * scale)
            .align_y(Center),
        progress(contents, track, accent, look),
    ]
    .spacing(6.0 * scale);
    if let Some([now, next]) = &known.lyrics {
        let lines = column![
            bold_within(now, 1.15, LINE, look),
            small_within(next, LINE, look).color(muted(look)),
        ]
        .spacing(3.0 * scale)
        .align_x(Center);
        page = page.push(container(lines).center_x(Fill).clip(true));
    }
    page.into()
}

fn byline(track: &Track) -> String {
    let parts = [track.album.as_str(), track.artist.as_str()];
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("  |  ")
}

/// Which program plays, on the lower right corner of the cover.
fn badge<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let side = BADGE * scale(look);
    let app = contents.pages.music.app.as_ref();
    let Some(icon) = app.and_then(|app| contents.icons.get(app)) else {
        return Space::new().into();
    };
    let picture = image(icon.clone())
        .width(side * 0.7)
        .height(side * 0.7)
        .opacity(look.strength);
    let ground = Color {
        a: look.strength,
        ..Color::from_rgb8(0x0b, 0x0b, 0x0b)
    };
    container(picture)
        .center(side)
        .style(move |_| container::Style {
            background: Some(Background::Color(ground)),
            border: border::rounded(side * 0.3),
            ..container::Style::default()
        })
        .into()
}

fn buttons<'a>(track: &Track, look: &'a Look) -> Element<'a, Event> {
    let toggle = if track.is_playing {
        Player::Pause
    } else {
        Player::Play
    };
    row![
        press(Player::Back, 19.0, MediaCommand::Previous, look),
        press(toggle, 24.0, MediaCommand::Toggle, look),
        press(Player::Forward, 19.0, MediaCommand::Next, look),
    ]
    .spacing(10.0 * scale(look))
    .align_y(Center)
    .into()
}

pub(super) fn press<'a>(
    kind: Player,
    size: f32,
    command: MediaCommand,
    look: &'a Look,
) -> Element<'a, Event> {
    let side = 38.0 * scale(look);
    let color = look.color(look.palette().text);
    let symbol = drawn::player(kind, size * scale(look), color);
    button(container(symbol).center(Fill))
        .width(side)
        .height(side)
        .padding(0)
        .style(move |_, status| {
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let ground = Background::Color(look.color(look.palette().chip));
            button::Style {
                background: is_hovered.then_some(ground),
                border: Border {
                    color: look.color(look.palette().accent),
                    width: f32::from(u8::from(is_hovered && look.is_high_contrast())),
                    radius: border::radius(side / 2.0),
                },
                ..button::Style::default()
            }
        })
        .on_press(Event::Media(command))
        .into()
}

fn volume<'a>(level: Option<Level>, accent: Color, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let Some(level) = level else {
        return Space::new().height(24.0 * scale).into();
    };
    let share = level.share.clamp(0.0, 1.0);
    let symbol = if level.is_muted {
        symbol::MUTED
    } else {
        // Silent, and then a quiet, a middle and a loud one.
        symbol::VOLUME[(share * 3.0).ceil() as usize]
    };
    let shown = if level.is_muted { 0.0 } else { share };
    let rail = slider(0.0..=1.0, shown, Event::Volume)
        .step(0.01)
        .width(104.0 * scale)
        .height(16.0 * scale)
        .style(move |_, _| {
            let mut style = rail_style(look);
            style.rail.backgrounds.0 = Background::Color(accent);
            style
        });
    row![quiet(symbol, Event::Mute, look), rail]
        .spacing(4.0 * scale)
        .align_y(Center)
        .into()
}

fn progress<'a>(
    contents: Contents<'a>,
    track: &Track,
    accent: Color,
    look: &'a Look,
) -> Element<'a, Event> {
    let facts = contents.facts;
    // Some programs don't tell how long a piece is, such as radio stations.
    if track.length.is_zero() {
        return Space::new().height(36.0 * scale(look)).into();
    }
    let now = track.position(facts.now);
    let share = (now.as_secs_f32() / track.length.as_secs_f32() * 1000.0) as u16;
    let share = facts.seek.unwrap_or(share);
    let position = facts
        .seek
        .map_or(now, |share| track.length * u32::from(share) / 1000);
    let left = track.length.saturating_sub(position);
    let time = |text: String| small(text, look).color(muted(look));
    column![
        drawn::progress(share, track.is_playing, facts.beat, accent, look),
        row![
            time(clock(position.as_secs())),
            Space::new().width(Fill),
            time(format!("-{}", clock(left.as_secs()))).align_x(Right),
        ]
        .align_y(Bottom),
    ]
    .into()
}
