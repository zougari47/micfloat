//! What turns the speech into text: the model on this computer, or the
//! online service if the user chose that. One never stands in for the other.

use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::audio::MODEL_RATE;
use crate::models::Installed;
use crate::online::{self, Provider};
use crate::pieces;
use crate::timing;
use crate::transcribe::{self, Worker};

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
        provider: Arc<dyn Provider>,
        /// The pieces so far, in the order they were said. Each is sent by a
        /// thread of its own, so a slow one holds up no other.
        texts: Vec<JoinHandle<Result<String, online::Failure>>>,
    },
}

impl Engine {
    /// The seconds of the longest piece of speech that it takes at once.
    pub fn longest_piece(&self) -> f32 {
        match self {
            Self::Local(model) => model.kind.longest_piece(),
            // The service takes any length. A short piece is up sooner on a
            // slow line, and the wait after the last word is for one piece.
            Self::Online(_) => pieces::SHORTEST_LIMIT,
        }
    }

    /// Gets ready for pieces of speech. `on_failure` is called, from another
    /// thread, if the model cannot be loaded.
    pub fn start(self, on_failure: impl FnOnce(String) + Send + 'static) -> Work {
        match self {
            Self::Local(model) => Work::Local(Worker::start(model, on_failure)),
            Self::Online(provider) => Work::Online {
                provider: provider.into(),
                texts: Vec::new(),
            },
        }
    }
}

impl Work {
    /// Takes the next piece of speech. The model starts on it at once, or it
    /// is sent to the service at once, while the user is still talking.
    pub fn hear(&mut self, piece: Vec<f32>) {
        match self {
            Self::Local(worker) => worker.transcribe(piece),
            // Silence is not worth sending.
            Self::Online { .. } if piece.is_empty() => {}
            Self::Online { provider, texts } => {
                let provider = Arc::clone(provider);
                texts.push(thread::spawn(move || send(provider.as_ref(), &piece)));
            }
        }
    }

    /// Waits for the text. It is empty if there were no words. If one piece
    /// has no text there is none at all: the user would not see the hole.
    pub fn finish(self) -> Result<String, Failure> {
        match self {
            Self::Local(worker) => worker.finish().map_err(Failure::NoModel),
            Self::Online { texts, .. } => {
                let texts: Result<Vec<String>, _> = texts
                    .into_iter()
                    .map(|text| {
                        text.join().unwrap_or_else(|_| {
                            Err(online::Failure::Failed("the sending crashed".into()))
                        })
                    })
                    .collect();
                texts
                    .map(|texts| transcribe::join(&texts))
                    .map_err(Failure::Online)
            }
        }
    }
}

/// The words in one piece, as the service hears them. A short break of the
/// connection must not cost the whole dictation, so it is tried twice.
fn send(provider: &dyn Provider, piece: &[f32]) -> Result<String, online::Failure> {
    use online::Failure::{Failed, NoConnection};
    let seconds = piece.len() as f32 / MODEL_RATE as f32;
    timing::mark(&format!("sending a piece of {seconds:.1} s"));
    let text = match online::transcribe(provider, piece) {
        Err(failure @ (NoConnection(_) | Failed(_))) => {
            eprintln!("micfloat: sending a piece again: {failure}");
            online::transcribe(provider, piece)
        }
        // A second try would not help a wrong key, and a service that is too
        // slow has kept the user waiting for long enough.
        answer => answer,
    };
    timing::mark(&format!("the service is done with a piece of {seconds:.1} s"));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::time::Duration;

    type Answer = Result<String, online::Failure>;

    /// A service that hears what `answer` makes of a recording. It is told the
    /// number of samples in it.
    struct Fake<F>(F);

    impl<F: Fn(usize) -> Answer + Send + Sync> Provider for Fake<F> {
        fn check(&self) -> Result<(), online::Failure> {
            Ok(())
        }

        fn transcribe(&self, wav: &[u8]) -> Answer {
            // It did not ask for another kind, so this is a WAV file: the
            // head, then two bytes for each sample.
            assert_eq!(&wav[..4], b"RIFF");
            (self.0)((wav.len() - 44) / 2)
        }
    }

    fn online(answer: impl Fn(usize) -> Answer + Send + Sync + 'static) -> Work {
        Engine::Online(Box::new(Fake(answer))).start(|_| panic!("there is no model to fail"))
    }

    #[test]
    fn a_piece_is_sent_while_the_user_still_talks() {
        let (sender, sent) = mpsc::channel();
        let mut work = online(move |samples| {
            sender.send(samples).unwrap();
            Ok("some words".into())
        });
        work.hear(vec![0.1; 1000]);
        // There is more to come, and the service has this one already.
        assert_eq!(sent.recv_timeout(Duration::from_secs(10)), Ok(1000));
        work.hear(vec![0.1; 500]);
        assert_eq!(work.finish().as_deref(), Ok("some words some words"));
        assert_eq!(sent.try_iter().collect::<Vec<_>>(), [500]);
    }

    #[test]
    fn the_texts_are_in_the_order_of_the_speech() {
        let (sender, second_done) = mpsc::channel();
        let second_done = Mutex::new(second_done);
        let mut work = online(move |samples| match samples {
            // The first answer comes after the second.
            1000 => {
                let second_done = second_done.lock().unwrap();
                second_done.recv_timeout(Duration::from_secs(10)).unwrap();
                Ok("One.".into())
            }
            2000 => {
                sender.send(()).unwrap();
                Ok("Two.".into())
            }
            _ => Ok(String::new()),
        });
        for samples in [1000, 3000, 2000] {
            work.hear(vec![0.1; samples]);
        }
        assert_eq!(work.finish().as_deref(), Ok("One. Two."));
    }

    #[test]
    fn silence_is_not_sent() {
        let mut work = online(|_| panic!("nothing was said"));
        work.hear(Vec::new());
        assert_eq!(work.finish().as_deref(), Ok(""));
    }

    #[test]
    fn a_piece_that_fails_is_sent_once_more() {
        let tries = Mutex::new(0);
        let mut work = online(move |_| {
            let mut tries = tries.lock().unwrap();
            *tries += 1;
            match *tries {
                1 => Err(online::Failure::NoConnection("a short break".into())),
                _ => Ok("words".into()),
            }
        });
        work.hear(vec![0.1; 1000]);
        assert_eq!(work.finish().as_deref(), Ok("words"));
    }

    #[test]
    fn no_text_with_a_hole_in_it() {
        for (failure, expected) in [
            (online::Failure::NoConnection("gone".into()), 2),
            (online::Failure::KeyRefused, 1),
            (online::Failure::TooSlow, 1),
        ] {
            let tries = Arc::new(Mutex::new(0));
            let (counted, answer) = (Arc::clone(&tries), failure.clone());
            let mut work = online(move |samples| {
                if samples == 1000 {
                    return Ok("words".into());
                }
                *counted.lock().unwrap() += 1;
                Err(answer.clone())
            });
            work.hear(vec![0.1; 1000]);
            work.hear(vec![0.1; 500]);
            assert_eq!(work.finish(), Err(Failure::Online(failure)));
            assert_eq!(*tries.lock().unwrap(), expected);
        }
    }
}
