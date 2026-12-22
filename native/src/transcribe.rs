//! Offline speech recognition with Moonshine.

use std::path::Path;

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};

use crate::audio::Recording;
use crate::split::split;

pub const THREADS: i32 = 2;

/// Pieces that never get louder than this (RMS over 100 ms, about -48 dBFS)
/// count as silence. The model invents words when it is given only noise.
const SILENCE: f32 = 0.004;

/// Seconds of silence added after each piece. When speech stops abruptly, as
/// it does when the user ends the recording right after the last word, the
/// model can otherwise repeat a phrase many times over.
const TRAILING_SILENCE: f32 = 0.6;

pub struct Transcriber(OfflineRecognizer);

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

    /// Returns an empty string if nothing was said.
    pub fn transcribe(&self, recording: &Recording) -> String {
        let rate = recording.sample_rate as usize;
        let texts: Vec<String> = split(&recording.samples, rate)
            .into_iter()
            .filter(|piece| !is_silent(piece, rate))
            .map(|piece| self.transcribe_piece(piece, recording.sample_rate))
            .filter(|text| !text.is_empty())
            .collect();
        texts.join(" ")
    }

    fn transcribe_piece(&self, samples: &[f32], sample_rate: u32) -> String {
        let stream = self.0.create_stream();
        // Resamples to 16 kHz by itself when needed.
        stream.accept_waveform(sample_rate as i32, samples);
        let padding = vec![0.0; (sample_rate as f32 * TRAILING_SILENCE) as usize];
        stream.accept_waveform(sample_rate as i32, &padding);
        self.0.decode(&stream);
        stream
            .get_result()
            .map_or_else(String::new, |result| result.text.trim().to_owned())
    }
}

fn is_silent(samples: &[f32], sample_rate: usize) -> bool {
    samples.chunks((sample_rate / 10).max(1)).all(|window| {
        window.iter().map(|s| s * s).sum::<f32>() < SILENCE.powi(2) * window.len() as f32
    })
}

#[cfg(test)]
mod tests {
    use super::is_silent;

    #[test]
    fn tells_silence_from_a_short_word() {
        let mut audio = vec![0.001; 16_000 * 3];
        assert!(is_silent(&audio, 16_000));
        assert!(is_silent(&[], 16_000));
        audio[20_000..24_000].fill(0.05);
        assert!(!is_silent(&audio, 16_000));
    }
}
