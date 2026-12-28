//! Turns sound into bands. How loud the sound is makes no difference.

use super::{BANDS, Bands};
use std::f32::consts::TAU;
use std::time::Duration;

const LOWEST: f32 = 40.0;
const HIGHEST: f32 = 16_000.0;
/// High tones are weaker in nearly all music. This many decibels are added per octave.
const TILT: f32 = 2.0;
/// Quieter than this counts as silence, in decibels below the loudest possible sound.
const SILENCE: f32 = -80.0;
/// Above silence, the bands grow to their full height within this many decibels.
const FADE: f32 = 6.0;
/// How many decibels a band can be weaker than the strongest one before it is empty.
const RANGE: f32 = 40.0;
/// How fast the measure for "loud" follows the music, up and down.
const LOUDER: Duration = Duration::from_millis(50);
const QUIETER: Duration = Duration::from_millis(600);
/// How fast the bands themselves move.
const RISE: Duration = Duration::from_millis(30);
const FALL: Duration = Duration::from_millis(200);
/// Lower than one pixel.
const INVISIBLE: f32 = 0.005;
/// After this long, the next sound is measured anew.
const FORGET: Duration = Duration::from_secs(1);
/// No real sample is larger, not even in music that is far too loud.
const LARGEST_SAMPLE: f32 = 4.0;

pub const EMPTY: Bands = [0.0; BANDS];

type Complex = (f32, f32);

pub struct Analyzer {
    channels: usize,
    /// The newest samples. The oldest of them is at `oldest`.
    recent: Vec<f32>,
    oldest: usize,
    window: Vec<f32>,
    fourier: Fourier,
    scratch: Vec<Complex>,
    filters: Vec<Filter>,
    loudest: Option<f32>,
    silent_for: Duration,
    bands: Bands,
}

impl Analyzer {
    pub fn new(rate: u32, channels: usize) -> Analyzer {
        // Long enough to tell low tones apart, about a twelfth of a second.
        let size = (rate as usize / 12)
            .next_power_of_two()
            .clamp(1024, 1 << 14);
        Analyzer {
            channels: channels.max(1),
            recent: vec![0.0; size],
            oldest: 0,
            window: window(size),
            fourier: Fourier::new(size),
            scratch: vec![(0.0, 0.0); size],
            filters: (0..BANDS)
                .map(|band| Filter::new(band, rate as f32 / size as f32, size / 2))
                .collect(),
            loudest: None,
            silent_for: Duration::ZERO,
            bands: EMPTY,
        }
    }

    /// Takes the samples of all channels in turn.
    pub fn hear(&mut self, samples: &[f32]) {
        // Music in stereo leaves the other speakers of a surround system silent.
        let share = 1.0 / self.channels.min(2) as f32;
        for frame in samples.chunks_exact(self.channels) {
            let sum: f32 = frame.iter().map(|sample| valid(*sample)).sum();
            self.push(sum * share);
        }
    }

    pub fn hear_silence(&mut self, frames: usize) {
        for _ in 0..frames.min(self.recent.len()) {
            self.push(0.0);
        }
    }

    fn push(&mut self, sample: f32) {
        self.recent[self.oldest] = sample;
        self.oldest = (self.oldest + 1) % self.recent.len();
    }

    /// The bands after `passed` more time.
    pub fn look(&mut self, passed: Duration) -> Bands {
        let powers = self.powers();
        let level = decibels(powers.iter().sum());
        let strength = ((level - SILENCE) / FADE).clamp(0.0, 1.0);
        if strength == 0.0 {
            return self.rest(passed);
        }
        self.silent_for = Duration::ZERO;
        let octaves = (HIGHEST / LOWEST).log2() / BANDS as f32;
        let mut levels = EMPTY;
        for (band, (level, power)) in levels.iter_mut().zip(powers).enumerate() {
            *level = decibels(power) + TILT * octaves * band as f32;
        }
        let peak = levels.iter().copied().fold(f32::MIN, f32::max);
        let loudest = self.loudest.map_or(peak, |before| {
            approach(before, peak, passed, LOUDER, QUIETER)
        });
        self.loudest = Some(loudest);
        let targets =
            levels.map(|level| (1.0 + (level - loudest) / RANGE).clamp(0.0, 1.0) * strength);
        self.move_to(targets, passed)
    }

    /// The bands after `passed` time without any sound.
    pub fn rest(&mut self, passed: Duration) -> Bands {
        self.silent_for = self.silent_for.saturating_add(passed);
        if self.silent_for >= FORGET {
            self.loudest = None;
        }
        self.move_to(EMPTY, passed)
    }

    pub fn is_resting(&self) -> bool {
        self.bands == EMPTY
    }

    fn move_to(&mut self, targets: Bands, passed: Duration) -> Bands {
        for (band, target) in self.bands.iter_mut().zip(targets) {
            let next = approach(*band, target, passed, RISE, FALL);
            *band = if next < INVISIBLE { 0.0 } else { next };
        }
        self.bands
    }

    fn powers(&mut self) -> Bands {
        // Most of the time a computer is silent, and then there is nothing to calculate.
        if self.recent.iter().all(|sample| *sample == 0.0) {
            return EMPTY;
        }
        let (newer, older) = self.recent.split_at(self.oldest);
        let samples = older.iter().chain(newer);
        for ((slot, sample), weight) in self.scratch.iter_mut().zip(samples).zip(&self.window) {
            *slot = (sample * weight, 0.0);
        }
        self.fourier.run(&mut self.scratch);
        let mut powers = EMPTY;
        for (power, filter) in powers.iter_mut().zip(&self.filters) {
            *power = filter.power(&self.scratch);
        }
        powers
    }
}

fn valid(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-LARGEST_SAMPLE, LARGEST_SAMPLE)
    } else {
        0.0
    }
}

fn decibels(power: f32) -> f32 {
    10.0 * power.max(1e-20).log10()
}

/// Moves a part of the way, the same in many small steps as in one large step.
fn approach(from: f32, to: f32, passed: Duration, up: Duration, down: Duration) -> f32 {
    let time = if to > from { up } else { down };
    from + (to - from) * (1.0 - (-passed.as_secs_f32() / time.as_secs_f32()).exp())
}

/// Fades the samples in and out, so that the ends don't sound like a click. The powers of all
/// tones then add up to the mean square of the samples.
fn window(size: usize) -> Vec<f32> {
    let shape = |index: usize| 0.5 - 0.5 * (TAU * index as f32 / size as f32).cos();
    let squares: f32 = (0..size).map(|index| shape(index).powi(2)).sum();
    let scale = (2.0 / (size as f32 * squares)).sqrt();
    (0..size).map(|index| shape(index) * scale).collect()
}

/// How much each tone counts for one band.
struct Filter {
    first: usize,
    weights: Vec<f32>,
}

impl Filter {
    /// The tones are `step` hertz apart.
    fn new(band: usize, step: f32, tones: usize) -> Filter {
        let edge = |band: usize| {
            let share = band as f32 / BANDS as f32;
            LOWEST * (HIGHEST / LOWEST).powf(share) / step
        };
        let (low, high) = (edge(band), edge(band + 1));
        let first = (low.round() as usize).min(tones);
        let end = (high.round() as usize + 1).min(tones);
        let overlap = |tone: usize| {
            let middle = tone as f32;
            ((middle + 0.5).min(high) - (middle - 0.5).max(low)).max(0.0)
        };
        Filter {
            first,
            weights: (first..end).map(overlap).collect(),
        }
    }

    fn power(&self, tones: &[Complex]) -> f32 {
        self.weights
            .iter()
            .zip(&tones[self.first..])
            .map(|(weight, (real, imaginary))| weight * (real * real + imaginary * imaginary))
            .sum()
    }
}

/// The fast Fourier transform for one size, which is a power of two.
struct Fourier {
    turns: Vec<Complex>,
    bits: u32,
}

impl Fourier {
    fn new(size: usize) -> Fourier {
        let turn = |index: usize| {
            let angle = -std::f64::consts::TAU * index as f64 / size as f64;
            (angle.cos() as f32, angle.sin() as f32)
        };
        Fourier {
            turns: (0..size / 2).map(turn).collect(),
            bits: size.trailing_zeros(),
        }
    }

    fn run(&self, values: &mut [Complex]) {
        let size = values.len();
        for index in 0..size {
            let other = index.reverse_bits() >> (usize::BITS - self.bits);
            if index < other {
                values.swap(index, other);
            }
        }
        let mut half = 1;
        while half < size {
            let stride = size / (2 * half);
            for block in values.chunks_exact_mut(2 * half) {
                let (left, right) = block.split_at_mut(half);
                let turns = self.turns.iter().step_by(stride);
                for ((a, b), turn) in left.iter_mut().zip(right).zip(turns) {
                    let turned = (b.0 * turn.0 - b.1 * turn.1, b.0 * turn.1 + b.1 * turn.0);
                    (*a, *b) = (
                        (a.0 + turned.0, a.1 + turned.1),
                        (a.0 - turned.0, a.1 - turned.1),
                    );
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const RATE: u32 = 48_000;
    const STEP: Duration = Duration::from_millis(33);

    /// The same noise every time, between -1 and 1.
    fn noise(count: usize) -> impl Iterator<Item = f32> {
        let mut state = 0x2545_f491_u32;
        (0..count).map(move |_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 * 2.0 - 1.0
        })
    }

    fn tone(rate: u32, pitch: f32, seconds: f32) -> Vec<f32> {
        let count = (rate as f32 * seconds) as usize;
        let turn = std::f64::consts::TAU * f64::from(pitch) / f64::from(rate);
        (0..count)
            .map(|index| (turn * index as f64).sin() as f32)
            .collect()
    }

    /// Chords that change twice a second, with a beat of noise.
    fn music(seconds: usize) -> Vec<f32> {
        let half = RATE as usize / 2;
        let chords = [[55.0, 220.0, 277.2, 1318.5], [73.4, 293.7, 370.0, 2217.5]];
        noise(seconds * RATE as usize)
            .enumerate()
            .map(|(index, noise)| {
                let time = index as f32 / RATE as f32;
                let chord = chords[index / half % 2];
                let notes: f32 = chord.iter().map(|note| (TAU * note * time).sin()).sum();
                let beat = (-((index % half) as f32) / 2000.0).exp();
                notes * 0.15 + noise * beat * 0.3
            })
            .collect()
    }

    fn at(samples: &[f32], share: f32) -> Vec<f32> {
        samples.iter().map(|sample| sample * share).collect()
    }

    /// Looks 30 times a second at sound with 48,000 samples a second.
    fn listen(analyzer: &mut Analyzer, samples: &[f32]) -> Vec<Bands> {
        let count = RATE as usize * STEP.as_millis() as usize / 1000 * analyzer.channels;
        samples
            .chunks(count)
            .map(|samples| {
                analyzer.hear(samples);
                analyzer.look(STEP)
            })
            .collect()
    }

    fn difference(one: &Bands, other: &Bands) -> f32 {
        let differences = one
            .iter()
            .zip(other)
            .map(|(one, other)| (one - other).abs());
        differences.fold(0.0, f32::max)
    }

    fn strongest(bands: &Bands) -> usize {
        (0..BANDS)
            .max_by(|one, other| bands[*one].total_cmp(&bands[*other]))
            .unwrap()
    }

    #[test]
    fn the_transform_is_right() {
        let size = 64;
        let input: Vec<Complex> = noise(size).map(|value| (value, 0.0)).collect();
        let mut output = input.clone();
        Fourier::new(size).run(&mut output);
        for (tone, value) in output.iter().enumerate() {
            let mut expected = (0.0, 0.0);
            for (index, input) in input.iter().enumerate() {
                let angle = -TAU * (tone * index % size) as f32 / size as f32;
                expected.0 += input.0 * angle.cos();
                expected.1 += input.0 * angle.sin();
            }
            assert!((value.0 - expected.0).abs() < 1e-3);
            assert!((value.1 - expected.1).abs() < 1e-3);
        }
    }

    #[test]
    fn powers_are_true_decibels() {
        let mut analyzer = Analyzer::new(RATE, 1);
        analyzer.hear(&tone(RATE, 1000.0, 0.2));
        let level = decibels(analyzer.powers().iter().sum());
        assert!((level - -3.0).abs() < 0.2, "{level}");
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            for band in 0..BANDS {
                let share = (band as f32 + 0.5) / BANDS as f32;
                let pitch = LOWEST * (HIGHEST / LOWEST).powf(share);
                let mut analyzer = Analyzer::new(rate, 1);
                let bands = *listen(&mut analyzer, &tone(rate, pitch, 0.5))
                    .last()
                    .unwrap();
                assert_eq!(strongest(&bands), band, "{pitch} Hz at {rate}: {bands:?}");
                assert!(bands[band] > 0.95);
                let elsewhere = (0..BANDS).filter(|other| other.abs_diff(band) > 3);
                for other in elsewhere {
                    assert!(bands[other] < 0.1, "{pitch} Hz at {rate}: {bands:?}");
                }
            }
        }
    }

    #[test]
    fn the_volume_makes_no_difference() {
        let music = music(4);
        let loud = listen(&mut Analyzer::new(RATE, 1), &music);
        assert!(
            loud.iter()
                .skip(10)
                .all(|bands| bands[strongest(bands)] > 0.6)
        );
        for share in [0.5, 0.1, 0.01] {
            let quiet = listen(&mut Analyzer::new(RATE, 1), &at(&music, share));
            let most = loud.iter().zip(&quiet);
            let most = most.map(|(loud, quiet)| difference(loud, quiet));
            let most = most.fold(0.0, f32::max);
            println!("at {share}: at most {most} different");
            assert!(most < 0.03, "at {share}: {most}");
        }
    }

    #[test]
    fn the_picture_moves_with_the_music() {
        let bands = listen(&mut Analyzer::new(RATE, 1), &music(4));
        let high: Vec<f32> = bands.iter().skip(30).map(|bands| bands[17]).collect();
        let most = high.iter().copied().fold(0.0, f32::max);
        let least = high.iter().copied().fold(1.0, f32::min);
        assert!(most > 0.4 && least < most / 2.0, "{least} to {most}");
    }

    #[test]
    fn silence_and_faint_noise_stay_empty() {
        let mut analyzer = Analyzer::new(RATE, 2);
        analyzer.hear_silence(RATE as usize);
        assert_eq!(analyzer.look(STEP), EMPTY);
        // The mean square of this noise is a third, so this is just below 80 dB.
        let faint = at(&noise(RATE as usize).collect::<Vec<_>>(), 1.6e-4);
        for bands in listen(&mut Analyzer::new(RATE, 1), &faint) {
            assert_eq!(bands, EMPTY);
        }
        let audible = at(&noise(RATE as usize).collect::<Vec<_>>(), 1e-2);
        let bands = *listen(&mut Analyzer::new(RATE, 1), &audible)
            .last()
            .unwrap();
        assert!(bands[BANDS - 1] > 0.8, "{bands:?}");
    }

    #[test]
    fn a_quieter_song_is_soon_as_high_as_the_loud_one_before() {
        let music = music(6);
        let (before, after) = music.split_at(3 * RATE as usize);
        let mut analyzer = Analyzer::new(RATE, 1);
        listen(&mut analyzer, before);
        let changed = listen(&mut analyzer, &at(after, 0.01));
        let mut steady = Analyzer::new(RATE, 1);
        listen(&mut steady, before);
        let expected = listen(&mut steady, after);
        let two_seconds = Duration::from_secs(2).as_millis() / STEP.as_millis();
        for (changed, expected) in changed.iter().zip(&expected).skip(two_seconds as usize) {
            let difference = difference(changed, expected);
            assert!(difference < 0.08, "{difference}");
        }
    }

    #[test]
    fn broken_samples_do_no_harm() {
        let music = music(4);
        let mut broken = music.clone();
        let worst = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 1e30];
        for (index, sample) in broken.iter_mut().take(RATE as usize).enumerate() {
            if index % 7 == 0 {
                *sample = worst[index % worst.len()];
            }
        }
        let bands = listen(&mut Analyzer::new(RATE, 1), &broken);
        let is_valid = |level: &f32| (0.0..=1.0).contains(level);
        assert!(bands.iter().flatten().all(is_valid));
        let expected = listen(&mut Analyzer::new(RATE, 1), &music);
        let difference = difference(bands.last().unwrap(), expected.last().unwrap());
        assert!(difference < 0.05, "{difference}");
    }

    #[test]
    fn all_channels_count() {
        let tone = tone(RATE, 440.0, 0.5);
        let alone = *listen(&mut Analyzer::new(RATE, 1), &tone).last().unwrap();
        for (channels, playing) in [(2, 0), (2, 1), (6, 2), (8, 7)] {
            let mut samples = vec![0.0; tone.len() * channels];
            for (frame, sample) in samples.chunks_exact_mut(channels).zip(&tone) {
                frame[playing] = *sample;
            }
            let bands = listen(&mut Analyzer::new(RATE, channels), &samples);
            let difference = difference(&alone, bands.last().unwrap());
            assert!(difference < 0.01, "{channels} channels: {difference}");
        }
    }

    #[test]
    fn the_bands_rise_quickly_and_fall_slowly_to_nothing() {
        let mut analyzer = Analyzer::new(RATE, 1);
        assert!(analyzer.is_resting());
        let start = listen(&mut analyzer, &tone(RATE, 440.0, 0.2));
        let band = strongest(start.last().unwrap());
        assert!(start[2][band] > 0.8, "{start:?}");
        assert!(analyzer.rest(STEP)[band] > 0.7);
        let steps = (0..100)
            .take_while(|_| analyzer.rest(STEP) != EMPTY)
            .count();
        let time = STEP * steps as u32;
        assert!(time > Duration::from_millis(500) && time < Duration::from_millis(1500));
        assert!(analyzer.is_resting());
    }

    #[test]
    fn listening_costs_very_little() {
        let seconds = 20;
        let samples: Vec<f32> = music(seconds).iter().flat_map(|one| [*one, *one]).collect();
        let mut analyzer = Analyzer::new(RATE, 2);
        let started = Instant::now();
        listen(&mut analyzer, &samples);
        let share = started.elapsed().as_secs_f32() / seconds as f32;
        println!("{:.3} % of one processor core", share * 100.0);
        // Far above what it takes, because test machines can be busy.
        assert!(share < 0.05, "{share}");
    }
}
