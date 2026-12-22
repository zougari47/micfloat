//! Turns the mic level into bar heights. No drawing and no platform code here.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

pub const BARS: usize = 16;

/// Height of a bar in silence, as a fraction of the full height.
const REST: f32 = 0.12;
const ATTACK: f32 = 0.035;
const DECAY: f32 = 0.22;
/// Loudness mapped to an empty and to a full bar, in dBFS.
const QUIET_DB: f32 = -52.0;
const LOUD_DB: f32 = -16.0;

/// The latest mic loudness, written by the audio callback and read by the pill.
#[derive(Default)]
pub struct Level(AtomicU32);

impl Level {
    pub fn set_from(&self, samples: &[f32]) {
        self.0.store(loudness(samples).to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Loudness of a block of samples, from 0 (quiet) to 1 (loud speech).
fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    let db = 10.0 * power.max(1e-10).log10();
    ((db - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Motion {
    Rest,
    Voice,
    Pulse,
}

pub struct Bars {
    heights: [f32; BARS],
    time: f32,
}

impl Default for Bars {
    fn default() -> Self {
        Self {
            heights: [REST; BARS],
            time: 0.0,
        }
    }
}

impl Bars {
    /// Heights from 0 to 1, left to right.
    pub fn heights(&self) -> &[f32; BARS] {
        &self.heights
    }

    pub fn advance(&mut self, elapsed: Duration, motion: Motion, level: &Level) {
        let dt = elapsed.as_secs_f32().min(0.1);
        self.time += dt;
        let level = level.get();
        for (i, height) in self.heights.iter_mut().enumerate() {
            let target = match motion {
                Motion::Rest => REST,
                Motion::Voice => REST + (1.0 - REST) * level * variation(i, self.time),
                Motion::Pulse => {
                    let wave = (self.time * 5.0 - i as f32 * 0.4).sin() * 0.5 + 0.5;
                    REST + 0.28 * wave * wave
                }
            };
            let constant = if target > *height { ATTACK } else { DECAY };
            *height += (target - *height) * (1.0 - (-dt / constant).exp());
        }
    }
}

/// Makes neighbouring bars differ and move, with the middle ones tallest.
fn variation(bar: usize, time: f32) -> f32 {
    let i = bar as f32;
    let centre = (BARS - 1) as f32 / 2.0;
    let arch = 1.0 - 0.45 * ((i - centre) / centre).powi(2);
    let wobble = (time * (7.0 + (i * 2.4).sin() * 3.0) + i * 1.9).sin();
    arch * (0.7 + 0.3 * wobble)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(33);

    fn level(amplitude: f32) -> Level {
        let level = Level::default();
        level.set_from(&[amplitude; 160]);
        level
    }

    fn tallest(bars: &Bars) -> f32 {
        bars.heights().iter().copied().fold(0.0, f32::max)
    }

    #[test]
    fn silence_keeps_the_resting_height() {
        let mut bars = Bars::default();
        for _ in 0..30 {
            bars.advance(FRAME, Motion::Voice, &level(0.0));
        }
        assert!(bars.heights().iter().all(|h| (h - REST).abs() < 0.001));
    }

    #[test]
    fn rises_faster_than_it_falls() {
        let mut bars = Bars::default();
        for _ in 0..3 {
            bars.advance(FRAME, Motion::Voice, &level(0.3));
        }
        let peak = tallest(&bars);
        assert!(peak > 0.6, "peak {peak}");
        for _ in 0..3 {
            bars.advance(FRAME, Motion::Voice, &level(0.0));
        }
        assert!(tallest(&bars) > peak * 0.5);
        assert!(tallest(&bars) < peak);
    }

    #[test]
    fn heights_stay_in_range_and_vary() {
        let mut bars = Bars::default();
        for _ in 0..200 {
            bars.advance(FRAME, Motion::Voice, &level(1.0));
            assert!(bars.heights().iter().all(|h| (0.0..=1.0).contains(h)));
        }
        assert!(
            bars.heights()
                .windows(2)
                .any(|w| (w[0] - w[1]).abs() > 0.05)
        );
    }
}
