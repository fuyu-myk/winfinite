use crate::color::Color;
use crate::theme::{Colors, Surface, Theme};

/// WCAG AA for normal text.
const TEXT_CONTRAST: f32 = 4.5;
/// WCAG AA for icons and other non-text parts.
const PART_CONTRAST: f32 = 3.0;
const STEPS: u8 = 50;

/// Colours chosen by the user in the Windows contrast settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighContrast {
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
}

/// What the machine supports and what its user prefers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Environment {
    pub supports_acrylic: bool,
    pub supports_mica: bool,
    pub supports_transparency: bool,
    pub high_contrast: Option<HighContrast>,
    pub reduced_motion: bool,
    /// 1 is normal size.
    pub text_scale: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            supports_acrylic: true,
            supports_mica: true,
            supports_transparency: true,
            high_contrast: None,
            reduced_motion: false,
            text_scale: 1.0,
        }
    }
}

/// Final colours. `background` includes the window's opacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub border: Color,
    pub chip: Color,
    pub error: Color,
    pub is_dark: bool,
}

/// A theme adapted to one machine and user.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub theme: Theme,
    pub palette: Palette,
}

pub fn resolve(theme: &Theme, environment: &Environment) -> Resolved {
    let mut theme = theme.clone();
    if !is_supported(theme.surface, environment) {
        theme.surface = Surface::Flat;
    }
    let scale = environment.text_scale.clamp(1.0, 2.25);
    for size in [
        &mut theme.text.query,
        &mut theme.text.name,
        &mut theme.text.detail,
        &mut theme.layout.row_height,
    ] {
        *size *= scale;
    }
    if environment.reduced_motion {
        theme.motion.milliseconds = 0;
    }
    if let Some(chosen) = environment.high_contrast {
        theme.surface = Surface::Flat;
        theme.shape.border = theme.shape.border.max(1.0);
        return Resolved {
            theme,
            palette: high_contrast(chosen),
        };
    }
    if theme.surface == Surface::Flat {
        theme.opacity = 1.0;
    }
    let palette = readable(&theme.colors, theme.surface, theme.opacity);
    theme.opacity = palette.background.opacity();
    Resolved { theme, palette }
}

fn is_supported(surface: Surface, environment: &Environment) -> bool {
    match surface {
        Surface::Acrylic => environment.supports_acrylic,
        Surface::Mica => environment.supports_mica,
        Surface::Transparent => environment.supports_transparency,
        Surface::Flat => true,
    }
}

fn high_contrast(chosen: HighContrast) -> Palette {
    Palette {
        background: chosen.background,
        text: chosen.text,
        muted: chosen.muted,
        accent: chosen.accent,
        selection: chosen.accent.with_opacity(0.0),
        border: chosen.text,
        chip: chosen.background,
        error: chosen.text,
        is_dark: chosen.background.is_dark(),
    }
}

/// The darkest and brightest thing that can show through the window.
fn behind(surface: Surface, is_dark: bool) -> [Color; 2] {
    match (surface, is_dark) {
        (Surface::Transparent, _) => [Color::BLACK, Color::WHITE],
        // Windows darkens or brightens these materials itself.
        (Surface::Acrylic | Surface::Mica, true) => [Color::BLACK, Color::gray(0x70)],
        (Surface::Acrylic | Surface::Mica, false) => [Color::gray(0x90), Color::WHITE],
        (Surface::Flat, _) => [Color::BLACK, Color::BLACK],
    }
}

fn readable(colors: &Colors, surface: Surface, opacity: f32) -> Palette {
    let opaque = |color: Color| color.with_opacity(1.0);
    let solid = opaque(colors.background);
    let is_dark = solid.is_dark();
    let extreme = if is_dark { Color::WHITE } else { Color::BLACK };
    let text = adjust(opaque(colors.text), extreme, TEXT_CONTRAST, &[solid]);
    let grounds = |opacity: f32| {
        behind(surface, is_dark).map(|below| solid.with_opacity(opacity).over(below))
    };
    let opacity = steps(opacity, 1.0)
        .find(|&opacity| passes(text, TEXT_CONTRAST, &grounds(opacity)))
        .unwrap_or(1.0);
    let ground = grounds(opacity);
    let lifted = |tint: Color| {
        let selected = |amount: f32| tint.with_opacity(tint.opacity() * amount);
        steps(1.0, 0.0)
            .map(selected)
            .find(|tint| passes(text, TEXT_CONTRAST, &ground.map(|below| tint.over(below))))
            .unwrap_or(tint.with_opacity(0.0))
    };
    let selection = lifted(colors.selection);
    let chip = lifted(colors.chip);
    let everywhere = [
        ground[0],
        ground[1],
        selection.over(ground[0]),
        selection.over(ground[1]),
    ];
    Palette {
        background: solid.with_opacity(opacity),
        text,
        muted: adjust(opaque(colors.muted), text, TEXT_CONTRAST, &everywhere),
        accent: adjust(opaque(colors.accent), text, PART_CONTRAST, &everywhere),
        error: adjust(opaque(colors.error), text, TEXT_CONTRAST, &ground),
        selection,
        chip,
        border: colors.border,
        is_dark,
    }
}

fn passes(color: Color, contrast: f32, grounds: &[Color]) -> bool {
    grounds
        .iter()
        .all(|&ground| color.contrast(ground) >= contrast)
}

/// Moves a colour towards `target` only as far as needed.
fn adjust(color: Color, target: Color, contrast: f32, grounds: &[Color]) -> Color {
    steps(0.0, 1.0)
        .map(|amount| color.mix(target, amount))
        .find(|&candidate| passes(candidate, contrast, grounds))
        .unwrap_or(target)
}

fn steps(from: f32, to: f32) -> impl Iterator<Item = f32> {
    (0..=STEPS).map(move |step| from + (to - from) * f32::from(step) / f32::from(STEPS))
}
