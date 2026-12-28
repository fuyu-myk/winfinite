//! The tab of the settings page about the dock.

use super::settings::{GAP, LABEL_WIDTH, SMALL, TEXT, action, heading, labelled, small, switch};
use crate::dock::options::{Align, Edge, Growth, Mark, Options, Part};
use crate::dock::page::Event as DockEvent;
use crate::look::Look;
use crate::page::{Event, Page};
use iced::widget::{
    Column, button, column, container, pick_list, row, slider, text, text_input, toggler,
};
use iced::{Center, Element};
use std::ops::RangeInclusive;

pub(super) fn view<'a>(page: &'a Page, options: &'a Options, look: &'a Look) -> Element<'a, Event> {
    let mut content = column![
        heading("Dock"),
        switch(
            "Show the dock instead of the Windows taskbar",
            options.is_on,
            |wanted| Event::Dock(DockEvent::On(wanted))
        ),
        small(
            "WinFinite then also starts when you sign in. The Windows taskbar comes back when you \
             switch this off or quit WinFinite.",
            look
        ),
    ]
    .spacing(GAP);
    if options.is_on {
        content = content
            .push(page.is_start_blocked.then(|| {
                text(
                    "WinFinite is switched off in the startup apps of Windows, so you get the \
                     Windows taskbar after you sign in. Switch it on in Task Manager, under \
                     Startup apps.",
                )
                .size(SMALL)
            }))
            .push(place(options))
            .push(style(page, options, look))
            .push(behaviour(options, look))
            .push(parts(options, look))
            .push(action(
                "Back to the usual style",
                Event::Dock(DockEvent::Reset),
                look,
            ));
    }
    content.into()
}

fn place(options: &Options) -> Column<'_, Event> {
    column![
        heading("Size and place"),
        number("Icons", options.icon, Options::ICON, "px", DockEvent::Icon),
        number(
            "Space between icons",
            options.spacing,
            Options::SPACING,
            "px",
            DockEvent::Spacing
        ),
        labelled(
            "Edge of the screen",
            pick_list(Edge::CHOICES, Some(options.edge), |edge| {
                Event::Dock(DockEvent::Edge(edge))
            })
            .text_size(TEXT),
        ),
        labelled(
            "Position",
            pick_list(Align::CHOICES, Some(options.align), |align| {
                Event::Dock(DockEvent::Align(align))
            })
            .text_size(TEXT),
        ),
        switch("Leave a gap to the edge", options.is_floating, |wanted| {
            Event::Dock(DockEvent::Floating(wanted))
        }),
    ]
    .spacing(GAP)
}

fn style<'a>(page: &'a Page, options: &'a Options, look: &'a Look) -> Column<'a, Event> {
    column![
        heading("Style"),
        number(
            "Round corners",
            options.radius,
            Options::RADIUS,
            "px",
            DockEvent::Radius
        ),
        number(
            "Opacity",
            options.opacity,
            Options::OPACITY,
            "%",
            DockEvent::Opacity
        ),
        labelled(
            "Colour",
            text_input("Same as the theme", &page.dock_color)
                .size(TEXT)
                .width(180)
                .on_input(|text| Event::Dock(DockEvent::Color(text))),
        ),
        small("Write it as #rrggbb, or leave it empty.", look),
        labelled(
            "Running programs",
            pick_list(Mark::CHOICES, Some(options.mark), |mark| {
                Event::Dock(DockEvent::Mark(mark))
            })
            .text_size(TEXT),
        ),
        switch("Thin border", options.has_border, |wanted| {
            Event::Dock(DockEvent::Border(wanted))
        }),
    ]
    .spacing(GAP)
}

fn behaviour<'a>(options: &'a Options, look: &'a Look) -> Column<'a, Event> {
    column![
        heading("Under the mouse"),
        labelled(
            "Icons grow",
            pick_list(Growth::CHOICES, Some(options.growth), |growth| {
                Event::Dock(DockEvent::Growth(growth))
            })
            .text_size(TEXT),
        ),
        switch("Show names", options.has_labels, |wanted| {
            Event::Dock(DockEvent::Labels(wanted))
        }),
        switch(
            "Hide the dock until the mouse touches the edge",
            options.hides_itself,
            |wanted| Event::Dock(DockEvent::HidesItself(wanted))
        ),
        small("Maximised windows use the whole screen then.", look),
    ]
    .spacing(GAP)
}

fn parts<'a>(options: &'a Options, look: &'a Look) -> Column<'a, Event> {
    let rows = options.parts.iter().map(|part| {
        let part = *part;
        // Nobody could start anything without them.
        let shown: Element<'a, Event> = if part == Part::Programs {
            text(part.label()).size(TEXT).into()
        } else {
            toggler(options.is_shown(part))
                .label(part.label())
                .text_size(TEXT)
                .spacing(GAP)
                .on_toggle(move |wanted| Event::Dock(DockEvent::Show(part, wanted)))
                .into()
        };
        row![
            container(shown).width(LABEL_WIDTH + 30.0),
            shift("Earlier", part, false, look),
            shift("Later", part, true, look),
        ]
        .spacing(GAP)
        .align_y(Center)
        .into()
    });
    column![
        heading("Parts"),
        small(
            "Drag programs on the dock to sort them. The arrow shows the Windows taskbar for a \
             moment, with the icons beside its clock.",
            look
        ),
        column(rows).spacing(GAP / 2.0),
    ]
    .spacing(GAP)
}

fn shift<'a>(label: &'a str, part: Part, is_later: bool, look: &'a Look) -> Element<'a, Event> {
    button(text(label).size(SMALL))
        .style(|_, status| look.control(status))
        .on_press(Event::Dock(DockEvent::Shift(part, is_later)))
        .into()
}

fn number<'a>(
    label: &'a str,
    value: u16,
    range: RangeInclusive<u16>,
    unit: &str,
    event: impl Fn(u16) -> DockEvent + 'a,
) -> Element<'a, Event> {
    let choice = row![
        slider(range, value, move |value| Event::Dock(event(value))).width(240),
        text(format!("{value} {unit}")).size(TEXT),
    ]
    .spacing(GAP)
    .align_y(Center);
    labelled(label, choice)
}
