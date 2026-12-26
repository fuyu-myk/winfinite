use crate::chips::{Chip, Role};
use crate::field::Field;
use crate::icon_store::IconStore;
use crate::item::{Command, Item};
use crate::keys::Press;
use crate::launcher::Launcher;
use crate::look::Look;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, image, row, scrollable, text, text_input};
use iced::{Center, Element, Fill, Size};
use jiff::{Timestamp, Zoned};
use winfinite_core::{SearchHit, Sort};

pub const INPUT: &str = "search";
pub const RESULTS: &str = "results";

#[derive(Debug, Clone)]
pub enum Event {
    Typed(String),
    Pressed(Press),
    ChipClicked(String),
    RowClicked(usize),
    Run(Command),
    SortBy(Sort),
    Scrolled(f32),
    OpenSettings,
}

/// How tall each part is, so that the window fits its content exactly.
struct Parts {
    chips: f32,
    results: f32,
    note: f32,
    footer: f32,
}

impl Parts {
    fn of(launcher: &Launcher, look: &Look) -> Parts {
        let layout = &look.resolved.theme.layout;
        let shown = |is_shown: bool, height: f32| if is_shown { height } else { 0.0 };
        let rows = launcher.items().len().min(usize::from(layout.rows)) as f32;
        Parts {
            chips: shown(!launcher.text().trim().is_empty(), look.chip_height()),
            results: rows * layout.row_height,
            note: shown(launcher.note().is_some(), look.note_height()),
            footer: shown(launcher.current().is_some(), look.note_height()),
        }
    }

    fn tallest(look: &Look) -> Parts {
        let layout = &look.resolved.theme.layout;
        Parts {
            chips: look.chip_height(),
            results: f32::from(layout.rows) * layout.row_height,
            note: look.note_height(),
            footer: look.note_height(),
        }
    }

    fn all(&self) -> [f32; 4] {
        [self.chips, self.results, self.note, self.footer]
    }
}

pub fn size(launcher: &Launcher, look: &Look) -> Size {
    size_of(&Parts::of(launcher, look), look)
}

/// The size when every part is shown and all rows are used.
pub fn tallest(look: &Look) -> Size {
    size_of(&Parts::tallest(look), look)
}

fn size_of(parts: &Parts, look: &Look) -> Size {
    let layout = &look.resolved.theme.layout;
    let parts = parts.all();
    let shown = parts.iter().filter(|height| **height > 0.0);
    let below: f32 = shown.map(|height| height + layout.gap).sum();
    let height = 2.0 * layout.padding + look.query_height() + below;
    Size::new(layout.width, height.ceil())
}

pub fn view<'a>(
    launcher: &'a Launcher,
    icons: &'a IconStore,
    look: &'a Look,
) -> Element<'a, Event> {
    let layout = &look.resolved.theme.layout;
    let parts = Parts::of(launcher, look);
    let mut content = column![query(launcher, look)].spacing(layout.gap);
    if parts.chips > 0.0 {
        content = content.push(container(chips(launcher, look)).height(parts.chips));
    }
    if parts.results > 0.0 {
        content = content.push(container(results(launcher, icons, look)).height(parts.results));
    }
    if let Some(note) = launcher.note() {
        let palette = look.palette();
        let color = if note.is_error {
            palette.error
        } else {
            palette.muted
        };
        let note = detail(note.text, look).color(look.color(color));
        content = content.push(line(note.into(), parts.note, look));
    }
    if let Some(item) = launcher.current() {
        content = content.push(line(footer(item, look), parts.footer, look));
    }
    container(content)
        .padding(layout.padding)
        .width(Fill)
        .height(Fill)
        .style(|_| look.window())
        .into()
}

fn line<'a>(content: Element<'a, Event>, height: f32, look: &Look) -> Element<'a, Event> {
    container(content)
        .height(height)
        .width(Fill)
        .align_y(Center)
        .padding([0.0, look.resolved.theme.layout.gap])
        .clip(true)
        .into()
}

fn detail<'a>(content: impl text::IntoFragment<'a>, look: &Look) -> iced::widget::Text<'a> {
    text(content)
        .size(look.resolved.theme.text.detail)
        .font(look.font)
        .wrapping(Wrapping::None)
}

fn query<'a>(launcher: &'a Launcher, look: &'a Look) -> Element<'a, Event> {
    let layout = &look.resolved.theme.layout;
    let input = text_input("Search files and apps", launcher.text())
        .id(INPUT)
        .on_input(Event::Typed)
        .size(look.resolved.theme.text.query)
        .font(look.font)
        .padding([layout.padding / 2.0, layout.gap])
        .style(|_, _| look.query());
    let settings = button(detail("Settings", look))
        .padding(layout.gap)
        .style(|_, status| look.link(status))
        .on_press(Event::OpenSettings);
    let field = Field::new(input, launcher.text(), Event::Pressed);
    let mut content = row![field].height(look.query_height()).align_y(Center);
    if launcher.text().is_empty() {
        content = content.push(settings);
    }
    content.into()
}

fn chips<'a>(launcher: &'a Launcher, look: &'a Look) -> Element<'a, Event> {
    let gap = look.resolved.theme.layout.gap;
    let chips = row(launcher
        .chips()
        .into_iter()
        .map(|chip| chip_view(chip, look)))
    .spacing(gap);
    let mut content = row![container(chips).width(Fill).clip(true)]
        .align_y(Center)
        .padding([0.0, gap]);
    let sorts = launcher.capabilities().sorts;
    if let Some(at) = sorts.iter().position(|sort| *sort == launcher.sort()) {
        let next = sorts[(at + 1) % sorts.len()];
        let label = format!("Sort: {}", sort_name(launcher.sort()));
        content = content.push(
            button(detail(label, look))
                .padding(0)
                .style(|_, status| look.link(status))
                .on_press(Event::SortBy(next)),
        );
    }
    content.into()
}

fn chip_view(chip: Chip, look: &Look) -> Element<'_, Event> {
    let is_active = chip.role == Role::Active;
    let label = if is_active {
        format!("{}  \u{d7}", chip.label)
    } else {
        chip.label
    };
    let gap = look.resolved.theme.layout.gap;
    button(container(detail(label, look)).center_y(Fill))
        .height(look.chip_height())
        .padding([0.0, gap])
        .style(move |_, status| look.chip(is_active, status))
        .on_press(Event::ChipClicked(chip.becomes))
        .into()
}

fn sort_name(sort: Sort) -> &'static str {
    match sort {
        Sort::Relevance => "best match",
        Sort::Name => "name",
        Sort::Size => "size",
        Sort::Modified => "date",
    }
}

fn results<'a>(launcher: &'a Launcher, icons: &'a IconStore, look: &'a Look) -> Element<'a, Event> {
    let now = Zoned::now();
    let rows = launcher.items().iter().enumerate().map(|(index, item)| {
        let is_selected = index == launcher.selected();
        result(item, index, is_selected, icons.get(item), &now, look)
    });
    let bar = scrollable::Scrollbar::new().width(4).scroller_width(4);
    scrollable(column(rows))
        .id(RESULTS)
        .direction(scrollable::Direction::Vertical(bar))
        .on_scroll(|viewport| Event::Scrolled(viewport.absolute_offset().y))
        .style(|theme, status| look.scrollbar(theme, status))
        .into()
}

fn result<'a>(
    item: &'a Item,
    index: usize,
    is_selected: bool,
    icon: Option<&image::Handle>,
    now: &Zoned,
    look: &'a Look,
) -> Element<'a, Event> {
    let theme = &look.resolved.theme;
    let gap = theme.layout.gap;
    let muted = look.color(look.palette().muted);
    let name = text(item.name())
        .size(theme.text.name)
        .font(look.font)
        .wrapping(Wrapping::None);
    let place = item.folder().unwrap_or_else(|| "App".to_owned());
    let room = (theme.layout.width * 0.68 / (theme.text.detail * 0.5)) as usize;
    let place = detail(shorten(&place, room), look).color(muted);
    let mut content = row![
        icon_view(item, icon, look),
        container(column![name, place]).width(Fill).clip(true),
    ]
    .spacing(gap)
    .align_y(Center)
    .height(Fill);
    if let Item::File(hit) = item {
        content = content.push(detail(facts(hit, now), look).color(muted));
    }
    button(content)
        .width(Fill)
        .height(theme.layout.row_height)
        .padding([0.0, gap])
        .style(move |_, status| look.row(is_selected, status))
        .on_press(Event::RowClicked(index))
        .into()
}

fn icon_view<'a>(item: &Item, icon: Option<&image::Handle>, look: &'a Look) -> Element<'a, Event> {
    let side = look.resolved.theme.layout.icon;
    if let Some(handle) = icon {
        return image(handle.clone())
            .width(side)
            .height(side)
            .opacity(look.strength)
            .into();
    }
    let letter = item.name().chars().next().unwrap_or(' ');
    let letter: String = letter.to_uppercase().collect();
    container(detail(letter, look))
        .center(side)
        .style(|_| look.icon_placeholder())
        .into()
}

fn facts(hit: &SearchHit, now: &Zoned) -> String {
    let date = hit
        .modified
        .and_then(|time| Timestamp::try_from(time).ok())
        .map(|time| date_text(&time.to_zoned(now.time_zone().clone()), now));
    let size = hit.size.filter(|_| !hit.is_dir).map(size_text);
    let known: Vec<String> = [size, date].into_iter().flatten().collect();
    known.join("   ")
}

fn date_text(time: &Zoned, now: &Zoned) -> String {
    if time.date() == now.date() {
        return time.strftime("%H:%M").to_string();
    }
    if now.date().yesterday().is_ok_and(|day| day == time.date()) {
        return "Yesterday".to_owned();
    }
    time.strftime("%Y-%m-%d").to_string()
}

fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 999.5 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let digits = usize::from(value < 9.95);
    format!("{value:.digits$} {}", UNITS[unit])
}

/// Drops the middle of a long path. The drive and the last folders say the most.
fn shorten(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars || max_chars < 8 {
        return path.to_owned();
    }
    let head = max_chars / 3;
    let tail = max_chars - head - 1;
    let start: String = path.chars().take(head).collect();
    let end: String = path.chars().skip(count - tail).collect();
    format!("{start}\u{2026}{end}")
}

fn footer<'a>(item: &Item, look: &'a Look) -> Element<'a, Event> {
    let gap = look.resolved.theme.layout.gap;
    let commands = item.commands().into_iter().map(|command| {
        let accent = look.color(look.palette().accent);
        let label = row![
            detail(command.label(), look),
            detail(command.shortcut(), look).color(accent),
        ];
        button(label.spacing(gap / 2.0))
            .padding(0)
            .style(|_, status| look.link(status))
            .on_press(Event::Run(command))
            .into()
    });
    row![row(commands).spacing(gap * 2.0), Space::new().width(Fill)].into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::TimeZone;

    fn utc(text: &str) -> Zoned {
        let time: Timestamp = text.parse().unwrap();
        time.to_zoned(TimeZone::UTC)
    }

    #[test]
    fn sizes_and_dates_are_short() {
        let cases = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (10_240, "10 KB"),
            (1_048_575, "1.0 MB"),
            (5 << 30, "5.0 GB"),
            (u64::MAX, "16384 PB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(size_text(bytes), expected);
        }
        let now = utc("2026-12-26T09:05:00Z");
        let date = |text| date_text(&utc(text), &now);
        assert_eq!(date("2026-12-26T08:01:00Z"), "08:01");
        assert_eq!(date("2026-12-25T08:01:00Z"), "Yesterday");
        assert_eq!(date("2024-02-29T08:01:00Z"), "2024-02-29");
    }

    #[test]
    fn long_paths_keep_both_ends() {
        assert_eq!(shorten(r"C:\short", 20), r"C:\short");
        let short = shorten(r"C:\Users\me\a very long folder name\会議\project", 24);
        assert_eq!(short.chars().count(), 24);
        assert!(short.starts_with(r"C:\User") && short.ends_with(r"会議\project"));
    }
}
