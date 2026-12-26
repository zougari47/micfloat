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

/// The soft motions follow the voice through a second, slower step: quick
/// to rise and slow to fall, which rounds off what the mic measures.
const SWELL_RISE: f32 = 0.05;
const SWELL_FALL: f32 = 0.3;
const SOFT_ATTACK: f32 = 0.05;
const SOFT_DECAY: f32 = 0.16;
/// How much higher than in silence the middle bar gets while the bars
/// breathe, and how long one breath takes.
const BREATH: f32 = 0.11;
const BREATH_SECONDS: f32 = 3.2;
/// How high the wave is that runs along the bars while the text is made,
/// how wide, and how long it takes from one end to the other.
const THOUGHT: f32 = 0.42;
const THOUGHT_WIDTH: f32 = 0.17;
const THOUGHT_SECONDS: f32 = 1.25;
/// How far outside the bars that wave starts and ends, so that it comes in
/// and goes out and does not jump.
const THOUGHT_RUN_UP: f32 = 0.4;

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
    /// The soft motions, for a pill that moves smoothly. No voice yet: the
    /// bars breathe slowly, so that they never look frozen.
    Breath,
    /// The voice, rounder than `Voice`, over the breathing.
    SoftVoice,
    /// The made-up voice in the same way.
    SoftDemo,
    /// The text is being made: a wave runs along the bars.
    Thought,
}

pub struct Bars {
    heights: [f32; BARS],
    time: f32,
    room: Room,
    /// The voice as the soft motions follow it, from 0 to 1.
    swell: f32,
    /// The seconds that the text has been in the making.
    thinking: f32,
}

impl Default for Bars {
    fn default() -> Self {
        Self {
            heights: [REST; BARS],
            time: 0.0,
            room: Room::default(),
            swell: 0.0,
            thinking: 0.0,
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

    /// How bright the wave of `Motion::Thought` is at a place between the
    /// first bar (0) and the last (1), from 0 to 1.
    pub fn thought_at(&self, along: f32) -> f32 {
        let run = 1.0 + 2.0 * THOUGHT_RUN_UP;
        let crest = (self.thinking / THOUGHT_SECONDS).fract() * run - THOUGHT_RUN_UP;
        let away = (along - crest) / THOUGHT_WIDTH;
        (-away * away).exp()
    }

    /// Whether the soft motions hear no voice now, and only breathe.
    pub fn is_calm(&self) -> bool {
        self.swell < 0.02
    }

    pub fn advance(&mut self, elapsed: Duration, motion: Motion, level: &Level) {
        let dt = elapsed.as_secs_f32().min(0.1);
        self.time += dt;
        let voice = match motion {
            Motion::Voice | Motion::SoftVoice => self.room.voice(level.get(), dt),
            Motion::Demo | Motion::SoftDemo => demo_voice(self.time),
            Motion::Rest | Motion::Pulse | Motion::Breath | Motion::Thought => 0.0,
        };
        let soft = matches!(
            motion,
            Motion::Breath | Motion::SoftVoice | Motion::SoftDemo | Motion::Thought
        );
        if soft {
            let constant = if voice > self.swell {
                SWELL_RISE
            } else {
                SWELL_FALL
            };
            self.swell += (voice - self.swell) * (1.0 - (-dt / constant).exp());
        } else {
            self.swell = 0.0;
        }
        self.thinking = match motion {
            Motion::Thought => self.thinking + dt,
            _ => 0.0,
        };
        for i in 0..BARS {
            let target = match motion {
                Motion::Rest => REST,
                Motion::Voice | Motion::Demo => {
                    REST + (1.0 - REST) * voice * variation(i, self.time)
                }
                Motion::Pulse => {
                    let wave = (self.time * 5.0 - i as f32 * 0.4).sin() * 0.5 + 0.5;
                    REST + 0.28 * wave * wave
                }
                Motion::Breath | Motion::SoftVoice | Motion::SoftDemo => {
                    let still = breath(i, self.time);
                    still + (1.0 - still) * self.swell * flow(i, self.time)
                }
                Motion::Thought => {
                    REST + THOUGHT * self.thought_at(i as f32 / (BARS - 1) as f32)
                }
            };
            let height = &mut self.heights[i];
            let constant = match (soft, target > *height) {
                (false, true) => ATTACK,
                (false, false) => DECAY,
                (true, true) => SOFT_ATTACK,
                (true, false) => SOFT_DECAY,
            };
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

/// Where a bar is between the middle of the row (0) and its two ends (1).
fn from_middle(bar: usize) -> f32 {
    let centre = (BARS - 1) as f32 / 2.0;
    ((bar as f32 - centre) / centre).abs()
}

/// How high a bar is while nobody speaks: a slow swell that starts in the
/// middle and runs to the two ends, highest in the middle.
fn breath(bar: usize, time: f32) -> f32 {
    let out = from_middle(bar);
    let turn = std::f32::consts::TAU * time / BREATH_SECONDS - out * 1.4;
    REST + BREATH * (1.0 - 0.6 * out * out) * (0.5 - 0.5 * turn.cos())
}

/// The share of the voice that a bar shows, from 0 to 1: most in the
/// middle, with ripples that run from the middle to the two ends. A second,
/// smaller ripple runs across, so that the two halves are not mirrors.
fn flow(bar: usize, time: f32) -> f32 {
    let out = from_middle(bar);
    let arch = 1.0 - 0.6 * out * out;
    let outward = (time * 6.0 - out * 4.0).sin();
    let across = (time * 9.4 + bar as f32 * 0.35 + 1.0).sin();
    arch * (0.74 + 0.26 * (0.65 * outward + 0.35 * across))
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

    /// The heights after each frame of a motion, with the mic at one level.
    fn frames(bars: &mut Bars, motion: Motion, amplitude: f32, count: usize) -> Vec<[f32; BARS]> {
        let level = level(amplitude);
        (0..count)
            .map(|_| {
                bars.advance(FRAME, motion, &level);
                *bars.heights()
            })
            .collect()
    }

    /// The biggest change of any bar from one frame to the next.
    fn biggest_step(frames: &[[f32; BARS]]) -> f32 {
        frames
            .windows(2)
            .flat_map(|pair| (0..BARS).map(move |bar| (pair[1][bar] - pair[0][bar]).abs()))
            .fold(0.0, f32::max)
    }

    #[test]
    fn in_silence_the_soft_bars_breathe_slowly_and_never_stand_still() {
        for motion in [Motion::Breath, Motion::SoftVoice] {
            let mut bars = Bars::default();
            // Ten seconds of a mic that hears nothing.
            let frames = frames(&mut bars, motion, 0.0, 300);
            let middle: Vec<f32> = frames.iter().map(|heights| heights[BARS / 2]).collect();
            let (low, high) = middle
                .iter()
                .fold((1.0f32, 0.0f32), |(low, high), h| (low.min(*h), high.max(*h)));
            assert!(high - low > 0.07, "{low} to {high}");
            assert!(high < REST + BREATH + 0.01 && low >= REST - 0.001);
            // Slowly: no bar moves by more than a small part of its way.
            assert!(biggest_step(&frames) < 0.012, "{}", biggest_step(&frames));
            // The breath is highest in the middle and reaches the ends later.
            let highest = |bar: usize| frames.iter().map(|h| h[bar]).fold(0.0, f32::max);
            assert!(highest(BARS / 2) > highest(0) + 0.03);
            assert!(bars.is_calm());
            // Never frozen: no two frames in a row are the same.
            assert!(frames.windows(2).all(|pair| pair[0] != pair[1]));
        }
    }

    #[test]
    fn the_soft_voice_rises_fast_falls_slowly_and_is_highest_in_the_middle() {
        let mut bars = Bars::default();
        frames(&mut bars, Motion::SoftVoice, 0.002, 30);
        let before = tallest(&bars);
        let rise = frames(&mut bars, Motion::SoftVoice, 0.3, 6);
        let peak = tallest(&bars);
        assert!(peak > 0.55, "peak {peak}");
        assert!(!bars.is_calm());
        // Rounder than the plain bars: the first frame is not the whole way.
        assert!(rise[0].iter().copied().fold(0.0, f32::max) < before + 0.6 * (peak - before));

        // A long sound: the middle is higher than the ends, on average.
        let held = frames(&mut bars, Motion::SoftVoice, 0.3, 90);
        let mean = |bar: usize| held.iter().map(|h| h[bar]).sum::<f32>() / held.len() as f32;
        let middle = (mean(BARS / 2 - 1) + mean(BARS / 2)) / 2.0;
        assert!(middle > mean(0) + 0.2 && middle > mean(BARS - 1) + 0.2);
        assert!(mean(3) > mean(0) && mean(BARS - 4) > mean(BARS - 1));
        assert!(held.iter().flatten().all(|h| (0.0..=1.0).contains(h)));

        // Silence again: after as many frames as it took to rise, the bars
        // are still more than half way up.
        let top = tallest(&bars);
        frames(&mut bars, Motion::SoftVoice, 0.0, 3);
        assert!(tallest(&bars) > before + 0.5 * (top - before));
        frames(&mut bars, Motion::SoftVoice, 0.0, 60);
        assert!(tallest(&bars) < REST + BREATH + 0.02);
        assert!(bars.is_calm());
    }

    #[test]
    fn the_soft_voice_makes_no_jumps() {
        let mut bars = Bars::default();
        let silence = Level::default();
        let mut last = *bars.heights();
        let mut biggest: f32 = 0.0;
        // The made-up voice at the frame rate of the pill.
        for _ in 0..600 {
            bars.advance(FRAME, Motion::SoftDemo, &silence);
            for bar in 0..BARS {
                biggest = biggest.max((bars.heights()[bar] - last[bar]).abs());
            }
            last = *bars.heights();
            assert!(last.iter().all(|h| (REST - 0.001..=1.0).contains(h)));
        }
        assert!(biggest < 0.12, "{biggest}");
        assert!(tallest(&bars) > 0.0);
    }

    #[test]
    fn a_wave_runs_along_the_bars_while_the_text_is_made() {
        let mut bars = Bars::default();
        // From loud speech: the wave takes over without a jump.
        frames(&mut bars, Motion::SoftVoice, 0.002, 30);
        let spoken = frames(&mut bars, Motion::SoftVoice, 0.3, 30);
        let thought = frames(&mut bars, Motion::Thought, 0.3, 120);
        let join = [spoken[29], thought[0]];
        assert!(biggest_step(&join) < 0.2, "{}", biggest_step(&join));
        assert!(biggest_step(&thought) < 0.2);

        // Where the tallest bar is, frame by frame, once the voice is gone.
        let crest = |heights: &[f32; BARS]| {
            (0..BARS)
                .max_by(|a, b| heights[*a].total_cmp(&heights[*b]))
                .unwrap()
        };
        let places: Vec<usize> = thought[40..].iter().map(crest).collect();
        // It visits both ends, and between two visits of the left end it
        // only goes right.
        assert!(places.contains(&0) && places.contains(&(BARS - 1)));
        let moves_right = places.windows(2).filter(|pair| pair[1] > pair[0]).count();
        let moves_left = places.windows(2).filter(|pair| pair[1] < pair[0]).count();
        assert!(moves_right > 4 * moves_left, "{places:?}");
        let highest = thought[40..].iter().flatten().copied().fold(0.0, f32::max);
        assert!(highest > REST + 0.2 && highest < REST + THOUGHT + 0.01);

        // The brightness is that of the wave: one crest, nothing far from it.
        let brightest = (0..=20)
            .map(|step| bars.thought_at(step as f32 / 20.0))
            .fold(0.0, f32::max);
        assert!((0.0..=1.0).contains(&brightest));
        let mut fresh = Bars::default();
        fresh.advance(FRAME, Motion::Thought, &level(0.0));
        // At the start the wave is still outside, on the left.
        assert!(fresh.thought_at(0.0) < 0.05 && fresh.thought_at(1.0) < 0.001);
    }

    #[test]
    fn the_plain_motions_are_untouched_by_the_soft_ones() {
        // A soft motion in between leaves nothing behind in the plain ones.
        let run = |warm_up: Option<Motion>| {
            let mut bars = Bars::default();
            if let Some(motion) = warm_up {
                frames(&mut bars, motion, 0.3, 40);
                frames(&mut bars, Motion::Rest, 0.0, 200);
            }
            let voice = frames(&mut bars, Motion::Voice, 0.0, 5);
            (voice, bars.is_calm())
        };
        let (plain, calm) = run(None);
        assert!(calm);
        assert!(plain.iter().flatten().all(|h| (h - REST).abs() < 0.001));
        let (after_soft, calm) = run(Some(Motion::Thought));
        assert!(calm);
        assert!(after_soft.iter().flatten().all(|h| (h - REST).abs() < 0.001));
    }
}
