//! Brings the dictated text to the app the user is working in.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use super::clipboard::Clipboard;
use super::keyboard::{self, Keyboard};
use crate::timing;

/// How long the portal may take before the user is told that the desktop is
/// waiting for an answer.
const PORTAL_TIMEOUT: Duration = Duration::from_millis(700);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// Lets the focus return to the app after the desktop's question is closed.
const FOCUS_RETURN: Duration = Duration::from_millis(400);
const MODIFIER_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum Outcome {
    /// The app has read the text.
    Pasted,
    /// The text waits on the clipboard.
    Copied,
}

/// Everything a paste needs, set up while the user is still talking.
pub struct Delivery {
    clipboard: Result<Clipboard, String>,
    /// Absent when the user wants the text copied only.
    keyboard: Option<Receiver<Result<Keyboard, String>>>,
}

impl Delivery {
    /// Without `paste` the desktop is never asked for the right to press keys.
    pub fn prepare(paste: bool) -> Self {
        let keyboard = paste.then(|| {
            let (sender, keyboard) = mpsc::channel();
            thread::spawn(move || {
                let opened = Keyboard::open();
                timing::mark("paste permission answered");
                let _ = sender.send(opened);
            });
            keyboard
        });
        Self {
            clipboard: Clipboard::open(),
            keyboard,
        }
    }

    /// Pastes the text or, if that is not possible or not wanted, leaves it on
    /// the clipboard. `on_question` is called when the desktop first has to ask
    /// the user.
    pub fn deliver(mut self, text: &str, on_question: impl Fn()) -> Result<Outcome, String> {
        if let Some(keyboard) = self.keyboard.take() {
            match self.paste(text, &keyboard, on_question) {
                Ok(true) => return Ok(Outcome::Pasted),
                Ok(false) => return Ok(Outcome::Copied),
                Err(reason) => eprintln!("micfloat-native: copied instead of pasted: {reason}"),
            }
        }
        let copied = self
            .clipboard
            .and_then(|mut clipboard| clipboard.copy(text));
        // The words must not get lost because of a broken clipboard process.
        copied.or_else(|_| Clipboard::open()?.copy(text))?;
        Ok(Outcome::Copied)
    }

    /// Returns false if no app read the text, which then stays on the clipboard.
    fn paste(
        &mut self,
        text: &str,
        keyboard: &Receiver<Result<Keyboard, String>>,
        on_question: impl Fn(),
    ) -> Result<bool, String> {
        let clipboard = self.clipboard.as_mut().map_err(|error| error.clone())?;
        let keyboard = match keyboard.recv_timeout(PORTAL_TIMEOUT) {
            Err(RecvTimeoutError::Timeout) => {
                on_question();
                let answer = keyboard.recv_timeout(ANSWER_TIMEOUT);
                thread::sleep(FOCUS_RETURN);
                answer
            }
            answer => answer,
        }
        .map_err(|_| "the desktop portal did not answer")??;

        if !keyboard::modifiers_released(MODIFIER_TIMEOUT) {
            return Err("a modifier key is still pressed".into());
        }
        clipboard.offer_for_paste(text)?;
        clipboard.typing()?;
        keyboard.paste()?;
        timing::mark("paste keys sent");
        let read = clipboard.was_read()?;
        timing::mark(if read {
            "text read by the app"
        } else {
            "text not read by any app"
        });
        Ok(read)
    }
}
