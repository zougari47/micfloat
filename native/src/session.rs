//! One dictation, from opening the mic to the final text.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedSender;

use crate::audio::{MicEvent, Recorder};
use crate::linux::delivery::{Delivery, Outcome};
use crate::linux::pill::Update;
use crate::listen::Listener;
use crate::meter::Level;
use crate::models::Kind;
use crate::settings::Settings;
use crate::timing;
use crate::transcribe::Worker;
use crate::words;

/// How often new audio is looked at.
const LISTEN_INTERVAL: Duration = Duration::from_millis(100);
const MAX_LENGTH: Duration = Duration::from_secs(5 * 60);
/// How long an opened mic may take to deliver its first samples.
const MIC_TIMEOUT: Duration = Duration::from_secs(5);
const ERROR_SHOWN: Duration = Duration::from_secs(2);
const NOTICE_SHOWN: Duration = Duration::from_millis(1500);
const NO_MODEL_SHOWN: Duration = Duration::from_millis(2500);

pub enum Event {
    /// The user is done talking.
    Finish,
    Mic(MicEvent),
    NoModel(String),
}

/// An error with the few words that fit in the pill.
struct Failure {
    short: &'static str,
    detail: String,
}

/// Runs a whole dictation, keeping the pill up to date, and closes the pill at
/// the end. Returns false after an error, which has then been shown.
pub fn run(
    model: (PathBuf, Kind),
    settings: Settings,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    pill: UnboundedSender<Update>,
) -> bool {
    let show = |update| {
        // Fails only when the pill is already gone.
        let _ = pill.unbounded_send(update);
    };
    let result = dictate(model, settings, level, sender, events, &show);
    match &result {
        Ok(None) => {}
        Ok(Some(notice)) => {
            show(Update::Notice(notice));
            std::thread::sleep(NOTICE_SHOWN);
        }
        Err(failure) => {
            eprintln!("micfloat-native: {}", failure.detail);
            show(Update::Failed(failure.short));
            std::thread::sleep(ERROR_SHOWN);
        }
    }
    show(Update::Close);
    result.is_ok()
}

/// Instead of a dictation, when there is no model to dictate with: sends the
/// user to the Settings, which open on their own, and closes the pill.
pub fn ask_for_model(pill: UnboundedSender<Update>) {
    let _ = pill.unbounded_send(Update::Notice("Choose a model"));
    std::thread::sleep(NO_MODEL_SHOWN);
    let _ = pill.unbounded_send(Update::Close);
}

/// Returns what the user should be told at the end, if anything.
fn dictate(
    (model_dir, kind): (PathBuf, Kind),
    settings: Settings,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    show: &impl Fn(Update),
) -> Result<Option<&'static str>, Failure> {
    let model_sender = sender.clone();
    let worker = Worker::start(model_dir, kind, move |error| {
        let _ = model_sender.send(Event::NoModel(error));
    });

    let no_mic = |detail: String| Failure {
        short: "No microphone",
        detail,
    };
    let recorder = Recorder::start(level, move |event| {
        let _ = sender.send(Event::Mic(event));
    })
    .map_err(|error| no_mic(format!("could not open the microphone: {error}")))?;
    timing::mark("mic opened");
    let delivery = Delivery::prepare(settings.paste_automatically);

    let mut listener = Listener::new(recorder.sample_rate());

    let mut started = false;
    let mut deadline = Instant::now() + MIC_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left.min(LISTEN_INTERVAL)) {
            Ok(Event::Finish) => break,
            Ok(Event::Mic(MicEvent::Started)) => {
                started = true;
                deadline = Instant::now() + MAX_LENGTH;
                show(Update::Listening);
            }
            Ok(Event::NoModel(error)) => return Err(no_model(error)),
            // Keep what was said before the mic went away.
            Ok(Event::Mic(MicEvent::Lost)) if started => break,
            Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
            Err(RecvTimeoutError::Timeout) if started => break,
            _ => return Err(no_mic("the microphone sends no audio".into())),
        }
        for piece in listener.hear(&recorder.take()) {
            worker.transcribe(piece);
        }
    }

    show(Update::Transcribing);
    timing::mark("recording finished");
    let mut pieces = listener.hear(&recorder.take());
    if listener.hears_speech() {
        // Closing the mic at once would cut off the last word.
        recorder.catch_up();
    }
    pieces.extend(listener.finish(&recorder.finish()));
    for piece in pieces {
        worker.transcribe(piece);
    }
    timing::mark("last piece cut");
    let text = worker.finish().map_err(no_model)?;
    timing::mark("transcribed");
    let text = words::replace(text, &settings.words);
    // The user's words can take out all that was said.
    if text.trim().is_empty() {
        return Ok(Some("Didn't hear you"));
    }

    match delivery.deliver(&text, || show(Update::Notice("Allow pasting?"))) {
        Ok(Outcome::Pasted) => Ok(None),
        Ok(Outcome::Copied) => Ok(Some("Copied")),
        Err(detail) => Err(Failure {
            short: "Could not copy",
            detail,
        }),
    }
}

fn no_model(detail: String) -> Failure {
    Failure {
        short: "No speech model",
        detail,
    }
}
