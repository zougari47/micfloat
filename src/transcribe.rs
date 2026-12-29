//! Offline speech recognition with the chosen model.

use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};

use crate::audio::MODEL_RATE;
use crate::models::{Installed, Kind};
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

/// What the library needs to load a model. Fails if a file is missing.
///
/// The names that the files of each kind have on the disk are written here,
/// and nowhere else.
fn config(model: &Installed, threads: i32) -> Result<OfflineRecognizerConfig, String> {
    let file = |name: &str| {
        let path = model.dir.join(name);
        if path.is_file() {
            Ok(Some(path.to_string_lossy().into_owned()))
        } else {
            Err(format!("missing model file {}", path.display()))
        }
    };
    let mut config = OfflineRecognizerConfig::default();
    let parts = &mut config.model_config;
    match model.kind {
        Kind::Moonshine => {
            parts.moonshine.encoder = file("encoder_model.ort")?;
            parts.moonshine.merged_decoder = file("decoder_model_merged.ort")?;
        }
        Kind::Parakeet => {
            parts.transducer.encoder = file("encoder.int8.onnx")?;
            parts.transducer.decoder = file("decoder.int8.onnx")?;
            parts.transducer.joiner = file("joiner.int8.onnx")?;
            // Without this the library takes it for another transducer.
            parts.model_type = Some("nemo_transducer".into());
        }
        Kind::Whisper => {
            parts.whisper.encoder = file("encoder.int8.onnx")?;
            parts.whisper.decoder = file("decoder.int8.onnx")?;
            // Without a language the model finds it out for each piece.
            parts.whisper.language = model.language.map(str::to_owned);
            // The other task is to translate into English.
            parts.whisper.task = Some("transcribe".into());
        }
    }
    parts.tokens = file("tokens.txt")?;
    parts.num_threads = threads;
    Ok(config)
}

/// The kind of the model in a folder that is not from the catalogue, which
/// only its files can tell. Nothing if no kind finds all its files there.
pub fn kind_in(dir: &Path) -> Option<Kind> {
    Kind::ALL.into_iter().find(|kind| {
        let model = Installed {
            dir: dir.to_owned(),
            kind: *kind,
            language: None,
        };
        config(&model, THREADS).is_ok()
    })
}

pub struct Transcriber(OfflineRecognizer);

impl Transcriber {
    pub fn load(model: &Installed, threads: i32) -> Result<Self, String> {
        let config = config(model, threads)?;
        OfflineRecognizer::create(&config)
            .map(Self)
            .ok_or_else(|| format!("could not load the model in {}", model.dir.display()))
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
    pub fn start(model: Installed, on_failure: impl FnOnce(String) + Send + 'static) -> Self {
        let (pieces, receiver) = mpsc::channel::<Vec<f32>>();
        let thread = thread::spawn(move || {
            let model = Transcriber::load(&model, THREADS)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models;
    use std::fs;
    use std::path::PathBuf;

    /// An empty directory of its own for each test.
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-transcribe-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn installed(dir: &Path, kind: Kind, language: Option<&'static str>) -> Installed {
        Installed {
            dir: dir.to_owned(),
            kind,
            language,
        }
    }

    #[test]
    fn every_model_of_the_catalogue_has_the_files_that_its_loader_asks_for() {
        let models = dir("catalogue");
        for model in models::ALL {
            let dir = model.dir(&models);
            fs::create_dir(&dir).unwrap();
            // Nothing is there yet, and the loader says which file it misses.
            let missing = config(&installed(&dir, model.kind, None), THREADS).unwrap_err();
            assert!(missing.starts_with("missing model file "), "{missing}");
            assert_eq!(kind_in(&dir), None, "{}", model.id);
            for file in model.files {
                fs::write(dir.join(file.name), b"").unwrap();
            }
            let config = config(&installed(&dir, model.kind, None), THREADS);
            let config = config.unwrap_or_else(|error| panic!("{}: {error}", model.id));
            let tokens = config.model_config.tokens.unwrap();
            assert!(Path::new(&tokens).ends_with("tokens.txt"), "{tokens}");
            assert_eq!(config.model_config.num_threads, THREADS);
            // A folder that is not from the catalogue is known by the same files.
            assert_eq!(kind_in(&dir), Some(model.kind), "{}", model.id);
        }
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn whisper_is_told_the_language_or_finds_it_out() {
        let dir = dir("whisper");
        for name in ["encoder.int8.onnx", "decoder.int8.onnx", "tokens.txt"] {
            fs::write(dir.join(name), b"").unwrap();
        }
        let config_for = |language| config(&installed(&dir, Kind::Whisper, language), 1).unwrap();
        let told = config_for(Some("fr")).model_config;
        assert_eq!(told.whisper.language.as_deref(), Some("fr"));
        assert_eq!(told.whisper.task.as_deref(), Some("transcribe"));
        let is = |path: Option<String>, name| path.is_some_and(|path| Path::new(&path).ends_with(name));
        assert!(is(told.whisper.encoder, "encoder.int8.onnx"));
        assert!(is(told.whisper.decoder, "decoder.int8.onnx"));
        // Only Whisper got files.
        assert_eq!(told.moonshine.encoder, None);
        assert_eq!(told.transducer.encoder, None);
        assert_eq!(told.model_type, None);
        assert_eq!(config_for(None).model_config.whisper.language, None);
        // With a joiner next to them the same files are a Parakeet.
        assert_eq!(kind_in(&dir), Some(Kind::Whisper));
        fs::write(dir.join("joiner.int8.onnx"), b"").unwrap();
        assert_eq!(kind_in(&dir), Some(Kind::Parakeet));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_longest_piece_fits_in_what_whisper_hears_at_once() {
        // The library drops what comes after 29.5 seconds.
        assert!(Kind::Whisper.longest_piece() + TRAILING_SILENCE < 29.5);
    }

    #[test]
    fn texts_of_pieces_are_joined_without_the_empty_ones() {
        let texts = ["One.".to_owned(), String::new(), "Two.".to_owned()];
        assert_eq!(join(&texts), "One. Two.");
        assert_eq!(join(&[]), "");
    }
}
