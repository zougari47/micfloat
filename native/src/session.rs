//! One dictation, from opening the mic to the final text.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedSender;

use crate::audio::{MicEvent, Recorder, Recording};
use crate::linux::delivery::{Delivery, Outcome};
use crate::linux::pill::Update;
use crate::meter::Level;
use crate::timing;
use crate::transcribe::{THREADS, Transcriber, loudest};

const MAX_LENGTH: Duration = Duration::from_secs(5 * 60);
/// How long an opened mic may take to deliver its first samples.
const MIC_TIMEOUT: Duration = Duration::from_secs(5);
const ERROR_SHOWN: Duration = Duration::from_secs(2);
const NOTICE_SHOWN: Duration = Duration::from_millis(1500);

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
/// the end. Returns false after an error, which has then been shown.
pub fn run(
    model_dir: PathBuf,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    pill: UnboundedSender<Update>,
) -> bool {
    let show = |update| {
        // Fails only when the pill is already gone.
        let _ = pill.unbounded_send(update);
    };
    let result = dictate(model_dir, level, sender, events, &show);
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

/// Returns what the user should be told at the end, if anything.
fn dictate(
    model_dir: PathBuf,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    show: &impl Fn(Update),
) -> Result<Option<&'static str>, Failure> {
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
    let delivery = Delivery::prepare();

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
    timing::mark(&describe(&recording));
    let model = match model {
        Some(model) => model,
        None => wait_for_model(&events)?,
    };
    let text = model.transcribe(&recording);
    timing::mark("transcribed");
    // The process is about to end, which frees the model faster.
    std::mem::forget(model);
    let text = match text {
        Ok(text) => text,
        Err(reason) => {
            timing::mark(&format!("no text: {reason:?}"));
            return Ok(Some("Didn't hear you"));
        }
    };

    match delivery.deliver(&text, || show(Update::Notice("Allow pasting?"))) {
        Ok(Outcome::Pasted) => Ok(None),
        Ok(Outcome::Copied) => Ok(Some("Copied")),
        Err(detail) => Err(Failure {
            short: "Could not copy",
            detail,
        }),
    }
}

fn describe(recording: &Recording) -> String {
    let rate = recording.sample_rate as usize;
    format!(
        "recorded {:.1} s, loudest 100 ms {:.1} dBFS",
        recording.samples.len() as f32 / rate as f32,
        20.0 * loudest(&recording.samples, rate).log10(),
    )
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
