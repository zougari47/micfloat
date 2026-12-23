//! Turns the mic level into bar heights. No drawing and no platform code here.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

pub const BARS: usize = 16;

/// Height of a bar in silence, as a fraction of the full height.
const REST: f32 = 0.12;
const ATTACK: f32 = 0.035;
const DECAY: f32 = 0.22;
/// Loudness of a full bar, in dBFS.
const LOUD_DB: f32 = -18.0;
/// Bars stay still below this, however quiet the room is.
const QUIET_DB: f32 = -50.0;
/// How far above the room noise a sound must be to move the bars.
const ABOVE_ROOM_DB: f32 = 10.0;
/// The least distance between a still and a full bar, for noisy rooms.
const MIN_RANGE_DB: f32 = 12.0;
/// What a mic that delivers only zeros measures.
const NO_SOUND_DB: f32 = -100.0;

/// The latest mic loudness in dBFS, written by the audio callback and read by
/// the pill.
pub struct Level(AtomicU32);

impl Default for Level {
    fn default() -> Self {
        Self(AtomicU32::new(NO_SOUND_DB.to_bits()))
    }
}

impl Level {
    pub fn set_from(&self, samples: &[f32]) {
        self.0.store(loudness(samples).to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Loudness of a block of samples in dBFS.
fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return NO_SOUND_DB;
    }
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (10.0 * power.log10()).max(NO_SOUND_DB)
}

/// Learns how loud the room is without anyone speaking.
#[derive(Default)]
struct Room(Option<f32>);

impl Room {
    /// The first sound may already be speech, so it counts as room noise only
    /// up to here.
    const LOUDEST_START_DB: f32 = -38.0;
    /// Speech pauses often enough to undo this rise.
    const RISE_DB_PER_SECOND: f32 = 3.0;
    const FALL_SECONDS: f32 = 0.1;

    /// Returns how loud a voice is, from 0 (only the room) to 1 (loud speech).
    fn voice(&mut self, db: f32, dt: f32) -> f32 {
        // Zeros are a mic that is starting or muted, not a quiet room.
        if db <= NO_SOUND_DB {
            return 0.0;
        }
        let room = self.0.get_or_insert(db.min(Self::LOUDEST_START_DB));
        if db < *room {
            *room += (db - *room) * (1.0 - (-dt / Self::FALL_SECONDS).exp());
        } else {
            *room = (*room + Self::RISE_DB_PER_SECOND * dt).min(db);
        }
        let still = (*room + ABOVE_ROOM_DB).max(QUIET_DB);
        let full = LOUD_DB.max(still + MIN_RANGE_DB);
        ((db - still) / (full - still)).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Motion {
    Rest,
    Voice,
    Pulse,
    /// A made-up voice, for showing the pill in the Settings.
    Demo,
}

pub struct Bars {
    heights: [f32; BARS],
    time: f32,
    room: Room,
}

impl Default for Bars {
    fn default() -> Self {
        Self {
            heights: [REST; BARS],
            time: 0.0,
            room: Room::default(),
        }
    }
}

impl Bars {
    /// Heights from 0 to 1, left to right.
    pub fn heights(&self) -> &[f32; BARS] {
        &self.heights
    }

    /// The seconds that the bars have moved for, for shapes that travel.
    pub fn time(&self) -> f32 {
        self.time
    }

    /// How far the bars are above their height in silence, from 0 to 1, at a
    /// place between the first bar (0) and the last (1). Evened out between
    /// neighbours, for a shape that is one line and not many bars.
    pub fn swing_at(&self, along: f32) -> f32 {
        let even = |bar: usize| {
            let before = self.heights[bar.saturating_sub(1)];
            let after = self.heights[(bar + 1).min(BARS - 1)];
            (before + 2.0 * self.heights[bar] + after) / 4.0
        };
        let place = along.clamp(0.0, 1.0) * (BARS - 1) as f32;
        let left = (place as usize).min(BARS - 2);
        let height = even(left) + (even(left + 1) - even(left)) * (place - left as f32);
        ((height - REST) / (1.0 - REST)).clamp(0.0, 1.0)
    }

    pub fn advance(&mut self, elapsed: Duration, motion: Motion, level: &Level) {
        let dt = elapsed.as_secs_f32().min(0.1);
        self.time += dt;
        let voice = match motion {
            Motion::Voice => self.room.voice(level.get(), dt),
            Motion::Demo => demo_voice(self.time),
            Motion::Rest | Motion::Pulse => 0.0,
        };
        for (i, height) in self.heights.iter_mut().enumerate() {
            let target = match motion {
                Motion::Rest => REST,
                Motion::Voice | Motion::Demo => {
                    REST + (1.0 - REST) * voice * variation(i, self.time)
                }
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

/// How loud the made-up voice is, from 0 to 1: calm talk that swells and
/// fades every few seconds and never quite stops.
fn demo_voice(time: f32) -> f32 {
    let phrase = (time * 0.8).sin() * 0.5 + 0.5;
    let syllable = (time * 2.9).sin() * 0.5 + 0.5;
    0.12 + 0.6 * phrase * (0.45 + 0.55 * syllable)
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

    /// The tallest bar after each frame, for noise at the given amplitudes.
    fn play(bars: &mut Bars, amplitudes: impl Iterator<Item = f32>) -> Vec<f32> {
        amplitudes
            .enumerate()
            .map(|(i, amplitude)| {
                // Blocks of steady noise differ by a few dB.
                let uneven = [1.0, 0.75, 1.25, 0.85, 1.15][i % 5];
                bars.advance(FRAME, Motion::Voice, &level(amplitude * uneven));
                tallest(bars)
            })
            .collect()
    }

    #[test]
    fn room_noise_does_not_move_the_bars() {
        for noise in [0.0005, 0.002, 0.005, 0.01] {
            let mut bars = Bars::default();
            // Mics often start with a moment of zeros.
            play(&mut bars, std::iter::repeat_n(0.0, 10));
            let heights = play(&mut bars, std::iter::repeat_n(noise, 300));
            assert!(
                heights.iter().all(|h| (h - REST).abs() < 0.001),
                "noise {noise}"
            );
        }
    }

    #[test]
    fn a_noisy_fan_is_learned() {
        let mut bars = Bars::default();
        let heights = play(&mut bars, std::iter::repeat_n(0.05, 300));
        assert!((heights[299] - REST).abs() < 0.001);
    }

    #[test]
    fn speech_moves_the_bars_from_the_first_word_to_the_last() {
        let mut bars = Bars::default();
        // Words of 0.8 s with short gaps, over room noise, for 30 s.
        let speech = (0..900).map(|i| if i % 30 < 24 { 0.1 } else { 0.004 });
        let heights = play(&mut bars, speech);
        for word in heights.chunks(30) {
            assert!(word.iter().copied().fold(0.0, f32::max) > 0.4);
        }
    }

    #[test]
    fn a_louder_voice_makes_taller_bars() {
        let peak = |voice| {
            let mut bars = Bars::default();
            play(&mut bars, std::iter::repeat_n(0.002, 30));
            play(&mut bars, std::iter::repeat_n(voice, 15))
                .into_iter()
                .fold(0.0, f32::max)
        };
        assert!(peak(0.02) > REST + 0.1);
        assert!(peak(0.06) > peak(0.02) + 0.1);
        assert!(peak(0.15) > peak(0.06) + 0.1);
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
    fn the_made_up_voice_moves_gently_and_needs_no_mic() {
        let mut bars = Bars::default();
        let silence = Level::default();
        let mut tallest_ever: f32 = 0.0;
        let mut lowest_peak: f32 = 1.0;
        // 20 s at the frame rate of the preview.
        for _ in 0..400 {
            bars.advance(Duration::from_millis(50), Motion::Demo, &silence);
            assert!(bars.heights().iter().all(|h| (REST..=1.0).contains(h)));
            tallest_ever = tallest_ever.max(tallest(&bars));
            lowest_peak = lowest_peak.min(tallest(&bars));
        }
        assert!(tallest_ever > 0.5 && tallest_ever < 0.85);
        assert!(lowest_peak < 0.3);
    }

    #[test]
    fn the_swing_is_nothing_in_silence_and_follows_the_voice() {
        let mut bars = Bars::default();
        let places = [0.0, 0.1, 0.33, 0.5, 0.77, 1.0];
        assert_eq!(bars.time(), 0.0);
        for _ in 0..30 {
            bars.advance(FRAME, Motion::Voice, &level(0.0));
        }
        assert!(places.iter().all(|place| bars.swing_at(*place) < 0.001));
        assert!((bars.time() - 30.0 * FRAME.as_secs_f32()).abs() < 0.001);

        let quiet = level(0.002);
        for _ in 0..30 {
            bars.advance(FRAME, Motion::Voice, &quiet);
        }
        let loud = level(0.3);
        for _ in 0..10 {
            bars.advance(FRAME, Motion::Voice, &loud);
        }
        let swings = places.map(|place| bars.swing_at(place));
        assert!(swings.iter().all(|swing| (0.0..=1.0).contains(swing)));
        assert!(swings[3] > 0.3, "{swings:?}");
        // Places outside the bars count as the ends.
        assert_eq!(bars.swing_at(-1.0), bars.swing_at(0.0));
        assert_eq!(bars.swing_at(2.0), bars.swing_at(1.0));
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
