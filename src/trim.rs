//! Finds the part of a recording that has speech in it.
//!
//! Moonshine sometimes ends at once, without a word, when speech comes after a
//! second or more of quiet background noise. So most of the quiet at both ends
//! is cut off before the model hears it.

use std::ops::Range;

/// Loudness is judged over blocks of 20 ms.
const BLOCKS_PER_SECOND: usize = 50;
/// Speech has to last this many blocks. Shorter is a click.
const SPEECH_BLOCKS: usize = 3;
/// The share of blocks that is taken to be background noise. Even fluent
/// speech has this much of it between the words.
const NOISE_SHARE: f32 = 0.1;

/// What counts as quiet enough to cut off.
#[derive(Clone, Copy)]
pub struct Cut {
    /// Speech is this many times louder than the background noise.
    above_noise: f32,
    /// Whatever the noise is, nothing louder than this fraction of the loudest
    /// block is cut off.
    below_loudest: f32,
}

impl Cut {
    /// Cutting off a soft syllable is worse than keeping some noise.
    pub const CAREFUL: Self = Self {
        above_noise: 2.0,
        below_loudest: 0.25,
    };
    /// For when the noise is nearly as loud as the speech.
    pub const BOLD: Self = Self {
        above_noise: 3.0,
        below_loudest: 0.5,
    };
}

/// Where speech seems to start and end. Covers everything when it is unclear.
pub fn speech(samples: &[f32], sample_rate: usize, cut: Cut) -> Range<usize> {
    let block = (sample_rate / BLOCKS_PER_SECOND).max(1);
    let loudness: Vec<f32> = samples
        .chunks(block)
        .map(|block| (block.iter().map(|s| s * s).sum::<f32>() / block.len() as f32).sqrt())
        .collect();
    let mut sorted = loudness.clone();
    sorted.sort_by(f32::total_cmp);
    let (Some(noise), Some(loudest)) = (
        sorted.get((sorted.len() as f32 * NOISE_SHARE) as usize),
        sorted.last(),
    ) else {
        return 0..samples.len();
    };
    let threshold = (noise * cut.above_noise).min(loudest * cut.below_loudest);

    let is_speech = |blocks: &[f32]| blocks.iter().all(|loudness| *loudness > threshold);
    let mut runs = loudness.windows(SPEECH_BLOCKS);
    let Some(first) = runs.position(is_speech) else {
        return 0..samples.len();
    };
    // There is at least the run that was just found.
    let last = runs.rposition(is_speech).map_or(first, |i| first + 1 + i);
    first * block..((last + SPEECH_BLOCKS) * block).min(samples.len())
}

/// Widens `speech` by `lead` seconds before and `tail` seconds after it, as far
/// as there is audio.
pub fn with_margins<'a>(
    samples: &'a [f32],
    sample_rate: usize,
    speech: &Range<usize>,
    lead: f32,
    tail: f32,
) -> &'a [f32] {
    let count = |seconds: f32| (seconds * sample_rate as f32) as usize;
    let start = speech.start.saturating_sub(count(lead));
    let end = (speech.end + count(tail)).min(samples.len());
    &samples[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 16_000;

    /// Parts of (seconds, amplitude), with some variation like real audio.
    fn audio(parts: &[(f32, f32)]) -> Vec<f32> {
        let mut noise = 1u32;
        parts
            .iter()
            .flat_map(|(seconds, amplitude)| {
                std::iter::repeat_n(*amplitude, (seconds * RATE as f32) as usize)
            })
            .map(|amplitude| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                amplitude * (noise as f32 / u32::MAX as f32 * 2.0 - 1.0)
            })
            .collect()
    }

    fn seconds(samples: &[f32]) -> (f32, f32) {
        let speech = speech(samples, RATE, Cut::CAREFUL);
        (
            speech.start as f32 / RATE as f32,
            speech.end as f32 / RATE as f32,
        )
    }

    fn assert_near(found: (f32, f32), expected: (f32, f32)) {
        assert!(
            (found.0 - expected.0).abs() < 0.05 && (found.1 - expected.1).abs() < 0.05,
            "{found:?} instead of {expected:?}"
        );
    }

    #[test]
    fn finds_speech_at_any_noise_level() {
        for noise in [0.0, 0.001, 0.01, 0.05] {
            let samples = audio(&[(3.0, noise), (4.0, 0.4), (2.0, noise)]);
            assert_near(seconds(&samples), (3.0, 7.0));
        }
    }

    #[test]
    fn keeps_soft_syllables_at_the_ends() {
        let samples = audio(&[
            (2.0, 0.01),
            (0.2, 0.03),
            (3.0, 0.5),
            (0.2, 0.03),
            (2.0, 0.01),
        ]);
        assert_near(seconds(&samples), (2.0, 5.4));
    }

    #[test]
    fn ignores_clicks_but_not_short_words() {
        let samples = audio(&[
            (1.0, 0.01),
            (0.02, 0.5),
            (1.0, 0.01),
            (0.2, 0.5),
            (1.0, 0.01),
        ]);
        assert_near(seconds(&samples), (2.02, 2.22));
    }

    #[test]
    fn leaves_everything_when_nothing_stands_out() {
        for samples in [audio(&[(3.0, 0.1)]), vec![0.0; RATE], vec![0.1; 5], vec![]] {
            assert_eq!(speech(&samples, RATE, Cut::CAREFUL), 0..samples.len());
        }
    }

    #[test]
    fn margins_stop_at_the_ends() {
        let samples = audio(&[(4.0, 0.1)]);
        let inner = 2 * RATE..3 * RATE;
        assert_eq!(
            with_margins(&samples, RATE, &inner, 0.5, 0.25).len(),
            RATE * 7 / 4
        );
        let all = 0..samples.len();
        assert_eq!(
            with_margins(&samples, RATE, &all, 0.5, 0.5).len(),
            samples.len()
        );
    }
}
