//! Texts that have to fit into a given width.

use crate::look::Look;
use iced::advanced::text::{Paragraph as _, Renderer as TextRenderer};
use iced::alignment::Vertical;
use iced::widget::text::{self, Wrapping};
use iced::{Font, Size};

pub(super) fn measure(content: &str, size: f32, font: Font) -> f32 {
    type Paragraph = <iced::Renderer as TextRenderer>::Paragraph;
    let text = iced::advanced::Text {
        content,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Default,
        align_y: Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: Wrapping::None,
    };
    Paragraph::with_text(text).min_width().ceil() + 1.0
}

/// Drops the end of a small text that is too wide.
pub(super) fn shorten(content: &str, width: f32, look: &Look) -> String {
    shorten_as(content, width, look.resolved.theme.text.detail, look.font)
}

pub(super) fn shorten_as(content: &str, width: f32, size: f32, font: Font) -> String {
    let count = content.chars().count();
    // No letter is wider than it is high.
    if count as f32 * size <= width {
        return content.to_owned();
    }
    // Measuring a very long text takes long, and only its beginning can be shown.
    let most = (width / size * 8.0) as usize + 1;
    let start: String = content.chars().take(most).collect();
    let whole = measure(&start, size, font);
    if whole <= width && count <= most {
        return start;
    }
    let mut kept = (count.min(most) as f32 * width / whole) as usize + 1;
    loop {
        let start: String = content.chars().take(kept).collect();
        let short = format!("{}\u{2026}", start.trim_end());
        if kept <= 1 || measure(&short, size, font) <= width {
            return short;
        }
        kept -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_end_with_an_ellipsis_and_fit() {
        let fit = |text: &str| shorten_as(text, 80.0, 12.0, Font::DEFAULT);
        assert_eq!(fit("Plan.pdf"), "Plan.pdf");
        for long in [
            "A very long name for a file.xyz".to_owned(),
            "w".repeat(100_000),
        ] {
            let short = fit(&long);
            assert!(short.ends_with('\u{2026}') && short.len() < 40, "{short}");
            assert!(measure(&short, 12.0, Font::DEFAULT) <= 80.0);
        }
    }
}
