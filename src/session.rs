//! One dictation, from opening the mic to the final text.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedSender;

use crate::audio::{MAX_LENGTH, MicEvent, Recorder};
use crate::engine::{self, Engine};
use crate::platform;
use crate::platform::delivery::{Delivery, Outcome};
use crate::listen::Listener;
use crate::meter::Level;
use crate::pill_motion::Update;
use crate::settings::Settings;
use crate::timing;
use crate::words;

/// How often new audio is looked at.
const LISTEN_INTERVAL: Duration = Duration::from_millis(100);
/// How long an opened mic may take to deliver its first samples.
const MIC_TIMEOUT: Duration = Duration::from_secs(5);
const ERROR_SHOWN: Duration = Duration::from_secs(2);
const NOTICE_SHOWN: Duration = Duration::from_millis(1500);
const SENT_TO_SETTINGS_SHOWN: Duration = Duration::from_millis(2500);

pub enum Event {
    /// The user is done talking.
    Finish,
    /// The user clicked the cross: nothing of what was said is wanted.
    Cancel,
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
///
/// `on_over` is called, with whether it worked, as soon as the text is
/// where it goes or cannot get there. What follows only shows the user how
/// it ended, and no new dictation has to wait for that.
pub fn run(
    engine: Engine,
    settings: Settings,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    pill: UnboundedSender<Update>,
    on_over: impl FnOnce(bool),
) -> bool {
    let show = |update| {
        // Fails only when the pill is already gone.
        let _ = pill.unbounded_send(update);
    };
    let result = dictate(engine, settings, level, sender, events, &show);
    on_over(result.is_ok());
    match &result {
        // The pill shows that it worked while it closes. One that does not
        // move smoothly has no sign for that, and is gone at once.
        Ok(None) => show(Update::Done),
        Ok(Some(notice)) => {
            show(Update::Notice(notice));
            std::thread::sleep(NOTICE_SHOWN);
        }
        Err(failure) => {
            eprintln!("micfloat: {}", failure.detail);
            show(Update::Failed(failure.short));
            std::thread::sleep(ERROR_SHOWN);
        }
    }
    show(Update::Close);
    result.is_ok()
}

/// Instead of a dictation, when something has to be set up first: tells the
/// user what, while the Settings open on their own, and closes the pill.
pub fn send_to_settings(pill: UnboundedSender<Update>, notice: &'static str) {
    let _ = pill.unbounded_send(Update::Notice(notice));
    std::thread::sleep(SENT_TO_SETTINGS_SHOWN);
    let _ = pill.unbounded_send(Update::Close);
}

/// Returns what the user should be told at the end, if anything. That is
/// nothing after a cancel too: the pill is on its way out by then.
fn dictate(
    engine: Engine,
    settings: Settings,
    level: Arc<Level>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    show: &impl Fn(Update),
) -> Result<Option<&'static str>, Failure> {
    let model_sender = sender.clone();
    let longest_piece = engine.longest_piece();
    let mut work = engine.start(move |error| {
        let _ = model_sender.send(Event::NoModel(error));
    });

    let no_mic = |detail: String| Failure {
        short: "No microphone",
        detail,
    };
    platform::may_record(|| show(Update::Notice("Allow the mic?"))).map_err(|detail| Failure {
        short: "Mic not allowed",
        detail,
    })?;
    let recorder = Recorder::start(level, move |event| {
        let _ = sender.send(Event::Mic(event));
    })
    .map_err(|error| no_mic(format!("could not open the microphone: {error}")))?;
    timing::mark("mic opened");
    let delivery = Delivery::prepare(settings.paste_automatically);

    let mut listener = Listener::new(recorder.sample_rate(), longest_piece);

    let mut started = false;
    let mut deadline = Instant::now() + MIC_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left.min(LISTEN_INTERVAL)) {
            Ok(Event::Finish) => break,
            Ok(Event::Cancel) => return Ok(None),
            Ok(Event::Mic(MicEvent::Started)) => {
                started = true;
                deadline = Instant::now() + MAX_LENGTH;
                show(Update::Listening);
            }
            Ok(Event::NoModel(error)) => return Err(no_model(error)),
            // Keep what was said before the mic went away.
            Ok(Event::Mic(MicEvent::Lost | MicEvent::Full)) if started => break,
            Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
            Err(RecvTimeoutError::Timeout) if started => break,
            _ => return Err(no_mic("the microphone sends no audio".into())),
        }
        for piece in listener.hear(&recorder.take()) {
            work.hear(piece);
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
        work.hear(piece);
    }
    timing::mark("last piece cut");
    let text = work.finish().map_err(|failure| match failure {
        engine::Failure::NoModel(detail) => no_model(detail),
        // Said as it is. The model on this computer does not step in: the
        // user chose who hears the recording.
        engine::Failure::Online(failure) => Failure {
            short: failure.short(),
            detail: format!("the online service gave no text: {failure}"),
        },
    })?;
    timing::mark("transcribed");
    let text = words::replace(text, &settings.words);
    // The user's words can take out all that was said.
    if text.trim().is_empty() {
        return Ok(Some("Didn't hear you"));
    }
    // A pill that shrinks away is there a moment longer than the click on
    // its cross. A text that gets ready in that moment stays where it is.
    if events.try_iter().any(|event| matches!(event, Event::Cancel)) {
        return Ok(None);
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
