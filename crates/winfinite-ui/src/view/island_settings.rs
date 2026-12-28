//! The settings of the island and its pages.

use super::settings::{GAP, action, heading, small, switch};
use crate::island::Tab;
use crate::look::Look;
use crate::page::Event;
use crate::settings::{PageChoice, Pages, Settings};
use iced::Element;
use iced::widget::{column, row};

fn lyrics<'a>(pages: &'a Pages, look: &'a Look) -> Element<'a, Event> {
    let choose = Event::PickLyricsFolder;
    let folder = if pages.lyrics_folder.is_empty() {
        row![action("Choose a folder with .lrc files", choose, look)]
    } else {
        let none = Event::Page(PageChoice::LyricsFolder(String::new()));
        row![
            action("Change the folder", choose, look),
            action("Stop using it", none, look),
        ]
    };
    let mut lyrics = column![
        heading("Lyrics"),
        switch("Look for lyrics online", pages.finds_lyrics, |wanted| {
            Event::Page(PageChoice::FindLyrics(wanted))
        }),
        small(
            "For each piece that plays, this sends its title, artist, album and length to \
             lrclib.net, a free service. Like any website, it also sees your internet address. \
             Nothing is sent while this is off, or about what plays in a browser.",
            look
        ),
        folder.spacing(GAP),
    ]
    .spacing(GAP);
    if !pages.lyrics_folder.is_empty() {
        lyrics = lyrics.push(small(pages.lyrics_folder.as_str(), look));
    }
    lyrics.into()
}

pub(super) fn view<'a>(settings: &'a Settings, look: &'a Look) -> Element<'a, Event> {
    let pages = &settings.pages;
    let shown = |tab: Tab| -> Element<'a, Event> {
        let is_shown = !pages.hidden.contains(&tab);
        switch(tab.name(), is_shown, move |wanted| {
            Event::Page(PageChoice::Show(tab, wanted))
        })
    };
    let halves = Tab::ALL.split_at(Tab::ALL.len().div_ceil(2));
    let shown = [halves.0, halves.1].map(|tabs| {
        let switches = tabs.iter().map(|tab| shown(*tab));
        column(switches).spacing(GAP).width(220).into()
    });
    column![
        heading("Island"),
        switch(
            "Show the island at the top of the desktop",
            settings.island,
            Event::Island
        ),
        small(
            "The search opens from it, and it leaves while a program is in front.",
            look
        ),
        switch(
            "Open it when the mouse rests on it",
            pages.opens_on_hover,
            |wanted| Event::Page(PageChoice::OpenOnHover(wanted))
        ),
        heading("Pages"),
        row(shown).spacing(GAP),
        heading("Clipboard"),
        switch("Remember what I copy", pages.keeps_clipboard, |wanted| {
            Event::Page(PageChoice::KeepClipboard(wanted))
        }),
        small(
            "Only until you quit. Pinned entries are saved, encrypted for your account. What \
             password managers mark as private is never remembered.",
            look
        ),
        heading("Notifications"),
        switch(
            "Show the notifications of other programs",
            pages.shows_notifications,
            |wanted| Event::Page(PageChoice::ShowNotifications(wanted))
        ),
        small(
            "WinFinite then reads those that Windows holds. They are never saved or sent. Removing \
             one here removes it in Windows too.",
            look
        ),
        lyrics(pages, look),
    ]
    .spacing(GAP)
    .into()
}
