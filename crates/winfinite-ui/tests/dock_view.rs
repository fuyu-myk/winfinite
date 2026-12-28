use iced::{Point, Size, Theme, mouse};
use iced_test::simulator::Simulator;
use std::collections::BTreeMap;
use std::path::Path;
use winfinite_platform::icons::Icon;
use winfinite_platform::power::Battery;
use winfinite_platform::programs::{Program, Window};
use winfinite_platform::window::Handle;
use winfinite_theme::{Color, Environment, HighContrast, Library, resolve};
use winfinite_ui::dock::colors::Colors;
use winfinite_ui::dock::icons::{Icons, Loaded, Sides, picture};
use winfinite_ui::dock::layout::{Layout, Sizes, Slot, Texts, Touch, slots, window_depth};
use winfinite_ui::dock::options::{Align, Edge, Growth, Mark, Options, Part};
use winfinite_ui::dock::programs::{Button, Pin, buttons};
use winfinite_ui::view::dock::{Event, Scene, Wakes};

const NAMES: [&str; 8] = [
    "Files", "Browser", "Mail", "Music", "Photos", "Notes", "Terminal", "Games",
];
const COLORS: [[u8; 3]; 8] = [
    [234, 179, 8],
    [59, 130, 246],
    [13, 148, 136],
    [249, 115, 80],
    [168, 85, 247],
    [100, 116, 139],
    [30, 41, 59],
    [34, 197, 94],
];

/// A square with round corners and a light spot in the middle.
fn icon(color: [u8; 3]) -> Icon {
    const SIDE: i32 = 128;
    const ROUND: i32 = 26;
    let pixel = |x: i32, y: i32| {
        let outside = |at: i32| (ROUND - at).max(at - (SIDE - 1 - ROUND)).max(0);
        let distance = (outside(x).pow(2) + outside(y).pow(2)).isqrt();
        let is_spot = (x - 64).pow(2) + (y - 64).pow(2) < 900;
        let [red, green, blue] = if is_spot { [255; 3] } else { color };
        [red, green, blue, if distance > ROUND { 0 } else { 255 }]
    };
    let all = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y)));
    Icon {
        width: SIDE as u32,
        height: SIDE as u32,
        pixels: all.flat_map(|(x, y)| pixel(x, y)).collect(),
    }
}

struct Stage {
    options: Options,
    environment: Environment,
    buttons: Vec<Button>,
    texts: Texts,
    hovered: Option<&'static str>,
    dragged: Option<(usize, Point)>,
    length: f32,
    shown: f32,
}

impl Stage {
    fn new(options: Options) -> Stage {
        let pins = NAMES.map(|name| {
            let program = Program {
                id: Some(name.to_owned()),
                path: String::new(),
            };
            Pin::new(name.to_owned(), program)
        });
        let open = [0, 1, 2, 3, 6].map(|index| Window {
            handle: Handle(index),
            program: pins[index as usize].program(),
        });
        Stage {
            buttons: buttons(&pins, &open, &BTreeMap::new()),
            options,
            environment: Environment::default(),
            texts: Texts {
                time: "18:24".to_owned(),
                date: "07-12-2026".to_owned(),
                battery: Some(Battery {
                    percent: 84,
                    is_charging: false,
                }),
            },
            hovered: None,
            dragged: None,
            length: 960.0,
            shown: 1.0,
        }
    }

    fn layout(&self) -> Layout {
        let depth = window_depth(&self.options);
        let window = if self.options.edge == Edge::Bottom {
            Size::new(self.length, depth)
        } else {
            Size::new(depth, self.length)
        };
        let slots = slots(
            &self.options,
            self.buttons.len(),
            self.texts.battery.is_some(),
        );
        let sizes = Sizes::fitting(&self.options, window, 1.0, &slots, &self.texts);
        let rest = Layout::new(sizes, &slots, &self.texts, None, 1.0);
        let touch = self.hovered.map(|name| Touch {
            point: self.spot(&rest, name),
            strength: 1.0,
        });
        Layout::new(sizes, &slots, &self.texts, touch, self.shown)
    }

    fn spot(&self, layout: &Layout, name: &str) -> Point {
        let spot = layout.spots.iter().find(|spot| match spot.slot {
            Slot::Program(index) => self.buttons[index].name == name,
            _ => false,
        });
        spot.unwrap().icon.center()
    }

    fn icons(&self, side: u32) -> Icons {
        let sides = Sides {
            rest: side,
            grown: (side as f32 * self.options.growth.factor()) as u32,
        };
        let mut icons = Icons::default();
        icons.request(&self.buttons, sides, |_| {}).unwrap();
        for (button, color) in self.buttons.iter().zip(COLORS) {
            icons.loaded(Loaded {
                key: button.key(),
                sides,
                picture: Some(picture(&icon(color), sides)),
                name: None,
            });
        }
        icons
    }

    /// Draws the dock and returns what the mouse caused.
    fn show(&self, name: &str, inputs: &[iced::Event], mouse: Option<Point>) -> Vec<Event> {
        let theme = Library::new("missing").load("midnight").unwrap();
        let palette = resolve(&theme, &self.environment).palette;
        let layout = self.layout();
        let window = layout.sizes.window;
        let icons = self.icons(layout.sizes.icon as u32);
        let accent = Color {
            red: 45,
            green: 226,
            blue: 230,
            alpha: 255,
        };
        let is_contrast = self.environment.high_contrast.is_some();
        let hovered = self
            .hovered
            .and_then(|name| layout.hit(self.spot(&layout, name)));
        let scene = Scene {
            buttons: &self.buttons,
            texts: &self.texts,
            icons: &icons,
            options: &self.options,
            colors: Colors::new(&self.options, &palette, Some(accent), is_contrast),
            front: Some(Handle(1)),
            badges: vec![0, 0, 3, 0, 0, 120],
            hovered,
            dragged: self.dragged,
            has_label: self.options.has_labels,
            wakes: Wakes::ForSlots,
            font: iced::Font::DEFAULT,
            scale: 1.0,
            layout,
        };
        let mut ui = Simulator::with_size(iced::Settings::default(), window, scene);
        let wallpaper = iced::theme::Palette {
            background: iced::Color::from_rgb8(66, 40, 96),
            ..iced::theme::Palette::DARK
        };
        let picture = ui.snapshot(&Theme::custom("Wallpaper", wallpaper)).unwrap();
        if let Some(folder) = std::env::var_os("WINFINITE_SNAPSHOTS") {
            let path = Path::new(&folder).join(format!("dock {name}"));
            assert!(picture.matches_image(path).unwrap());
        }
        if let Some(mouse) = mouse {
            ui.point_at(mouse);
        }
        ui.simulate(inputs.iter().cloned());
        ui.into_messages().collect()
    }
}

fn moved(x: f32, y: f32) -> iced::Event {
    let position = Point::new(x, y);
    iced::Event::Mouse(mouse::Event::CursorMoved { position })
}

/// Names of pictures, how they look and what is under the mouse.
fn styles() -> [(&'static str, Options, Option<&'static str>); 7] {
    let usual = Options::default;
    let mut calm = Options {
        color: Some(Color::gray(0xf2)),
        mark: Mark::Line,
        has_border: false,
        radius: 0,
        is_floating: false,
        align: Align::Start,
        ..usual()
    };
    calm.show(Part::Battery, false);
    let grown = Options {
        growth: Growth::Lot,
        icon: 48,
        ..usual()
    };
    let left = Options {
        edge: Edge::Left,
        ..usual()
    };
    let right = Options {
        edge: Edge::Right,
        growth: Growth::Little,
        is_floating: false,
        ..usual()
    };
    let large = Options {
        icon: 72,
        ..usual()
    };
    [
        ("usual", usual(), None),
        ("label", usual(), Some("Mail")),
        ("grown", grown, Some("Music")),
        ("left", left, Some("Mail")),
        ("right", right, Some("Notes")),
        ("attached and light", calm, Some("Photos")),
        ("large", large, None),
    ]
}

/// Set `WINFINITE_SNAPSHOTS` to a folder to get pictures of the dock.
#[test]
fn every_style_is_drawn() {
    for (name, options, hovered) in styles() {
        let mut stage = Stage::new(options);
        stage.hovered = hovered;
        if name == "large" {
            stage.length = 1500.0;
        }
        assert_eq!(stage.show(name, &[], None), []);
    }
    let mut stage = Stage::new(Options::default());
    stage.environment.high_contrast = Some(HighContrast {
        background: Color::BLACK,
        text: Color::WHITE,
        muted: Color::WHITE,
        accent: Color::WHITE,
    });
    stage.show("contrast", &[], None);
    let mut stage = Stage::new(Options::default());
    stage.dragged = Some((3, Point::new(500.0, 70.0)));
    stage.show("dragged", &[], None);
}

#[test]
fn it_is_drawn_on_its_way_out() {
    for edge in Edge::CHOICES {
        for step in 0..=20 {
            let mut stage = Stage::new(Options {
                edge: *edge,
                ..Options::default()
            });
            stage.shown = step as f32 / 20.0;
            stage.show(&format!("sliding {edge} {step}"), &[], None);
        }
    }
}

#[test]
fn only_what_matters_wakes_the_app() {
    let stage = Stage::new(Options::default());
    let layout = stage.layout();
    let mail = stage.spot(&layout, "Mail");
    let empty = Point::new(5.0, 5.0);
    // Nothing is under the mouse before and after.
    let moves = [moved(3.0, 5.0), moved(5.0, 5.0)];
    assert_eq!(stage.show("", &moves, Some(empty)), []);
    let inputs = [
        moved(mail.x, mail.y),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Middle)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
        iced::Event::Mouse(mouse::Event::CursorLeft),
    ];
    let expected = [
        Event::Moved(mail),
        Event::Pressed(mail),
        Event::Released(mail),
        Event::Middle(mail),
        Event::Menu(mail),
        Event::Left,
    ];
    assert_eq!(stage.show("", &inputs, Some(mail)), expected);
}
