//! Brings the dictated text to the app the user is working in.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;

use super::clipboard::Clipboard;
use super::event_loop::on_main_thread;
use super::{keyboard, layout};
use crate::timing;

/// How long the user may still hold keys. After that the text is pasted
/// anyway: the keys say themselves that only Command is held.
const MODIFIER_TIMEOUT: Duration = Duration::from_secs(1);
/// How long an app may take to read the text after the keys.
const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// How often the main thread looks for the outcome while it waits.
const LOOK: Duration = Duration::from_millis(10);

/// Where the text went.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The app has read the text.
    Pasted,
    /// The text waits on the clipboard.
    Copied,
}

pub struct Delivery {
    /// False when the user wants the text copied only.
    paste: bool,
}

impl Delivery {
    /// Gets ready while the user still talks. `paste` is false when the user
    /// wants the text copied only.
    pub fn prepare(paste: bool) -> Self {
        if paste {
            layout::learn_paste_key();
        }
        Self { paste }
    }

    /// Pastes the text or, if that is not possible or not wanted, leaves it on
    /// the clipboard. `on_question` is called when macOS asks the user for the
    /// permission to press keys. The text is copied then: the answer takes a
    /// visit to System Settings, and is there for the next dictation.
    ///
    /// This returns as soon as the outcome is known. What the user had copied
    /// comes back a moment later: `keyboard::settle` waits for that.
    pub fn deliver(self, text: &str, on_question: impl Fn()) -> Result<Outcome, String> {
        let allowed = self.paste.then(|| keyboard::may_press(on_question));
        let text = text.to_owned();
        let (tell, outcome) = mpsc::channel();
        thread::Builder::new()
            .name("paste".into())
            .spawn(move || {
                let _busy = keyboard::busy();
                autoreleasepool(|_| {
                    hand_over(&text, allowed, |outcome| drop(tell.send(outcome)));
                });
            })
            .map_err(|error| error.to_string())?;
        wait_for_outcome(&outcome)
    }
}

/// `allowed` says whether keys can be pressed, and is missing if the text shall
/// only be copied.
fn hand_over(
    text: &str,
    allowed: Option<Result<(), String>>,
    tell: impl Fn(Result<Outcome, String>),
) {
    let mut clipboard = Clipboard::open();
    if let Some(allowed) = allowed {
        match allowed.and_then(|()| paste(&mut clipboard, text)) {
            Ok(Some(keys)) => {
                tell(Ok(Outcome::Pasted));
                if let Err(reason) = clipboard.put_back(keys) {
                    eprintln!("micfloat: the old clipboard is lost: {reason}");
                }
                return;
            }
            Ok(None) => {}
            Err(reason) => eprintln!("micfloat: copied instead of pasted: {reason}"),
        }
    }
    tell(clipboard.copy(text).map(|()| Outcome::Copied));
}

/// Returns when the keys were pressed, and nothing if no app read the text.
fn paste(clipboard: &mut Clipboard, text: &str) -> Result<Option<Instant>, String> {
    keyboard::wait_for_modifiers(MODIFIER_TIMEOUT);
    clipboard.offer_for_paste(text)?;
    let keys = Instant::now();
    keyboard::paste()?;
    timing::mark("paste keys sent");
    let read = clipboard.was_read(keys, READ_TIMEOUT);
    timing::mark(if read {
        "text read by the app"
    } else {
        "text not read by any app"
    });
    Ok(read.then_some(keys))
}

fn wait_for_outcome(outcome: &Receiver<Result<Outcome, String>>) -> Result<Outcome, String> {
    let broken = || Err("the paste broke off".into());
    if !on_main_thread() {
        return outcome.recv().unwrap_or_else(|_| broken());
    }
    loop {
        match outcome.try_recv() {
            Ok(outcome) => return outcome,
            Err(TryRecvError::Disconnected) => return broken(),
            // macOS may ask this thread for the promised text.
            Err(TryRecvError::Empty) => keyboard::pause(LOOK),
        }
    }
}

// The whole way, with real keys into a window, is in `tests/macos.rs`. A test
// of `deliver` in here would use the clipboard of the user.
