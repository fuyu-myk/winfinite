//! What the panels of the island and the widgets on the desktop have in common.

use crate::island::timer::{PRESETS, Timer, clock, countdown};
use crate::look::{Look, line};
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, image, row, slider, text};
use iced::{Background, Border, Center, Color, Element, Fill, FillPortion, Font, border};
use jiff::Zoned;
use std::time::{Duration, Instant};
use winfinite_platform::icons::Icon;
use winfinite_platform::media::{MediaCommand, Track};
use winfinite_platform::power::Battery;
use winfinite_platform::spectrum::{BANDS, Bands};

/// The sizes below are meant for small text of this size, and grow with it.
const NORMAL_TEXT: f32 = 12.0;
const BAR_HEIGHTS: [f32; 4] = [0.9, 1.7, 1.2, 2.1];

/// The radius of the corners of a cover, as a share of its side.
const ROUNDING: f32 = 0.18;

const SYMBOLS: Font = if cfg!(windows) {
    Font::with_name("Segoe Fluent Icons")
} else {
    Font::DEFAULT
};

pub(super) mod symbol {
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
    pub const OVERVIEW: char = '\u{f0e2}';
    pub const CLIPBOARD: char = '\u{f0e3}';
    pub const SHELF: char = '\u{e7b8}';
    pub const BELL: char = '\u{ea8f}';
    pub const CALENDAR: char = '\u{e787}';
    pub const EDIT: char = '\u{e70f}';
    pub const DONE: char = '\u{e73e}';
    pub const LEFT: char = '\u{e76b}';
    pub const RIGHT: char = '\u{e76c}';
    pub const VOLUME: [char; 4] = ['\u{e992}', '\u{e993}', '\u{e994}', '\u{e995}'];
    pub const MUTED: char = '\u{e74f}';
    pub const DELETE: char = '\u{e74d}';
    pub const PIN: char = '\u{e718}';
    pub const PINNED: char = '\u{e840}';
    pub const LINK: char = '\u{e71b}';
    pub const DRAG: char = '\u{e7c2}';
    pub const TEXT: char = '\u{e8a5}';
    pub const PICTURE: char = '\u{e8b9}';
    pub const TABLE: char = '\u{e80a}';
    pub const VIDEO: char = '\u{e714}';
    pub const PDF: char = '\u{ea90}';
    pub const FOLDER: char = '\u{e8b7}';
    pub const ARCHIVE: char = '\u{f012}';
    pub const CODE: char = '\u{e943}';
    pub const PROGRAM: char = '\u{ecaa}';
    pub const FILE: char = '\u{e7c3}';
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Media(MediaCommand),
    SeekTo(u16),
    SeekDone,
    Volume(f32),
    Mute,
    Timer(TimerEvent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerEvent {
    Minutes(u64),
    Add(i64),
    Toggle,
    Cancel,
}

/// What is going on right now.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub track: Option<&'a Track>,
    pub timer: &'a Timer,
    pub battery: Option<Battery>,
    pub cover: Option<&'a image::Handle>,
    /// Where the slider of the music is held, in thousandths.
    pub seek: Option<u16>,
    /// Moves the bars.
    pub beat: f32,
    /// The tones that are heard now.
    pub bands: Option<Bands>,
    pub now: Instant,
    pub time: &'a Zoned,
}

pub fn scale(look: &Look) -> f32 {
    look.resolved.theme.text.detail / NORMAL_TEXT
}

pub(super) fn background(look: &Look, radius: f32) -> container::Style {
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

pub(super) fn music<'a>(facts: Facts<'a>, track: &'a Track, look: &'a Look) -> Element<'a, Event> {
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
    let piece = row![cover(facts, 68.0 * scale, look), names, bars(facts, look)]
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
        progress(facts, track, look),
        container(controls).center_x(Fill)
    ]
    .spacing(10.0 * scale)
    .into()
}

/// Some programs don't tell how long a piece is, such as radio stations.
fn progress<'a>(facts: Facts<'a>, track: &Track, look: &'a Look) -> Element<'a, Event> {
    let height = line(look.resolved.theme.text.detail);
    if track.length.is_zero() {
        return Space::new().height(height).into();
    }
    let now = track.position(facts.now);
    let share = (now.as_secs_f32() / track.length.as_secs_f32() * 1000.0) as u16;
    let share = facts.seek.unwrap_or(share);
    let position = facts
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

pub(super) fn timer<'a>(facts: Facts<'a>, spacing: f32, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let timer = facts.timer;
    let palette = look.palette();
    let left = text(countdown(timer.left(facts.now)))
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
        filled_bar(timer.progress(facts.now), look),
        row(presets).spacing(8.0 * scale),
    ]
    .spacing(spacing * scale)
    .into()
}

/// Rounds the corners of a cover, which the software renderer can't do.
pub fn cover_image(cover: &Icon) -> image::Handle {
    round_image(cover, ROUNDING)
}

/// `rounding` is a part of the shorter side.
pub fn round_image(cover: &Icon, rounding: f32) -> image::Handle {
    let mut pixels = cover.pixels.clone();
    let (width, height) = (cover.width as f32, cover.height as f32);
    let radius = width.min(height) * rounding;
    // How far a pixel reaches into the corner.
    let into = |place: f32, length: f32| (radius - place).max(place - (length - radius)).max(0.0);
    for (index, pixel) in (0..).zip(pixels.chunks_exact_mut(4)) {
        let x = into((index % cover.width) as f32 + 0.5, width);
        let y = into((index / cover.width) as f32 + 0.5, height);
        let part = (radius - x.hypot(y) + 0.5).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * part) as u8;
    }
    image::Handle::from_rgba(cover.width, cover.height, pixels)
}

/// `share` is between 0 and 1.
pub(super) fn filled_bar<'a, E: 'a>(share: f32, look: &'a Look) -> Element<'a, E> {
    let height = 4.0 * scale(look);
    let part = |color: winfinite_theme::Color, share| {
        let bar = container(Space::new().width(Fill).height(height))
            .style(move |_| bar_style(look.color(color)));
        container(bar).width(FillPortion(share))
    };
    // A part without any width would take all of it.
    let share = ((share * 1000.0) as u16).clamp(1, 999);
    row![
        part(look.palette().accent, share),
        part(rest_color(look), 1000 - share)
    ]
    .into()
}

pub(super) fn cover<'a, E: 'a>(facts: Facts<'a>, side: f32, look: &'a Look) -> Element<'a, E> {
    let radius = side * ROUNDING;
    if let Some(cover) = facts.cover {
        let picture = image(cover.clone())
            .width(side)
            .height(side)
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

pub(super) fn bars_width(look: &Look) -> f32 {
    let count = BAR_HEIGHTS.len() as f32;
    (count * 3.0 + (count - 1.0) * 2.0) * scale(look)
}

/// Moves while music plays, as far as possible with what is heard.
pub(super) fn bars<'a, E: 'a>(facts: Facts<'a>, look: &'a Look) -> Element<'a, E> {
    let is_playing = facts.track.is_some_and(|track| track.is_playing);
    let scale = scale(look);
    let bars = BAR_HEIGHTS.iter().enumerate().map(|(index, speed)| {
        let swing = if let Some(bands) = facts.bands {
            let width = BANDS / BAR_HEIGHTS.len();
            let bands = &bands[index * width..][..width];
            bands.iter().sum::<f32>() / width as f32
        } else if is_playing {
            (facts.beat * speed * 4.0 + index as f32 * 1.3).sin().abs()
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

pub(super) fn round(symbol: char, event: Event, look: &Look) -> Element<'_, Event> {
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

pub(super) fn rail_style(look: &Look) -> slider::Style {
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
pub(super) fn rest_color(look: &Look) -> winfinite_theme::Color {
    if look.is_high_contrast() {
        look.palette().muted.with_opacity(0.4)
    } else {
        look.palette().selection
    }
}

pub(super) fn bar_style(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(color)),
        border: border::rounded(2),
        ..container::Style::default()
    }
}

pub(super) fn small<'a>(
    content: impl text::IntoFragment<'a>,
    look: &Look,
) -> iced::widget::Text<'a> {
    text(content)
        .size(look.resolved.theme.text.detail)
        .font(look.font)
        .color(look.color(look.palette().text))
        .wrapping(Wrapping::None)
}

pub(super) fn glyph<'a>(symbol: char, look: &Look) -> iced::widget::Text<'a> {
    text(symbol)
        .size(look.resolved.theme.text.detail * 1.25)
        .font(SYMBOLS)
}

/// The icon font has a picture for every tenth.
pub(super) fn battery_symbol(battery: Battery) -> char {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_get_round_corners() {
        let handle = cover_image(&Icon {
            width: 40,
            height: 20,
            pixels: vec![200; 40 * 20 * 4],
        });
        let image::Handle::Rgba { pixels, .. } = handle else {
            panic!("the picture changed its form");
        };
        let alpha = |x: usize, y: usize| pixels[(y * 40 + x) * 4 + 3];
        for (x, y) in [(0, 0), (39, 0), (0, 19), (39, 19)] {
            assert_eq!(alpha(x, y), 0);
        }
        for (x, y) in [(20, 0), (0, 10), (20, 10), (39, 10), (3, 3)] {
            assert_eq!(alpha(x, y), 200, "{x} {y}");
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
