use crate::icon_store::IconStore;
use crate::launcher::Launcher;
use crate::look::Look;
use crate::page::{Event, Page, Tab, TweakRow};
use crate::settings::{Backend, Settings};
use crate::view::{dock_settings, launcher};
use crate::widget::{Kind, is_on};
use iced::widget::{
    Space, button, column, container, pick_list, row, scrollable, slider, text, text_input, toggler,
};
use iced::{Border, Center, Element, Fill, FillPortion, Theme, border};
use winfinite_platform::hotkey::Hotkey;
use winfinite_platform::tweaks::{TweakState, WINDOWS_SEARCH_GUIDANCE};
use winfinite_theme::{COLOR_SLOTS, NUMBERS, Surface};

pub(super) const TEXT: f32 = 14.0;
pub(super) const SMALL: f32 = 12.5;
pub(super) const GAP: f32 = 10.0;
const MARGIN: f32 = 24.0;
pub(super) const LABEL_WIDTH: f32 = 170.0;

/// A small launcher with example files that shows the theme being edited.
pub struct Sample<'a> {
    pub launcher: &'a Launcher,
    pub icons: &'a IconStore,
}

pub fn view<'a>(
    page: &'a Page,
    settings: &'a Settings,
    sample: &Sample<'a>,
    look: &'a Look,
) -> Element<'a, Event> {
    let tabs = Tab::ALL.into_iter().map(|tab| {
        let style = if tab == page.tab {
            button::primary
        } else {
            button::text
        };
        button(text(tab.label()).size(TEXT))
            .style(style)
            .on_press(Event::Tab(tab))
            .into()
    });
    let content = match page.tab {
        Tab::General => general(page, settings, look),
        Tab::Look => look_tab(page, settings, look),
        Tab::Desktop => desktop(settings, look),
        Tab::Dock => dock_settings::view(page, &settings.dock, look),
        Tab::Files => files(page, settings, look),
        Tab::Windows => windows(page, look),
    };
    let mut all = column![row(tabs).spacing(GAP)]
        .spacing(GAP * 1.5)
        .padding(MARGIN);
    if let Some(notice) = &page.notice {
        let style = if notice.is_error {
            text::danger
        } else {
            text::primary
        };
        all = all.push(text(&notice.text).size(TEXT).style(style));
    }
    if page.tab == Tab::Look {
        all = all.push(preview(sample, look));
    }
    let content = container(content).padding(iced::Padding::default().right(MARGIN));
    all = all.push(scrollable(content).height(Fill).width(Fill));
    container(all).width(Fill).height(Fill).style(solid).into()
}

/// The windows themselves are transparent, so this one brings its own background.
fn solid(theme: &Theme) -> container::Style {
    container::background(theme.palette().background)
}

pub(super) fn heading<'a>(title: &'a str) -> Element<'a, Event> {
    text(title).size(TEXT + 3.0).into()
}

pub(super) fn small<'a>(content: impl text::IntoFragment<'a>, look: &Look) -> Element<'a, Event> {
    let muted = look.color(look.palette().muted);
    text(content).size(SMALL).color(muted).into()
}

pub(super) fn action<'a>(
    label: impl text::IntoFragment<'a>,
    event: Event,
    look: &'a Look,
) -> Element<'a, Event> {
    button(text(label).size(TEXT))
        .style(|_, status| look.control(status))
        .on_press(event)
        .into()
}

pub(super) fn labelled<'a>(
    label: &'a str,
    control: impl Into<Element<'a, Event>>,
) -> Element<'a, Event> {
    row![text(label).size(TEXT).width(LABEL_WIDTH), control.into()]
        .spacing(GAP)
        .align_y(Center)
        .into()
}

pub(super) fn switch<'a>(
    label: &'a str,
    is_on: bool,
    event: impl Fn(bool) -> Event + 'a,
) -> Element<'a, Event> {
    toggler(is_on)
        .label(label)
        .text_size(TEXT)
        .spacing(GAP)
        .on_toggle(event)
        .into()
}

fn general<'a>(page: &'a Page, settings: &'a Settings, look: &'a Look) -> Element<'a, Event> {
    let suggestions = Hotkey::suggestions()
        .into_iter()
        .map(|hotkey| action(hotkey.to_string(), Event::HotkeyChosen(hotkey), look));
    let paused = settings.paused_apps.iter().enumerate().map(|(index, app)| {
        action(
            format!("{app}  \u{d7}"),
            Event::PausedAppRemoved(index),
            look,
        )
    });
    column![
        heading("Hotkey"),
        row![
            text_input("Alt+Space", &page.hotkey)
                .size(TEXT)
                .width(220)
                .on_input(Event::HotkeyTyped)
                .on_submit(Event::HotkeySubmitted),
            action("Use this", Event::HotkeySubmitted, look),
        ]
        .spacing(GAP),
        row(suggestions).spacing(GAP / 2.0),
        heading("Leave the hotkey to these programs"),
        small(
            "While one of them is in front, the hotkey belongs to it.",
            look
        ),
        row![
            text_input("Program name, such as Discord", &page.paused_app)
                .size(TEXT)
                .width(280)
                .on_input(Event::PausedAppTyped)
                .on_submit(Event::PausedAppAdded),
            action("Add", Event::PausedAppAdded, look),
        ]
        .spacing(GAP),
        row(paused).spacing(GAP / 2.0).wrap(),
        heading("Startup"),
        switch(
            "Start when I sign in",
            page.starts_with_windows,
            Event::StartWithWindows
        ),
        heading("History"),
        switch(
            "Show things I open often higher up",
            settings.remember_opened,
            Event::RememberOpened
        ),
        small("The history stays on this computer.", look),
        action("Clear history", Event::ClearHistory, look),
        heading("Before uninstalling"),
        clean_up(page.is_cleaning_up, look),
    ]
    .spacing(GAP)
    .into()
}

fn desktop<'a>(settings: &'a Settings, look: &'a Look) -> Element<'a, Event> {
    let widgets = Kind::ALL.into_iter().map(|kind| {
        let is_on = is_on(&settings.widgets, kind);
        switch(kind.label(), is_on, move |wanted| {
            Event::Widget(kind, wanted)
        })
    });
    column![
        heading("Island"),
        switch(
            "Show the island at the top of the desktop",
            settings.island,
            Event::Island
        ),
        small(
            "It shows the time, music and timers, and the search opens from it. It leaves while a \
             program is in front.",
            look
        ),
        heading("Widgets"),
        small(
            "They stay on the desktop, behind your programs. Drag them where you like, and \
             right-click one to remove it.",
            look
        ),
        column(widgets).spacing(GAP),
    ]
    .spacing(GAP)
    .into()
}

fn clean_up(is_asking: bool, look: &Look) -> Element<'_, Event> {
    if !is_asking {
        let label = "Delete my settings and undo changes to Windows";
        return action(label, Event::AskCleanUp(true), look);
    }
    column![
        small(
            "This deletes your settings, own themes and history, undoes what you changed in the \
             Windows tab, and quits. It can't be undone.",
            look
        ),
        row![
            action("Delete and quit", Event::CleanUp, look),
            action("Cancel", Event::AskCleanUp(false), look),
        ]
        .spacing(GAP),
    ]
    .spacing(GAP)
    .into()
}

fn files<'a>(page: &'a Page, settings: &'a Settings, look: &'a Look) -> Element<'a, Event> {
    let service = &page.service;
    let idle = row![
        slider(1..=60, service.idle_minutes, Event::IdleMinutes).width(240),
        text(format!("{} min", service.idle_minutes)).size(TEXT),
    ]
    .spacing(GAP)
    .align_y(Center);
    column![
        heading("Where file results come from"),
        pick_list(Backend::ALL, Some(settings.backend), Event::Backend).text_size(TEXT),
        switch(
            "Treat hiragana and katakana as the same",
            settings.fold_kana,
            Event::FoldKana
        ),
        heading("Index service"),
        small(
            "Reading the file table needs high privileges, so a separate service does it. It \
             starts when you open the launcher and exits when you haven't searched for a while.",
            look
        ),
        labelled("Exit after", idle),
        switch(
            "Keep it running all the time",
            service.always_on,
            Event::AlwaysOn
        ),
        labelled(
            "Also search these drives",
            text_input("E:, F:", &service.extra_drives)
                .size(TEXT)
                .width(240)
                .on_input(Event::ExtraDrives),
        ),
        small(
            "Fixed NTFS drives are always included. USB drives can't be ejected while searched.",
            look
        ),
        action(
            "Apply (asks for administrator rights)",
            Event::ApplyService,
            look
        ),
    ]
    .spacing(GAP)
    .into()
}

fn preview<'a>(sample: &Sample<'a>, look: &'a Look) -> Element<'a, Event> {
    let size = launcher::size(sample.launcher, look);
    let launcher = launcher::view(sample.launcher, sample.icons, look).map(|_| Event::Ignored);
    let stage = container(container(launcher).width(size.width).height(size.height))
        .padding(GAP)
        .center_x(Fill)
        .height(size.height.min(260.0) + 2.0 * GAP)
        .clip(true)
        .style(backdrop);
    stage.into()
}

/// Stands for a wallpaper, so that translucency is visible.
fn backdrop(_: &Theme) -> container::Style {
    let gradient = iced::gradient::Linear::new(iced::Degrees(120.0))
        .add_stop(0.0, iced::color!(0x5b6ee1))
        .add_stop(0.5, iced::color!(0xb86fc6))
        .add_stop(1.0, iced::color!(0xf2a65a));
    container::Style {
        background: Some(gradient.into()),
        border: border::rounded(8),
        ..container::Style::default()
    }
}

fn look_tab<'a>(page: &'a Page, settings: &'a Settings, look: &'a Look) -> Element<'a, Event> {
    let chosen = |id: &str| page.themes.iter().find(|theme| theme.id == id).cloned();
    let themes = page.themes.as_slice();
    let mut choice = column![labelled(
        "Theme",
        pick_list(themes, chosen(&settings.theme), Event::Theme).text_size(TEXT),
    )]
    .spacing(GAP);
    if settings.match_windows {
        choice = choice.push(labelled(
            "While Windows is light",
            pick_list(themes, chosen(&settings.light_theme), Event::LightTheme).text_size(TEXT),
        ));
    }
    column![
        choice,
        switch(
            "Use a different theme while Windows is light",
            settings.match_windows,
            Event::MatchWindows
        ),
        row![
            action("Import", Event::ImportTheme, look),
            action("Export", Event::ExportTheme, look),
        ]
        .spacing(GAP),
        editor(page, look),
    ]
    .spacing(GAP)
    .into()
}

fn editor<'a>(page: &'a Page, look: &'a Look) -> Element<'a, Event> {
    let theme = &page.draft.theme;
    let numbers = NUMBERS.iter().enumerate().map(|(index, number)| {
        let value = (number.get)(theme);
        let digits = if number.step < 0.1 {
            2
        } else {
            usize::from(number.step < 1.0)
        };
        row![
            text(number.label).size(SMALL).width(110),
            slider(number.min..=number.max, value, move |value| {
                Event::Number(index, value)
            })
            .step(number.step)
            .width(Fill),
            text(format!("{value:.digits$}")).size(SMALL).width(44),
        ]
        .spacing(GAP)
        .align_y(Center)
        .into()
    });
    let colors = COLOR_SLOTS.iter().enumerate().map(|(index, slot)| {
        let color = (slot.get)(&theme.colors);
        let swatch = iced::Color::from_rgba8(color.red, color.green, color.blue, color.opacity());
        let typed = page.draft.colors.get(index).map_or("", String::as_str);
        row![
            text(slot.label).size(SMALL).width(90),
            container(Space::new().width(20).height(20)).style(move |theme: &Theme| {
                container::background(swatch).border(Border {
                    color: theme.palette().text,
                    width: 1.0,
                    radius: border::radius(4),
                })
            }),
            text_input("#rrggbb", typed)
                .size(SMALL)
                .on_input(move |text| Event::Color(index, text)),
        ]
        .spacing(GAP)
        .align_y(Center)
        .into()
    });
    let mut buttons = row![].spacing(GAP);
    if page.draft.is_changed {
        buttons = buttons
            .push(
                button(text("Save theme").size(TEXT))
                    .style(button::primary)
                    .on_press(Event::SaveTheme),
            )
            .push(action("Undo changes", Event::RevertTheme, look));
    }
    column![
        heading("Customise"),
        labelled(
            "Name",
            text_input("Name", &theme.name)
                .size(TEXT)
                .on_input(Event::ThemeName),
        ),
        labelled(
            "Font",
            text_input("System font", &theme.text.font)
                .size(TEXT)
                .on_input(Event::ThemeFont),
        ),
        labelled(
            "Background",
            pick_list(Surface::ALL, Some(theme.surface), Event::Surface).text_size(TEXT),
        ),
        row![
            column(numbers).spacing(GAP / 2.0).width(FillPortion(3)),
            column(colors).spacing(GAP / 2.0).width(FillPortion(2)),
        ]
        .spacing(MARGIN),
        small(
            "Colours and opacity are adjusted where text would be hard to read.",
            look
        ),
        buttons,
    ]
    .spacing(GAP)
    .into()
}

fn windows<'a>(page: &'a Page, look: &'a Look) -> Element<'a, Event> {
    let rows = page
        .tweaks
        .iter()
        .map(|row| tweak_view(row, page.asking, look));
    let mut content = column![
        heading("Quieter Windows"),
        small(
            "Optional. Each change shows exactly what it does first and can be undone here.",
            look
        ),
    ]
    .spacing(GAP);
    if page.tweaks.is_empty() {
        content = content.push(small("These are only available on Windows.", look));
    }
    content
        .push(column(rows).spacing(GAP * 1.5))
        .push(heading("Windows Search service"))
        .push(small(WINDOWS_SEARCH_GUIDANCE, look))
        .into()
}

fn tweak_view<'a>(row: &'a TweakRow, asking: Option<&str>, look: &'a Look) -> Element<'a, Event> {
    let id = row.tweak.id;
    let mut content = column![
        text(row.tweak.title).size(TEXT),
        small(row.tweak.note, look)
    ]
    .spacing(4);
    let (state, preview) = match &row.state {
        Ok(known) => known,
        Err(reason) => {
            let reason = text(reason).size(SMALL).style(text::danger);
            return content.push(reason).into();
        }
    };
    content = match state {
        TweakState::On => content.push(action("Undo", Event::Tweak(id, false), look)),
        TweakState::AlreadySet => content.push(small("Windows is already set up this way.", look)),
        TweakState::Off if asking == Some(id) => content
            .push(small(
                format!(
                    "Changes {} from {} to {}.",
                    preview.place, preview.before, preview.after
                ),
                look,
            ))
            .push(action("Make this change", Event::Tweak(id, true), look)),
        TweakState::Off => content.push(action("Show the change", Event::ShowTweak(id), look)),
    };
    content.into()
}
