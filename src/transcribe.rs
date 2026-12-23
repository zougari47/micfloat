//! Offline speech recognition with the chosen model.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};

use crate::audio::MODEL_RATE;
use crate::models::Kind;
use crate::timing;
use crate::trim::{self, Cut};

pub const THREADS: i32 = 2;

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

impl Transcriber {
    pub fn load(model_dir: &Path, kind: Kind, threads: i32) -> Result<Self, String> {
        let file = |name: &str| {
            let path = model_dir.join(name);
            if path.is_file() {
                Ok(Some(path.to_string_lossy().into_owned()))
            } else {
                Err(format!("missing model file {}", path.display()))
            }
        };
        let mut config = OfflineRecognizerConfig::default();
        let model = &mut config.model_config;
        match kind {
            Kind::Moonshine => {
                model.moonshine.encoder = file("encoder_model.ort")?;
                model.moonshine.merged_decoder = file("decoder_model_merged.ort")?;
            }
            Kind::Parakeet => {
                model.transducer.encoder = file("encoder.int8.onnx")?;
                model.transducer.decoder = file("decoder.int8.onnx")?;
                model.transducer.joiner = file("joiner.int8.onnx")?;
                // Without this the library takes it for another transducer.
                model.model_type = Some("nemo_transducer".into());
            }
        }
        model.tokens = file("tokens.txt")?;
        model.num_threads = threads;
        OfflineRecognizer::create(&config)
            .map(Self)
            .ok_or_else(|| format!("could not load the model in {}", model_dir.display()))
    }

    /// Returns an empty string if there are no words in the piece.
    pub fn transcribe(&self, samples: &[f32]) -> String {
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

/// Transcribes pieces in the background, in the order they are given.
pub struct Worker {
    pieces: Sender<Vec<f32>>,
    thread: JoinHandle<Result<String, String>>,
}

impl Worker {
    /// Loads the model first. `on_failure` is called if that is not possible.
    pub fn start(
        model_dir: PathBuf,
        kind: Kind,
        on_failure: impl FnOnce(String) + Send + 'static,
    ) -> Self {
        let (pieces, receiver) = mpsc::channel::<Vec<f32>>();
        let thread = thread::spawn(move || {
            let model = Transcriber::load(&model_dir, kind, THREADS)
                .inspect_err(|error| on_failure(error.clone()))?;
            timing::mark("model loaded");
            let texts: Vec<String> = receiver
                .into_iter()
                .map(|piece| {
                    let text = model.transcribe(&piece);
                    let seconds = piece.len() as f32 / MODEL_RATE as f32;
                    timing::mark(&format!("transcribed a piece of {seconds:.1} s"));
                    text
                })
                .collect();
            // The process is about to end, which frees the model faster.
            std::mem::forget(model);
            Ok(join(&texts))
        });
        Self { pieces, thread }
    }

    pub fn transcribe(&self, piece: Vec<f32>) {
        // Fails only without a model, which `finish` reports.
        let _ = self.pieces.send(piece);
    }

    /// Waits for all pieces. The text is empty if there were no words.
    pub fn finish(self) -> Result<String, String> {
        drop(self.pieces);
        self.thread
            .join()
            .unwrap_or_else(|_| Err("the transcription crashed".into()))
    }
}

/// Joins the texts of the pieces, some of which may have no words.
pub fn join(texts: &[String]) -> String {
    let texts: Vec<&str> = texts
        .iter()
        .map(String::as_str)
        .filter(|text| !text.is_empty())
        .collect();
    texts.join(" ")
}
