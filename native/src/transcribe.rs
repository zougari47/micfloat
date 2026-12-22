//! Offline speech recognition with Moonshine.

use std::borrow::Cow;
use std::path::Path;

use sherpa_onnx::{LinearResampler, OfflineRecognizer, OfflineRecognizerConfig};

use crate::audio::{MODEL_RATE, Recording};
use crate::split::split;
use crate::timing;
use crate::trim::{self, Cut};

pub const THREADS: i32 = 2;

/// Pieces that never get louder than this (RMS over 100 ms, about -48 dBFS)
/// count as silence. The model invents words when it is given only noise.
const SILENCE: f32 = 0.004;

/// Seconds of silence added after each piece. When speech stops abruptly, as
/// it does when the user ends the recording right after the last word, the
/// model can otherwise repeat a phrase many times over.
const TRAILING_SILENCE: f32 = 0.6;

/// Seconds of the recording kept after the speech in it.
const TAIL: f32 = 0.3;

/// How to cut the start of a piece, with the seconds kept before the speech.
/// If the model returns nothing the next one is tried: it usually finds the
/// words after a slightly different start.
const STARTS: [(Cut, f32); 3] = [(Cut::CAREFUL, 0.3), (Cut::BOLD, 0.5), (Cut::BOLD, 0.1)];

pub struct Transcriber(OfflineRecognizer);

/// Why a recording gave no text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoText {
    NoSamples,
    Silent,
    NoWords,
}

impl Transcriber {
    pub fn load(model_dir: &Path, threads: i32) -> Result<Self, String> {
        let file = |name: &str| {
            let path = model_dir.join(name);
            if path.is_file() {
                Ok(Some(path.to_string_lossy().into_owned()))
            } else {
                Err(format!("missing model file {}", path.display()))
            }
        };
        let mut config = OfflineRecognizerConfig::default();
        config.model_config.moonshine.encoder = file("encoder_model.ort")?;
        config.model_config.moonshine.merged_decoder = file("decoder_model_merged.ort")?;
        config.model_config.tokens = file("tokens.txt")?;
        config.model_config.num_threads = threads;
        OfflineRecognizer::create(&config)
            .map(Self)
            .ok_or_else(|| format!("could not load the model in {}", model_dir.display()))
    }

    pub fn transcribe(&self, recording: &Recording) -> Result<String, NoText> {
        if recording.samples.is_empty() {
            return Err(NoText::NoSamples);
        }
        let samples = at_model_rate(recording);
        let rate = MODEL_RATE as usize;
        let mut pieces = split(&samples, rate);
        pieces.retain(|piece| loudest(piece, rate) >= SILENCE);
        if pieces.is_empty() {
            return Err(NoText::Silent);
        }
        let texts: Vec<String> = pieces
            .into_iter()
            .map(|piece| self.transcribe_piece(piece))
            .filter(|text| !text.is_empty())
            .collect();
        if texts.is_empty() {
            return Err(NoText::NoWords);
        }
        Ok(texts.join(" "))
    }

    /// Returns an empty string if there are no words in it.
    fn transcribe_piece(&self, samples: &[f32]) -> String {
        let rate = MODEL_RATE as usize;
        for (cut, lead) in STARTS {
            let speech = trim::speech(samples, rate, cut);
            let part = trim::with_margins(samples, rate, &speech, lead, TAIL);
            let text = self.recognize(part);
            if !text.is_empty() {
                return text;
            }
            timing::mark("the model returned nothing");
        }
        String::new()
    }

    fn recognize(&self, samples: &[f32]) -> String {
        let stream = self.0.create_stream();
        stream.accept_waveform(MODEL_RATE as i32, samples);
        let padding = vec![0.0; (MODEL_RATE as f32 * TRAILING_SILENCE) as usize];
        stream.accept_waveform(MODEL_RATE as i32, &padding);
        self.0.decode(&stream);
        stream
            .get_result()
            .map_or_else(String::new, |result| result.text.trim().to_owned())
    }
}

/// The model would also resample by itself, but it reports that on stderr.
fn at_model_rate(recording: &Recording) -> Cow<'_, [f32]> {
    if recording.sample_rate == MODEL_RATE {
        return Cow::Borrowed(&recording.samples);
    }
    let resampler = LinearResampler::create(recording.sample_rate as i32, MODEL_RATE as i32)
        .expect("sample rates are positive");
    Cow::Owned(resampler.resample(&recording.samples, true))
}

/// RMS of the loudest 100 ms.
pub fn loudest(samples: &[f32], sample_rate: usize) -> f32 {
    samples
        .chunks((sample_rate / 10).max(1))
        .map(|window| (window.iter().map(|s| s * s).sum::<f32>() / window.len() as f32).sqrt())
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_silence_from_a_short_word() {
        let mut audio = vec![0.001; 16_000 * 3];
        assert!(loudest(&audio, 16_000) < SILENCE);
        assert_eq!(loudest(&[], 16_000), 0.0);
        audio[20_000..24_000].fill(0.05);
        assert!((loudest(&audio, 16_000) - 0.05).abs() < 1e-4);
    }

    #[test]
    fn resamples_only_when_needed() {
        let recording = |sample_rate| Recording {
            samples: vec![0.1; sample_rate as usize],
            sample_rate,
        };
        assert!(matches!(
            at_model_rate(&recording(16_000)),
            Cow::Borrowed(_)
        ));
        let length = at_model_rate(&recording(48_000)).len();
        assert!(length.abs_diff(16_000) < 20, "{length} samples");
    }
}
