//! Turns a theme into sizes, colours and widget styles.

use iced::widget::{button, container, scrollable, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, border};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use winfinite_theme::{Palette, Resolved, Surface};

/// Space that one line of text needs, relative to its size.
const LINE: f32 = 1.4;

/// A theme that is ready for drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub resolved: Resolved,
    pub font: Font,
    /// 1 when fully visible, less while fading in.
    pub strength: f32,
}

impl Look {
    pub fn new(resolved: Resolved) -> Look {
        Look {
            font: font(&resolved.theme.text.font),
            resolved,
            strength: 1.0,
        }
    }

    /// The same theme on the black of the island. High contrast keeps the user's own colours.
    #[must_use]
    pub fn on_island(&self, accent: Option<winfinite_theme::Color>) -> Look {
        let mut look = self.clone();
        look.resolved.theme.surface = Surface::Transparent;
        if self.is_high_contrast() {
            return look;
        }
        let white = |opacity: f32| winfinite_theme::Color::WHITE.with_opacity(opacity);
        look.resolved.theme.shape.border = 0.0;
        look.resolved.palette = Palette {
            background: winfinite_theme::Color::gray(0x0b).with_opacity(0.97),
            text: white(1.0),
            muted: winfinite_theme::Color::gray(0xa8),
            accent: accent.unwrap_or(if self.palette().is_dark {
                self.palette().accent
            } else {
                white(1.0)
            }),
            selection: white(0.14),
            border: white(0.0),
            chip: white(0.1),
            error: winfinite_theme::Color::gray(0xf0),
            is_dark: true,
        };
        look
    }

    /// For content on a background that is already painted.
    #[must_use]
    pub fn without_background(mut self) -> Look {
        self.resolved.palette.background = self.palette().background.with_opacity(0.0);
        self.resolved.theme.shape.border = 0.0;
        self
    }

    pub fn palette(&self) -> &Palette {
        &self.resolved.palette
    }

    pub fn color(&self, color: winfinite_theme::Color) -> Color {
        Color::from_rgba8(
            color.red,
            color.green,
            color.blue,
            color.opacity() * self.strength,
        )
    }

    /// Windows rounds the corners of these materials itself.
    fn radius(&self) -> f32 {
        match self.resolved.theme.surface {
            Surface::Acrylic | Surface::Mica if cfg!(windows) => 0.0,
            _ => self.resolved.theme.shape.radius,
        }
    }

    pub fn is_high_contrast(&self) -> bool {
        self.palette().selection.opacity() == 0.0
    }

    /// Plain widgets on the settings page follow the theme's main colours.
    pub fn widget_theme(&self) -> Theme {
        let palette = self.palette();
        let solid = |color: winfinite_theme::Color| self.color(color.with_opacity(1.0));
        Theme::custom(
            "WinFinite",
            iced::theme::Palette {
                background: solid(palette.background),
                text: solid(palette.text),
                primary: solid(palette.accent),
                success: solid(palette.accent),
                warning: solid(palette.error),
                danger: solid(palette.error),
            },
        )
    }

    pub fn query_height(&self) -> f32 {
        line(self.resolved.theme.text.query) + self.resolved.theme.layout.padding
    }

    pub fn chip_height(&self) -> f32 {
        line(self.resolved.theme.text.detail) + self.resolved.theme.layout.gap
    }

    pub fn note_height(&self) -> f32 {
        line(self.resolved.theme.text.detail) + self.resolved.theme.layout.gap
    }

    pub fn window(&self) -> container::Style {
        let palette = self.palette();
        container::Style {
            text_color: Some(self.color(palette.text)),
            background: Some(Background::Color(self.color(palette.background))),
            border: Border {
                color: self.color(palette.border),
                width: self.resolved.theme.shape.border,
                radius: border::radius(self.radius()),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }

    pub fn query(&self) -> text_input::Style {
        let palette = self.palette();
        text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            icon: self.color(palette.muted),
            placeholder: self.color(palette.muted),
            value: self.color(palette.text),
            selection: self.color(palette.accent.with_opacity(0.35)),
        }
    }

    pub fn row(&self, is_selected: bool, status: button::Status) -> button::Style {
        let palette = self.palette();
        let background = match (is_selected, status) {
            (true, _) => Some(palette.selection),
            (false, button::Status::Hovered | button::Status::Pressed) => Some(palette.chip),
            (false, _) => None,
        };
        let outline = if is_selected && self.is_high_contrast() {
            2.0
        } else {
            0.0
        };
        button::Style {
            background: background.map(|color| Background::Color(self.color(color))),
            text_color: self.color(palette.text),
            border: Border {
                color: self.color(palette.accent),
                width: outline,
                radius: border::radius(self.resolved.theme.shape.row_radius),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }

    pub fn chip(&self, is_active: bool, status: button::Status) -> button::Style {
        let palette = self.palette();
        let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let text = if is_active || is_hovered {
            palette.text
        } else {
            palette.muted
        };
        let outline = if is_active || self.is_high_contrast() {
            palette.accent
        } else {
            palette.chip
        };
        button::Style {
            background: Some(Background::Color(self.color(palette.chip))),
            text_color: self.color(text),
            border: Border {
                color: self.color(outline),
                width: 1.0,
                radius: border::radius(self.resolved.theme.shape.chip_radius),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }

    /// An ordinary button on the settings page.
    pub fn control(&self, status: button::Status) -> button::Style {
        let mut style = self.chip(false, status);
        style.text_color = self.color(self.palette().text);
        style.border.radius = border::radius(self.resolved.theme.shape.row_radius.min(8.0));
        if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            style.border.color = self.color(self.palette().accent);
        }
        style
    }

    /// Text that can be clicked.
    pub fn link(&self, status: button::Status) -> button::Style {
        let palette = self.palette();
        let text = match status {
            button::Status::Hovered | button::Status::Pressed => palette.text,
            _ => palette.muted,
        };
        button::Style {
            background: None,
            text_color: self.color(text),
            ..button::Style::default()
        }
    }

    pub fn icon_placeholder(&self) -> container::Style {
        let palette = self.palette();
        container::Style {
            text_color: Some(self.color(palette.muted)),
            background: Some(Background::Color(self.color(palette.chip))),
            border: border::rounded(self.resolved.theme.shape.row_radius / 2.0),
            ..container::Style::default()
        }
    }

    pub fn scrollbar(&self, theme: &Theme, status: scrollable::Status) -> scrollable::Style {
        let mut style = scrollable::default(theme, status);
        let scroller = self.color(self.palette().muted.with_opacity(0.5));
        style.vertical_rail.background = None;
        style.vertical_rail.scroller.background = Background::Color(scroller);
        style
    }
}

pub fn line(size: f32) -> f32 {
    (size * LINE).round()
}

/// Font names have to live as long as the program, so each one is only kept once.
fn font(name: &str) -> Font {
    static NAMES: Mutex<BTreeMap<String, &'static str>> = Mutex::new(BTreeMap::new());
    if name.is_empty() {
        return Font::DEFAULT;
    }
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = names
        .entry(name.to_owned())
        .or_insert_with(|| Box::leak(name.to_owned().into_boxed_str()));
    Font::with_name(kept)
}
