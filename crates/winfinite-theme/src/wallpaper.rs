use crate::color::Color;

/// Hues are collected in this many groups.
const GROUPS: usize = 24;
/// Below this, a colour looks gray.
const LEAST_SATURATION: f32 = 0.2;
/// A hue has to cover about this share of the picture to count.
const LEAST_SHARE: f32 = 0.02;

#[derive(Clone, Copy, Default)]
struct Group {
    weight: f32,
    sum: [f32; 3],
}

/// The colour that stands out most in a picture, given as RGBA pixels. A gray picture has none.
pub fn accent_of(pixels: &[u8]) -> Option<Color> {
    let (pixels, _) = pixels.as_chunks::<4>();
    let mut groups = [Group::default(); GROUPS];
    for [red, green, blue, _] in pixels {
        let channels = [*red, *green, *blue].map(|channel| f32::from(channel) / 255.0);
        let (hue, saturation, value) = hsv(channels);
        if saturation < LEAST_SATURATION {
            continue;
        }
        // Dark and pale pixels say little about the colour of a picture.
        let weight = saturation * value * value;
        let group = &mut groups[(hue * GROUPS as f32) as usize % GROUPS];
        group.weight += weight;
        for (sum, channel) in group.sum.iter_mut().zip(channels) {
            *sum += channel * weight;
        }
    }
    // A colour on the edge between two groups shouldn't lose against a weaker one.
    let around = |index: usize| {
        let side = |step: usize| groups[(index + step) % GROUPS].weight;
        groups[index].weight + (side(1) + side(GROUPS - 1)) / 2.0
    };
    let best = (0..GROUPS).max_by(|a, b| around(*a).total_cmp(&around(*b)))?;
    let best = groups[best];
    if best.weight <= pixels.len() as f32 * LEAST_SHARE * LEAST_SATURATION {
        return None;
    }
    let mean = best.sum.map(|sum| sum / best.weight);
    // Bright enough to glow on black.
    let brightest = mean.into_iter().fold(f32::MIN_POSITIVE, f32::max);
    let [red, green, blue] = mean.map(|channel| (channel / brightest * 242.0).round() as u8);
    Some(Color {
        red,
        green,
        blue,
        alpha: 255,
    })
}

/// Hue, saturation and value, all from 0 to 1.
fn hsv([red, green, blue]: [f32; 3]) -> (f32, f32, f32) {
    let value = red.max(green).max(blue);
    let range = value - red.min(green).min(blue);
    if range <= 0.0 {
        return (0.0, 0.0, value);
    }
    let sixth = if value == red {
        (green - blue) / range
    } else if value == green {
        (blue - red) / range + 2.0
    } else {
        (red - green) / range + 4.0
    };
    ((sixth / 6.0).rem_euclid(1.0), range / value, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(parts: &[([u8; 3], usize)]) -> Vec<u8> {
        let pixels = parts.iter().flat_map(|(color, count)| {
            std::iter::repeat_n([color[0], color[1], color[2], 255], *count)
        });
        pixels.flatten().collect()
    }

    #[test]
    fn the_colour_that_stands_out_wins() {
        let purple = picture(&[
            ([20, 20, 30], 700),
            ([110, 40, 200], 250),
            ([200, 90, 80], 50),
        ]);
        let accent = accent_of(&purple).unwrap();
        assert!(
            accent.blue > accent.red && accent.red > accent.green,
            "{accent}"
        );
        assert_eq!(accent.blue, 242);
        assert!(accent.contrast(Color::BLACK) > 3.0);
    }

    #[test]
    fn red_isnt_split_where_the_hues_wrap_around() {
        let red = picture(&[
            ([200, 20, 30], 300),
            ([200, 30, 20], 300),
            ([20, 160, 40], 400),
        ]);
        let accent = accent_of(&red).unwrap();
        assert!(accent.red > accent.green, "{accent}");
    }

    #[test]
    fn gray_pictures_have_no_colour() {
        for pixels in [
            Vec::new(),
            picture(&[([128, 128, 128], 1000)]),
            picture(&[([240, 236, 232], 1000)]),
            picture(&[([90, 90, 90], 999), ([255, 0, 0], 1)]),
        ] {
            assert_eq!(accent_of(&pixels), None);
        }
    }
}
