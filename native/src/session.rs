//! One dictation, from opening the mic to the final text.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedSender;

use crate::audio::{MicEvent, Recorder};
use crate::linux::pill::Update;
use crate::meter::Level;
use crate::timing;
use crate::transcribe::{THREADS, Transcriber};

const MAX_LENGTH: Duration = Duration::from_secs(5 * 60);
/// How long an opened mic may take to deliver its first samples.
const MIC_TIMEOUT: Duration = Duration::from_secs(5);
const ERROR_SHOWN: Duration = Duration::from_secs(2);

pub enum Event {
    /// The user is done talking.
    Finish,
    Mic(MicEvent),
    Model(Result<Transcriber, String>),
}

/// An error with the few words that fit in the pill.
struct Failure {
    short: &'static str,
    detail: String,
}

/// Runs a whole dictation, keeping the pill up to date, and closes the pill at
/// the end. Returns None after an error, which has then been shown.
pub fn run(
    model_dir: PathBuf,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    pill: UnboundedSender<Update>,
) -> Option<String> {
    let show = |update| {
        // Fails only when the pill is already gone.
        let _ = pill.unbounded_send(update);
    };
    let result = dictate(model_dir, level, sender, events, &show);
    if let Err(failure) = &result {
        eprintln!("micfloat-native: {}", failure.detail);
        show(Update::Failed(failure.short.into()));
        std::thread::sleep(ERROR_SHOWN);
    }
    show(Update::Close);
    result.ok()
}

fn dictate(
    model_dir: PathBuf,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    show: &impl Fn(Update),
) -> Result<String, Failure> {
    let model_sender = sender.clone();
    std::thread::spawn(move || {
        let model = Transcriber::load(&model_dir, THREADS);
        timing::mark("model loaded");
        let _ = model_sender.send(Event::Model(model));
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

    let mut model = None;
    let mut started = false;
    let mut deadline = Instant::now() + MIC_TIMEOUT;
    loop {
        match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Event::Finish) => break,
            Ok(Event::Mic(MicEvent::Started)) => {
                started = true;
                deadline = Instant::now() + MAX_LENGTH;
                show(Update::Listening);
            }
            Ok(Event::Model(loaded)) => model = Some(loaded.map_err(no_model)?),
            // Keep what was said before the mic went away.
            Ok(Event::Mic(MicEvent::Lost)) if started => break,
            Err(RecvTimeoutError::Timeout) if started => break,
            _ => return Err(no_mic("the microphone sends no audio".into())),
        }
    }

    show(Update::Transcribing);
    timing::mark("recording finished");
    let recording = recorder.finish();
    let model = match model {
        Some(model) => model,
        None => wait_for_model(&events)?,
    };
    let text = model.transcribe(&recording);
    timing::mark("transcribed");
    // The process is about to end, which frees the model faster.
    std::mem::forget(model);
    Ok(text)
}

fn wait_for_model(events: &Receiver<Event>) -> Result<Transcriber, Failure> {
    for event in events {
        if let Event::Model(loaded) = event {
            return loaded.map_err(no_model);
        }
    }
    Err(no_model("the model never loaded".into()))
}

fn no_model(detail: String) -> Failure {
    Failure {
        short: "No speech model",
        detail,
    }
}
