//! Cuts long recordings into pieces the model can handle.
//!
//! Moonshine starts repeating itself on audio of about a minute, so nothing
//! longer than `MAX_SECONDS` may reach it.

use std::ops::RangeInclusive;

const MAX_SECONDS: usize = 30;
/// How far before the limit a pause may be used as the cutting point.
const SEARCH_SECONDS: usize = 10;
/// A pause is judged over `PAUSE_BLOCKS` blocks of 20 ms.
const BLOCKS_PER_SECOND: usize = 50;
const PAUSE_BLOCKS: usize = 10;

/// Splits `samples` into pieces of at most 30 seconds, cutting in the middle
/// of the quietest moment in the last 10 seconds before each limit. Every
/// sample ends up in exactly one piece.
pub fn split(samples: &[f32], sample_rate: usize) -> Vec<&[f32]> {
    let max = MAX_SECONDS * sample_rate;
    let search = SEARCH_SECONDS * sample_rate;
    let mut pieces = Vec::new();
    let mut rest = samples;
    while rest.len() > max {
        let cut = quietest_point(rest, max - search..=max, sample_rate);
        let (piece, tail) = rest.split_at(cut);
        pieces.push(piece);
        rest = tail;
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

fn quietest_point(samples: &[f32], range: RangeInclusive<usize>, sample_rate: usize) -> usize {
    let block = (sample_rate / BLOCKS_PER_SECOND).max(1);
    let start = *range.start();
    let energies: Vec<f32> = samples[range]
        .chunks_exact(block)
        .map(|block| block.iter().map(|s| s * s).sum())
        .collect();
    let (quietest, _) = energies
        .windows(PAUSE_BLOCKS)
        .map(|pause| pause.iter().sum::<f32>())
        .enumerate()
        // On a tie, the later point gives the longer piece.
        .fold((0, f32::INFINITY), |best, (i, energy)| {
            if energy <= best.1 { (i, energy) } else { best }
        });
    start + (quietest + PAUSE_BLOCKS / 2) * block
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 16_000;

    /// Noise-like audio with pauses at the given moments, in seconds.
    fn speech(seconds: f32, pauses: &[(f32, f32)]) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| {
                let time = i as f32 / RATE as f32;
                let quiet = pauses.iter().any(|(from, to)| (*from..*to).contains(&time));
                let amplitude = if quiet { 0.001 } else { 0.3 };
                amplitude * (i as f32 * 0.7).sin()
            })
            .collect()
    }

    fn seconds(piece: &[f32]) -> f32 {
        piece.len() as f32 / RATE as f32
    }

    #[test]
    fn short_audio_is_left_whole() {
        assert!(split(&[], RATE).is_empty());
        let audio = speech(30.0, &[(10.0, 11.0)]);
        assert_eq!(split(&audio, RATE), [&audio[..]]);
    }

    #[test]
    fn cuts_in_the_middle_of_the_pause() {
        let audio = speech(40.0, &[(24.0, 24.6)]);
        let pieces = split(&audio, RATE);
        assert_eq!(pieces.len(), 2);
        let cut = seconds(pieces[0]);
        assert!((24.05..24.55).contains(&cut), "cut at {cut}");
    }

    #[test]
    fn ignores_pauses_far_from_the_limit() {
        let audio = speech(35.0, &[(5.0, 8.0), (27.0, 27.4)]);
        let cut = seconds(split(&audio, RATE)[0]);
        assert!((27.0..27.4).contains(&cut), "cut at {cut}");
    }

    #[test]
    fn keeps_every_sample_and_respects_the_limit() {
        for audio in [
            speech(300.0, &[(25.0, 25.3), (50.0, 51.0), (111.0, 111.2)]),
            vec![0.0; 100 * RATE],
            speech(30.001, &[]),
        ] {
            let pieces = split(&audio, RATE);
            assert_eq!(pieces.concat(), audio);
            assert!(pieces.iter().all(|piece| seconds(piece) <= 30.0));
            assert!(pieces.len() > 1);
        }
    }

    #[test]
    fn works_at_other_sample_rates() {
        let audio = vec![0.1; 44_100 * 65];
        let pieces = split(&audio, 44_100);
        assert_eq!(pieces.concat(), audio);
        assert!(pieces.iter().all(|piece| piece.len() <= 44_100 * 30));
    }
}
