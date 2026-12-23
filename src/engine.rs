//! What turns the speech into text: the model on this computer, or the
//! online service if the user chose that. One never stands in for the other.

use crate::models::Installed;
use crate::online::{self, Provider};
use crate::pieces;
use crate::transcribe::Worker;

pub enum Engine {
    /// This model on the disk. Nothing leaves the computer.
    Local(Installed),
    /// No model is loaded, which saves its memory.
    Online(Box<dyn Provider>),
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    NoModel(String),
    Online(online::Failure),
}

/// An engine at work on one dictation.
pub enum Work {
    Local(Worker),
    Online {
        provider: Box<dyn Provider>,
        /// The pieces so far, one after the other.
        speech: Vec<f32>,
    },
}

impl Engine {
    /// The seconds of the longest piece of speech that it takes at once.
    pub fn longest_piece(&self) -> f32 {
        match self {
            Self::Local(model) => model.kind.longest_piece(),
            // The service gets one recording, whatever the pieces were.
            Self::Online(_) => pieces::LONGEST,
        }
    }

    /// Gets ready for pieces of speech. `on_failure` is called, from another
    /// thread, if the model cannot be loaded.
    pub fn start(self, on_failure: impl FnOnce(String) + Send + 'static) -> Work {
        match self {
            Self::Local(model) => Work::Local(Worker::start(model, on_failure)),
            Self::Online(provider) => Work::Online {
                provider,
                speech: Vec::new(),
            },
        }
    }
}

impl Work {
    /// Takes the next piece of speech. The model starts on it at once. The
    /// service gets everything at the end, in one recording.
    pub fn hear(&mut self, piece: Vec<f32>) {
        match self {
            Self::Local(worker) => worker.transcribe(piece),
            Self::Online { speech, .. } => speech.extend(piece),
        }
    }

    /// Waits for the text. It is empty if there were no words.
    pub fn finish(self) -> Result<String, Failure> {
        match self {
            Self::Local(worker) => worker.finish().map_err(Failure::NoModel),
            // Silence is not worth sending.
            Self::Online { speech, .. } if speech.is_empty() => Ok(String::new()),
            Self::Online { provider, speech } => {
                online::transcribe(provider.as_ref(), &speech).map_err(Failure::Online)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A service that keeps what it was sent and answers with `answer`.
    struct Fake {
        sent: Arc<Mutex<Vec<Vec<u8>>>>,
        answer: Result<String, online::Failure>,
    }

    impl Provider for Fake {
        fn check(&self) -> Result<(), online::Failure> {
            Ok(())
        }

        fn transcribe(&self, wav: &[u8]) -> Result<String, online::Failure> {
            self.sent.lock().unwrap().push(wav.to_vec());
            self.answer.clone()
        }
    }

    fn online(answer: Result<String, online::Failure>) -> (Work, Arc<Mutex<Vec<Vec<u8>>>>) {
        let sent = Arc::default();
        let fake = Fake {
            sent: Arc::clone(&sent),
            answer,
        };
        let work = Engine::Online(Box::new(fake)).start(|_| panic!("there is no model to fail"));
        (work, sent)
    }

    #[test]
    fn the_service_gets_all_pieces_as_one_recording_at_the_end() {
        let (mut work, sent) = online(Ok("some words".into()));
        work.hear(vec![0.1; 1000]);
        work.hear(vec![0.2; 500]);
        assert!(sent.lock().unwrap().is_empty());
        assert_eq!(work.finish().as_deref(), Ok("some words"));
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        // A WAV file: the head, then two bytes for each sample.
        assert_eq!(sent[0].len(), 44 + 2 * 1500);
        assert_eq!(&sent[0][..4], b"RIFF");
    }

    #[test]
    fn silence_is_not_sent() {
        let (work, sent) = online(Ok("words from nowhere".into()));
        assert_eq!(work.finish().as_deref(), Ok(""));
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn a_failure_of_the_service_stays_a_failure() {
        let (mut work, _) = online(Err(online::Failure::KeyRefused));
        work.hear(vec![0.1; 1000]);
        assert_eq!(
            work.finish(),
            Err(Failure::Online(online::Failure::KeyRefused))
        );
    }
}
