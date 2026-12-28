//! What the settings page changes about the dock.

use super::options::{Align, Edge, Growth, Mark, Options, Part};
use winfinite_theme::Color;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    On(bool),
    Icon(u16),
    Spacing(u16),
    Edge(Edge),
    Floating(bool),
    Align(Align),
    Radius(u16),
    Opacity(u16),
    /// Empty text goes back to the colour of the theme.
    Color(String),
    Border(bool),
    Mark(Mark),
    Growth(Growth),
    Labels(bool),
    HidesItself(bool),
    Show(Part, bool),
    Shift(Part, bool),
    /// Back to the usual style.
    Reset,
}

/// Returns whether an option changed. `color` is what was typed, which may not be one yet.
pub fn update(event: Event, options: &mut Options, color: &mut String) -> bool {
    let before = options.clone();
    match event {
        Event::On(wanted) => options.is_on = wanted,
        Event::Icon(size) => options.icon = size,
        Event::Spacing(spacing) => options.spacing = spacing,
        Event::Edge(edge) => options.edge = edge,
        Event::Floating(wanted) => options.is_floating = wanted,
        Event::Align(align) => options.align = align,
        Event::Radius(radius) => options.radius = radius,
        Event::Opacity(opacity) => options.opacity = opacity,
        Event::Color(text) => {
            match text.trim().parse::<Color>() {
                Ok(color) => options.color = Some(color),
                Err(_) if text.trim().is_empty() => options.color = None,
                Err(_) => {}
            }
            *color = text;
        }
        Event::Border(wanted) => options.has_border = wanted,
        Event::Mark(mark) => options.mark = mark,
        Event::Growth(growth) => options.growth = growth,
        Event::Labels(wanted) => options.has_labels = wanted,
        Event::HidesItself(wanted) => options.hides_itself = wanted,
        Event::Show(part, wanted) => options.show(part, wanted),
        Event::Shift(part, is_later) => options.shift(part, is_later),
        Event::Reset => {
            color.clear();
            *options = Options {
                is_on: before.is_on,
                started_before: before.started_before,
                pins: before.pins.clone(),
                ..Options::default()
            };
        }
    }
    *options != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_change_once_they_are_complete() {
        let (mut options, mut typed) = (Options::default(), String::new());
        let mut write = |text: &str, options: &mut Options| {
            let is_changed = update(Event::Color(text.to_owned()), options, &mut typed);
            (is_changed, options.color)
        };
        assert_eq!(write("#1020", &mut options), (false, None));
        let blue = Color {
            red: 0x10,
            green: 0x20,
            blue: 0x30,
            alpha: 255,
        };
        assert_eq!(write("#102030", &mut options), (true, Some(blue)));
        assert_eq!(write("#10203", &mut options), (false, Some(blue)));
        assert_eq!(write("", &mut options), (true, None));
    }

    #[test]
    fn the_usual_style_keeps_the_programs() {
        let mut options = Options {
            is_on: true,
            icon: 60,
            started_before: Some(true),
            pins: Some(Vec::new()),
            ..Options::default()
        };
        let mut typed = "#10".to_owned();
        assert!(update(Event::Reset, &mut options, &mut typed));
        assert_eq!((options.icon, typed.as_str()), (30, ""));
        assert!(options.is_on && options.pins.is_some());
        assert_eq!(options.started_before, Some(true));
        assert!(!update(Event::Reset, &mut options, &mut typed));
    }
}
