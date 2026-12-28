use super::{
    Contents, Ground, age, bold, bold_within, card, muted, pill, quiet, scroll, small_within,
};
use crate::look::Look;
use crate::view::panels::{scale, small, symbol};
use iced::widget::{Space, button, column, container, row};
use iced::{Background, Center, Element, Fill, border};
use std::time::SystemTime;
use winfinite_platform::notifications::{Access, Notice};

/// How wide the texts can be.
const TEXT: f32 = 410.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Lets Windows ask for access.
    Ask,
    Open(u32),
    Remove(u32),
    Clear,
}

pub fn view<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let pages = contents.pages;
    let (text, action) = match pages.access {
        Access::Allowed => return list(contents, look),
        Access::Missing => (
            "Run the installer again and tick \"Show notifications\" to see them here.",
            None,
        ),
        Access::Unasked => (
            "Windows asks you once whether they may be shown here.",
            Some("Show notifications"),
        ),
        Access::Denied => (
            "Allow it in Windows' settings under Privacy & security, Notifications.",
            None,
        ),
    };
    let mut content = column![small(text, look).color(muted(look))]
        .spacing(14.0 * scale(look))
        .align_x(Center);
    if let Some(action) = action {
        content = content.push(pill(small(action, look), Ground::Always, Event::Ask, look));
    }
    container(content).center(Fill).into()
}

fn list<'a>(contents: Contents<'a>, look: &'a Look) -> Element<'a, Event> {
    let pages = contents.pages;
    let scale = scale(look);
    let mut title = row![
        bold("Notifications", 1.15, look),
        small(pages.notices.len().to_string(), look).color(muted(look)),
        Space::new().width(Fill),
    ]
    .spacing(12.0 * scale)
    .height(26.0 * scale)
    .align_y(Center);
    if pages.notices.is_empty() {
        let note = small("Nothing new", look).color(muted(look));
        return column![title, container(note).center(Fill)].into();
    }
    title = title.push(pill(
        small("Clear all", look),
        Ground::Always,
        Event::Clear,
        look,
    ));
    let now = SystemTime::from(contents.facts.time);
    let mut content = column![].spacing(6.0 * scale);
    for (app, notices) in pages.notices_by_app() {
        content = content.push(small(app, look).color(muted(look)));
        for notice in notices {
            content = content.push(entry(notice, now, look));
        }
    }
    column![title, scroll(content)].spacing(8.0 * scale).into()
}

fn entry<'a>(notice: &'a Notice, now: SystemTime, look: &'a Look) -> Element<'a, Event> {
    let scale = scale(look);
    let passed = now.duration_since(notice.arrived).unwrap_or_default();
    let mut texts = column![bold_within(&notice.title, 1.05, TEXT, look)].spacing(3.0 * scale);
    if !notice.text.is_empty() {
        texts = texts.push(small_within(&notice.text, TEXT, look).color(muted(look)));
    }
    let content = row![
        container(texts).width(Fill).clip(true),
        small(age(passed.as_secs()), look).color(muted(look)),
        quiet(symbol::STOP, Event::Remove(notice.id), look),
    ]
    .spacing(8.0 * scale)
    .align_y(Center);
    button(content)
        .width(Fill)
        .padding([7.0 * scale, 12.0 * scale])
        .style(move |_, status| {
            let style = card(look);
            let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let ground = Background::Color(look.color(look.palette().selection));
            button::Style {
                background: if is_hovered {
                    Some(ground)
                } else {
                    style.background
                },
                border: border::rounded(style.border.radius),
                ..button::Style::default()
            }
        })
        .on_press(Event::Open(notice.id))
        .into()
}
