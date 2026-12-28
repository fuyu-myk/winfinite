//! The pictures and names of programs, loaded on a thread of their own.

use super::programs::{Button, key};
use iced::widget::image::Handle;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{io, thread};
use winfinite_platform::apps::icon_path;
use winfinite_platform::icons::{self, Icon};
use winfinite_platform::programs::{Program, name_of};

/// The sides in pixels: at rest, and as large as the icon gets under the mouse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sides {
    pub rest: u32,
    pub grown: u32,
}

/// One program's icon in both sizes. They are the same if icons don't grow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub rest: Handle,
    pub grown: Handle,
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub key: String,
    pub sides: Sides,
    pub picture: Option<Picture>,
    pub name: Option<String>,
}

struct Wanted {
    key: String,
    program: Program,
    link: Option<PathBuf>,
}

#[derive(Default)]
pub struct Icons {
    sides: Sides,
    pictures: BTreeMap<String, Picture>,
    pub names: BTreeMap<String, String>,
    /// Asked for since the size last changed, whether they were found or not.
    asked: BTreeSet<String>,
}

impl Icons {
    pub fn get(&self, key: &str) -> Option<&Picture> {
        self.pictures.get(key)
    }

    /// Loads what is missing and forgets what is no longer shown.
    pub fn request(
        &mut self,
        buttons: &[Button],
        sides: Sides,
        loaded: impl Fn(Loaded) + Send + 'static,
    ) -> io::Result<()> {
        if sides != self.sides {
            // The old pictures stay until the new ones are there.
            self.sides = sides;
            self.asked.clear();
        }
        let shown: BTreeSet<String> = buttons.iter().map(Button::key).collect();
        self.pictures.retain(|key, _| shown.contains(key));
        self.names.retain(|key, _| shown.contains(key));
        self.asked.retain(|key| shown.contains(key));
        let wanted: Vec<Wanted> = buttons
            .iter()
            .filter(|button| self.asked.insert(button.key()))
            .map(|button| Wanted {
                key: button.key(),
                program: button.program.clone(),
                link: button.link.clone(),
            })
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        thread::Builder::new()
            .name("dock icons".to_owned())
            .spawn(move || {
                for wanted in wanted {
                    loaded(load(wanted, sides));
                }
            })
            .map(drop)
    }

    pub fn loaded(&mut self, loaded: Loaded) {
        if loaded.sides != self.sides || !self.asked.contains(&loaded.key) {
            return;
        }
        if let Some(name) = loaded.name {
            self.names.insert(loaded.key.clone(), name);
        }
        if let Some(picture) = loaded.picture {
            self.pictures.insert(loaded.key, picture);
        }
    }
}

fn load(wanted: Wanted, sides: Sides) -> Loaded {
    let Wanted { key, program, link } = wanted;
    let app = program.id.as_deref().map(icon_path);
    let file = Path::new(&program.path).to_owned();
    let paths = link.into_iter().chain(app).chain([file]);
    let largest = sides.rest.max(sides.grown);
    let icon = paths
        .filter(|path| !path.as_os_str().is_empty())
        .find_map(|path| icons::load(&path, largest));
    Loaded {
        name: name_of(&program),
        picture: icon.map(|icon| picture(&icon, sides)),
        key,
        sides,
    }
}

/// Fits an icon to both sizes, which keeps it sharp.
pub fn picture(icon: &Icon, sides: Sides) -> Picture {
    let handle = |side: u32| {
        let icon = shrink(icon, side);
        Handle::from_rgba(icon.width, icon.height, icon.pixels)
    };
    let rest = handle(sides.rest);
    let grown = if sides.grown == sides.rest {
        rest.clone()
    } else {
        handle(sides.grown)
    };
    Picture { rest, grown }
}

/// Makes an icon smaller. Every new pixel is the average of those that it covers.
fn shrink(icon: &Icon, side: u32) -> Icon {
    let is_whole = icon.pixels.len() == icon.width as usize * icon.height as usize * 4;
    if !is_whole || side == 0 || side >= icon.width.max(icon.height) {
        return icon.clone();
    }
    let scale = icon.width.max(icon.height) as f32 / side as f32;
    let part = |length: u32| ((length as f32 / scale).round() as u32).max(1);
    let (width, height) = (part(icon.width), part(icon.height));
    let columns = covers(icon.width, width);
    let rows = covers(icon.height, height);
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in &rows {
        for column in &columns {
            pixels.extend(average(icon, row, column));
        }
    }
    Icon {
        width,
        height,
        pixels,
    }
}

/// Which old pixels every new one covers, and how much of each.
fn covers(old: u32, new: u32) -> Vec<Vec<(usize, f32)>> {
    let step = old as f32 / new as f32;
    let cover = |index: u32| {
        let (start, end) = (index as f32 * step, (index + 1) as f32 * step);
        let last = (end.ceil() as u32).min(old);
        (start as u32..last)
            .map(|pixel| {
                let from = start.max(pixel as f32);
                let to = end.min(pixel as f32 + 1.0);
                (pixel as usize, (to - from).max(0.0))
            })
            .collect()
    };
    (0..new).map(cover).collect()
}

/// Transparent pixels don't count for the colour.
fn average(icon: &Icon, rows: &[(usize, f32)], columns: &[(usize, f32)]) -> [u8; 4] {
    let mut colors = [0.0_f32; 3];
    let (mut opacity, mut area) = (0.0_f32, 0.0_f32);
    for (row, height) in rows {
        for (column, width) in columns {
            let start = (row * icon.width as usize + column) * 4;
            let share = height * width;
            let alpha = f32::from(icon.pixels[start + 3]) * share;
            for (color, value) in colors.iter_mut().zip(&icon.pixels[start..start + 3]) {
                *color += f32::from(*value) * alpha;
            }
            opacity += alpha;
            area += share;
        }
    }
    let channel = |value: f32, whole: f32| {
        if whole > 0.0 {
            (value / whole).round() as u8
        } else {
            0
        }
    };
    let [red, green, blue] = colors.map(|color| channel(color, opacity));
    [red, green, blue, channel(opacity, area)]
}

/// The name of a button, once Windows told it.
pub fn name<'a>(names: &'a BTreeMap<String, String>, program: &Program) -> Option<&'a str> {
    names.get(&key(program)).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn icon(width: u32, height: u32, pixels: Vec<u8>) -> Icon {
        Icon {
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn small_icons_are_averages_and_ignore_what_is_transparent() {
        let checked = icon(
            2,
            2,
            [
                [255, 0, 0, 255],
                [0, 0, 0, 0],
                [0, 0, 0, 0],
                [255, 0, 0, 255],
            ]
            .concat(),
        );
        assert_eq!(shrink(&checked, 1).pixels, [255, 0, 0, 128]);
        assert_eq!(shrink(&checked, 2), checked);
        assert_eq!(shrink(&checked, 0), checked);
        let plain = icon(48, 48, [9, 90, 200, 255].repeat(48 * 48));
        let small = shrink(&plain, 30);
        assert_eq!((small.width, small.height), (30, 30));
        assert!(
            small
                .pixels
                .chunks(4)
                .all(|pixel| pixel == [9, 90, 200, 255])
        );
        let wide = shrink(&icon(40, 20, vec![7; 40 * 20 * 4]), 10);
        assert_eq!((wide.width, wide.height), (10, 5));
        let broken = icon(9, 9, vec![1]);
        assert_eq!(shrink(&broken, 4), broken);
    }

    #[test]
    fn icons_are_asked_for_once_per_size() {
        let button = Button {
            program: Program {
                id: None,
                path: "/missing/program".to_owned(),
            },
            name: String::new(),
            link: None,
            is_pinned: true,
            windows: Vec::new(),
        };
        let mut icons = Icons::default();
        let (sender, answers) = channel();
        let request = |icons: &mut Icons, rest| {
            let sender = sender.clone();
            let sides = Sides { rest, grown: rest };
            let send = move |loaded| sender.send(loaded).unwrap_or_default();
            let buttons = std::slice::from_ref(&button);
            icons.request(buttons, sides, send).unwrap();
        };
        request(&mut icons, 30);
        request(&mut icons, 30);
        let mut first = answers.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(answers.recv_timeout(Duration::from_millis(100)).is_err());
        request(&mut icons, 60);
        answers.recv_timeout(Duration::from_secs(30)).unwrap();
        // An answer for the old size comes too late.
        first.name = Some("Old".to_owned());
        icons.loaded(first.clone());
        assert!(icons.names.is_empty());
        first.sides = Sides {
            rest: 60,
            grown: 60,
        };
        icons.loaded(first);
        assert_eq!(name(&icons.names, &button.program), Some("Old"));
        icons.request(&[], Sides::default(), |_| {}).unwrap();
        assert!(icons.names.is_empty());
    }
}
