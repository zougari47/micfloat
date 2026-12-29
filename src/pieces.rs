//! Cuts a recording into pieces of speech while it is being made.
//!
//! The model needs whole phrases for good words and punctuation, so pieces are
//! long and end at clear pauses. It also starts repeating itself on audio of
//! about a minute, so no piece is longer than `LONGEST` seconds, or than the
//! model takes at once if that is less.

use std::ops::RangeInclusive;

use crate::audio::MODEL_RATE;

const fn seconds(seconds: f32) -> usize {
    (seconds * MODEL_RATE as f32) as usize
}

/// The seconds of the longest piece.
pub const LONGEST: f32 = 30.0;
/// No limit is lower than this many seconds: a piece without clear pauses
/// needs room before its limit, in which the quietest point is searched.
pub const SHORTEST_LIMIT: f32 = 15.0;
/// A piece ends at a pause only once it is this long.
const ENOUGH: usize = seconds(8.0);
/// What is kept before speech. The detector notices speech a little late, and
/// soft first syllables later still.
const LEAD: usize = seconds(0.8);
/// What is kept after speech, on top of the time the detector takes to notice
/// the end of it.
const TAIL: usize = seconds(0.3);

/// Pauses are searched for words that the detector missed, over moments of
/// 100 ms. A moment stands out if it is this many times louder than the
/// background noise in the pause (RMS). Steady noise is not.
const ABOVE_NOISE: f32 = 2.0;
/// Whatever the noise is, nothing below this stands out (about -48 dBFS).
const SILENCE: f32 = 0.004;
const MOMENT: usize = seconds(0.1);

/// How far before the limit a piece without clear pauses may be cut.
const SEARCH: usize = seconds(10.0);
/// The quietest point is judged over `QUIET_BLOCKS` blocks of 20 ms.
const BLOCK: usize = seconds(0.02);
const QUIET_BLOCKS: usize = 10;

pub struct Cutter {
    /// The next piece so far, up to the last speech.
    piece: Vec<f32>,
    /// Everything since then.
    pause: Vec<f32>,
    /// The samples of the longest piece.
    longest: usize,
}

impl Default for Cutter {
    fn default() -> Self {
        Self::new(LONGEST)
    }
}

impl Cutter {
    /// No piece gets longer than `longest` seconds.
    pub fn new(longest: f32) -> Self {
        Self {
            piece: Vec::new(),
            pause: Vec::new(),
            longest: seconds(longest.clamp(SHORTEST_LIMIT, LONGEST)),
        }
    }

    /// Takes the next samples. Returns the pieces that are complete.
    pub fn hear(&mut self, samples: &[f32], speech: bool) -> Vec<Vec<f32>> {
        if speech {
            self.end_pause();
            self.piece.extend_from_slice(samples);
            return self.cut_to_limit();
        }
        self.pause.extend_from_slice(samples);
        if self.piece.len() < ENOUGH || self.pause.len() < TAIL + LEAD {
            return Vec::new();
        }
        self.piece.extend(self.pause.drain(..TAIL));
        vec![std::mem::take(&mut self.piece)]
    }

    /// Returns what is left.
    pub fn finish(mut self) -> Vec<Vec<f32>> {
        if self.piece.is_empty() && !loud_moments(&self.pause).contains(&true) {
            return Vec::new();
        }
        self.end_pause();
        let mut pieces = self.cut_to_limit();
        pieces.push(self.piece);
        pieces
    }

    /// Adds the pause to the piece, without the parts that are far from any
    /// speech and in which nothing stands out.
    fn end_pause(&mut self) {
        let pause = std::mem::take(&mut self.pause);
        let tail = if self.piece.is_empty() { 0 } else { TAIL };
        let loud = loud_moments(&pause);
        for (i, moment) in pause.chunks(MOMENT).enumerate() {
            let start = i * MOMENT;
            let near_speech = start < tail || start + MOMENT + LEAD > pause.len();
            let from = i.saturating_sub(TAIL / MOMENT);
            let to = (i + LEAD / MOMENT + 1).min(loud.len());
            if near_speech || loud[from..to].contains(&true) {
                self.piece.extend_from_slice(moment);
            }
        }
    }

    /// Cuts off pieces at quiet points until the rest is short enough.
    fn cut_to_limit(&mut self) -> Vec<Vec<f32>> {
        let limit = self.longest - TAIL;
        let mut pieces = Vec::new();
        while self.piece.len() > limit {
            let cut = quietest_point(&self.piece, limit - SEARCH..=limit);
            let rest = self.piece.split_off(cut);
            pieces.push(std::mem::replace(&mut self.piece, rest));
        }
        pieces
    }
}

/// Which moments of a pause stand out from its background noise.
fn loud_moments(pause: &[f32]) -> Vec<bool> {
    let loudness: Vec<f32> = pause
        .chunks(MOMENT)
        .map(|moment| (moment.iter().map(|s| s * s).sum::<f32>() / moment.len() as f32).sqrt())
        .collect();
    let mut sorted = loudness.clone();
    sorted.sort_by(f32::total_cmp);
    let noise = sorted.get(sorted.len() / 10).copied().unwrap_or_default();
    let threshold = (noise * ABOVE_NOISE).max(SILENCE);
    loudness
        .iter()
        .map(|loudness| *loudness > threshold)
        .collect()
}

fn quietest_point(samples: &[f32], range: RangeInclusive<usize>) -> usize {
    let start = *range.start();
    let energies: Vec<f32> = samples[start..*range.end()]
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .map(|block| block.iter().map(|s| s * s).sum())
        .collect();
    let (quietest, _) = energies
        .windows(QUIET_BLOCKS)
        .map(|pause| pause.iter().sum::<f32>())
        .enumerate()
        // On a tie, the later point gives the longer piece.
        .fold((0, f32::INFINITY), |best, (i, energy)| {
            if energy <= best.1 { (i, energy) } else { best }
        });
    start + (quietest + QUIET_BLOCKS / 2) * BLOCK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn length(piece: &[f32]) -> f32 {
        piece.len() as f32 / MODEL_RATE as f32
    }

    /// Feeds parts of (seconds, amplitude), and speech is what is louder than
    /// `speech`.
    fn cut(speech: f32, parts: &[(f32, f32)]) -> Vec<Vec<f32>> {
        cut_with(Cutter::default(), speech, parts)
    }

    fn cut_with(mut cutter: Cutter, speech: f32, parts: &[(f32, f32)]) -> Vec<Vec<f32>> {
        let samples: Vec<f32> = parts
            .iter()
            .flat_map(|(length, amplitude)| vec![*amplitude; seconds(*length)])
            .collect();
        let mut pieces: Vec<_> = samples
            .chunks(512)
            .flat_map(|window| cutter.hear(window, window[0] > speech))
            .collect();
        pieces.extend(cutter.finish());
        pieces
    }

    fn assert_lengths(pieces: &[Vec<f32>], expected: &[f32]) {
        let lengths: Vec<f32> = pieces.iter().map(|piece| length(piece)).collect();
        let near = |(a, b): (&f32, &f32)| (a - b).abs() < 0.15;
        assert!(
            lengths.len() == expected.len() && lengths.iter().zip(expected).all(near),
            "{lengths:?} instead of {expected:?}"
        );
    }

    #[test]
    fn keeps_speech_with_margins() {
        for noise in [0.0, 0.01, 0.05] {
            let long = cut(0.1, &[(5.0, noise), (3.0, 0.5), (5.0, noise)]);
            assert_lengths(&long, &[0.8 + 3.0 + 0.3 + 0.8]);
            let short = cut(0.1, &[(0.2, noise), (3.0, 0.5), (0.1, noise)]);
            assert_lengths(&short, &[3.3]);
            assert!(cut(0.1, &[(20.0, noise)]).is_empty());
        }
        assert!(cut(0.1, &[]).is_empty());
    }

    #[test]
    fn cuts_at_a_clear_pause_after_enough_speech() {
        let pieces = cut(0.1, &[(10.0, 0.5), (3.0, 0.0), (4.0, 0.4)]);
        assert_lengths(&pieces, &[10.3, 4.8]);
        assert!(!pieces[0].contains(&0.4) && !pieces[1].contains(&0.5));
        let pieces = cut(0.1, &[(10.0, 0.5), (0.9, 0.0), (4.0, 0.5)]);
        assert_lengths(&pieces, &[14.9]);
    }

    #[test]
    fn short_phrases_stay_together_without_the_long_pause() {
        let phrases = [(2.0, 0.5), (6.0, 0.0), (2.0, 0.5), (0.5, 0.0), (2.0, 0.5)];
        assert_lengths(&cut(0.1, &phrases), &[7.6]);
    }

    #[test]
    fn keeps_words_that_the_detector_missed() {
        let missed = [(9.0, 0.01), (1.0, 0.05), (9.0, 0.01)];
        assert_lengths(&cut(0.1, &missed), &[0.8 + 1.0 + 0.3 + 0.8]);
        let between = [&[(3.0, 0.5)], &missed[..], &[(3.0, 0.5)]].concat();
        let pieces = cut(0.1, &between);
        assert_lengths(&pieces, &[3.0 + 0.3 + 0.8 + 1.0 + 0.3 + 0.8 + 3.0]);
    }

    #[test]
    fn speech_without_clear_pauses_is_cut_where_it_is_quietest() {
        // The detector finds everything or, in the second case, nothing.
        for speech in [0.1, 1.0] {
            let pieces = cut(
                speech,
                &[(24.0, 0.5), (0.6, 0.2), (99.4, 0.5), (20.0, 0.01)],
            );
            let first = length(&pieces[0]);
            assert!((24.05..24.55).contains(&first), "cut at {first}");
            assert!(pieces.iter().all(|piece| piece.len() <= seconds(LONGEST)));
            let kept: usize = pieces.iter().map(Vec::len).sum();
            assert!((124.0..125.5).contains(&(kept as f32 / MODEL_RATE as f32)));
        }
    }

    #[test]
    fn a_model_that_takes_less_at_once_gets_shorter_pieces() {
        let speech = [(24.0, 0.5), (0.6, 0.2), (99.4, 0.5), (20.0, 0.01)];
        for longest in [28.0, 20.0] {
            let pieces = cut_with(Cutter::new(longest), 0.1, &speech);
            assert!(pieces.iter().all(|piece| length(piece) <= longest));
            // Nothing is lost: there are more pieces instead.
            let kept: usize = pieces.iter().map(Vec::len).sum();
            assert!((124.0..125.5).contains(&(kept as f32 / MODEL_RATE as f32)));
            assert!(pieces.len() as f32 >= 124.0 / longest);
        }
        // The pause at 24 seconds is still where the first piece ends.
        let first = length(&cut_with(Cutter::new(28.0), 0.1, &speech)[0]);
        assert!((24.05..24.55).contains(&first), "cut at {first}");
        // A limit that leaves no room to search for a quiet point is raised.
        let pieces = cut_with(Cutter::new(1.0), 0.1, &speech);
        assert!(pieces.iter().all(|piece| length(piece) <= SHORTEST_LIMIT));
        assert!(length(&pieces[0]) > SHORTEST_LIMIT - 10.5);
    }
}
