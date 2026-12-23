//! Follows a recording and picks out the speech.

use sherpa_onnx::LinearResampler;

use crate::audio::MODEL_RATE;
use crate::pieces::Cutter;
use crate::timing;
use crate::voice::{Detector, WINDOW};

pub struct Listener {
    /// None if it could not be loaded. The dictation then goes on without it,
    /// and what stands out from the noise counts as speech.
    detector: Option<Detector>,
    resampler: Option<LinearResampler>,
    /// Less than one window.
    rest: Vec<f32>,
    cutter: Cutter,
    speech: bool,
}

impl Listener {
    /// No piece that it returns is longer than `longest_piece` seconds.
    pub fn new(sample_rate: u32, longest_piece: f32) -> Self {
        let detector = Detector::load()
            .inspect_err(|error| eprintln!("micfloat: {error}"))
            .ok();
        timing::mark("voice detector loaded");
        // The model would also resample by itself, but only whole pieces.
        let resampler = (sample_rate != MODEL_RATE).then(|| {
            LinearResampler::create(sample_rate as i32, MODEL_RATE as i32)
                .expect("sample rates are positive")
        });
        Self {
            detector,
            resampler,
            rest: Vec::new(),
            cutter: Cutter::new(longest_piece),
            speech: false,
        }
    }

    /// Takes newly recorded samples. Returns the pieces that are complete.
    pub fn hear(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.take(samples, false)
    }

    /// Whether someone was still talking at the end of what was heard, or may
    /// have been.
    pub fn hears_speech(&self) -> bool {
        self.speech || self.detector.is_none()
    }

    /// Takes the last samples and returns what is left to transcribe.
    pub fn finish(mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        let mut pieces = self.take(samples, true);
        pieces.extend(self.cutter.hear(&self.rest, false));
        pieces.extend(self.cutter.finish());
        pieces
    }

    fn take(&mut self, samples: &[f32], last: bool) -> Vec<Vec<f32>> {
        match &self.resampler {
            Some(resampler) => self.rest.extend(resampler.resample(samples, last)),
            None => self.rest.extend_from_slice(samples),
        }
        let mut pieces = Vec::new();
        let (windows, _) = self.rest.as_chunks::<WINDOW>();
        let whole = windows.len() * WINDOW;
        for window in windows {
            if let Some(detector) = &mut self.detector {
                self.speech = detector.is_speech(window);
            }
            pieces.extend(self.cutter.hear(window, self.speech));
        }
        self.rest.drain(..whole);
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parts of (seconds, amplitude) of something that is not speech.
    fn noise(rate: u32, parts: &[(f32, f32)]) -> Vec<f32> {
        let mut noise = 1u32;
        parts
            .iter()
            .flat_map(|(seconds, amplitude)| {
                std::iter::repeat_n(*amplitude, (seconds * rate as f32) as usize)
            })
            .map(|amplitude| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                amplitude * (noise as f32 / u32::MAX as f32 * 2.0 - 1.0)
            })
            .collect()
    }

    /// Delivers the samples in blocks, like a mic.
    fn listen(rate: u32, samples: &[f32]) -> Vec<Vec<f32>> {
        let mut listener = Listener::new(rate, crate::pieces::LONGEST);
        assert!(listener.detector.is_some());
        let mut pieces = Vec::new();
        for block in samples.chunks(700) {
            pieces.extend(listener.hear(block));
        }
        pieces.extend(listener.finish(&[]));
        pieces
    }

    #[test]
    fn steady_noise_and_silence_are_dropped() {
        for amplitude in [0.0, 0.002, 0.05, 0.3] {
            assert!(listen(16_000, &noise(16_000, &[(5.0, amplitude)])).is_empty());
        }
        assert!(listen(16_000, &[]).is_empty());
    }

    #[test]
    fn unclear_sounds_are_kept_at_any_sample_rate() {
        for rate in [16_000, 48_000] {
            let samples = noise(rate, &[(3.0, 0.01), (1.0, 0.2), (3.0, 0.01)]);
            let pieces = listen(rate, &samples);
            assert_eq!(pieces.len(), 1);
            let seconds = pieces[0].len() as f32 / 16_000.0;
            assert!((2.8..3.1).contains(&seconds), "{seconds} s");
        }
    }
}
