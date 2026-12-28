use super::options::Options;
use winfinite_theme::{Color, Palette};

/// Everything the dock is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub bar: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    /// Start, and the program in front.
    pub accent: Color,
    /// The square behind the program in front.
    pub selection: Color,
    /// The square behind what is under the mouse.
    pub hover: Color,
    pub badge: Color,
    pub badge_text: Color,
    pub label: Color,
}

impl Colors {
    /// `accent` comes from the wallpaper. High contrast keeps the user's own colours.
    pub fn new(
        options: &Options,
        palette: &Palette,
        accent: Option<Color>,
        is_high_contrast: bool,
    ) -> Colors {
        const FAINTEST: f32 = 2.0;
        if is_high_contrast {
            return Colors::of_contrast(palette);
        }
        let background = options.color.unwrap_or(palette.background);
        let solid = background.with_opacity(1.0);
        let (text, muted) = if solid.is_dark() {
            (Color::WHITE, Color::gray(0xa8))
        } else {
            (Color::gray(0x14), Color::gray(0x58))
        };
        let accent = accent.unwrap_or(palette.accent).with_opacity(1.0);
        Colors {
            bar: background.with_opacity(f32::from(options.opacity) / 100.0),
            border: text.with_opacity(0.1),
            text,
            muted,
            accent: if accent.contrast(solid) < FAINTEST {
                text
            } else {
                accent
            },
            selection: text.with_opacity(0.14),
            hover: text.with_opacity(0.08),
            badge: Color {
                red: 0xe5,
                green: 0x39,
                blue: 0x46,
                alpha: 255,
            },
            badge_text: Color::WHITE,
            label: solid.with_opacity(0.96),
        }
    }

    fn of_contrast(palette: &Palette) -> Colors {
        let background = palette.background.with_opacity(1.0);
        Colors {
            bar: background,
            border: palette.text,
            text: palette.text,
            muted: palette.muted,
            accent: palette.accent,
            selection: palette.accent.with_opacity(0.45),
            hover: palette.accent.with_opacity(0.25),
            badge: palette.accent,
            badge_text: background,
            label: background,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winfinite_theme::{Environment, Library, resolve};

    fn palette() -> Palette {
        let theme = Library::new("missing").load("midnight").unwrap();
        resolve(&theme, &Environment::default()).palette
    }

    #[test]
    fn text_can_be_read_on_every_background() {
        for color in [Color::BLACK, Color::WHITE, Color::gray(0x90)] {
            let options = Options {
                color: Some(color),
                ..Options::default()
            };
            let colors = Colors::new(&options, &palette(), Some(color), false);
            assert!(colors.text.contrast(color) > 4.5, "{color:?}");
            assert!(colors.accent.contrast(color) > 2.0, "{color:?}");
        }
    }

    #[test]
    fn the_theme_and_the_wallpaper_give_the_colours() {
        let options = Options::default();
        let pink = Color {
            red: 240,
            green: 150,
            blue: 200,
            alpha: 255,
        };
        let colors = Colors::new(&options, &palette(), Some(pink), false);
        assert_eq!(colors.bar, palette().background.with_opacity(0.9));
        assert_eq!(colors.accent, pink);
        let usual = Colors::new(&options, &palette(), None, false);
        assert_eq!(usual.accent, palette().accent.with_opacity(1.0));
        let contrast = Colors::new(&options, &palette(), Some(pink), true);
        assert_eq!(contrast.bar.alpha, 255);
        assert_eq!(contrast.accent, palette().accent);
    }
}
