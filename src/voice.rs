//! Tells speech from noise with the Silero voice detector.
//!
//! The model is part of the program. Its licence is next to it in `assets`.

use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};

use crate::audio::MODEL_RATE;
use crate::platform;

static MODEL: &[u8] = include_bytes!("../assets/silero-vad/silero_vad.onnx");

/// How many samples are judged at a time: 32 ms.
pub const WINDOW: usize = 512;

/// How sure the model has to be, from 0 to 1, that it hears speech. Speech ends
/// once it is less sure than this minus 0.15. Lower values would find softer
/// words, but then background noise after speech counts as speech for long.
const THRESHOLD: f32 = 0.4;
/// Shorter sounds are not speech, and shorter pauses do not end it (seconds).
const MIN_SPEECH: f32 = 0.1;
const MIN_PAUSE: f32 = 0.25;

pub struct Detector(VoiceActivityDetector);

impl Detector {
    pub fn load() -> Result<Self, String> {
        // The library only reads models from a path.
        let (_file, path) = platform::memory_file(MODEL)
            .map_err(|error| format!("could not unpack the voice detector: {error}"))?;
        let config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(path),
                threshold: THRESHOLD,
                min_speech_duration: MIN_SPEECH,
                min_silence_duration: MIN_PAUSE,
                window_size: WINDOW as i32,
                max_speech_duration: 60.0,
            },
            sample_rate: MODEL_RATE as i32,
            num_threads: 1,
            ..Default::default()
        };
        VoiceActivityDetector::create(&config, 2.0)
            .map(Self)
            .ok_or_else(|| "could not load the voice detector".into())
    }

    /// Judges the next `WINDOW` samples.
    pub fn is_speech(&mut self, window: &[f32]) -> bool {
        self.0.accept_waveform(window);
        let speech = self.0.detected();
        // The library also collects the speech, which would only use memory.
        self.0.flush();
        self.0.clear();
        speech
    }
}
