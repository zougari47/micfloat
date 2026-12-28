//! Brings the dictated text to the app the user is working in.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::clipboard::Clipboard;
use super::keyboard;
use crate::timing;

/// How long the user may still hold keys. What is held then is lifted for
/// them.
const MODIFIER_TIMEOUT: Duration = Duration::from_secs(1);
/// How long an app may take to read the text after the keys.
const READ_TIMEOUT: Duration = Duration::from_secs(2);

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
    /// Windows asks the user nothing, and there is nothing to set up that
    /// takes long.
    pub fn prepare(paste: bool) -> Self {
        Self { paste }
    }

    /// Pastes the text or, if that is not possible or not wanted, leaves it on
    /// the clipboard. `_on_question` is for systems that ask the user first.
    ///
    /// This returns as soon as the outcome is known. What the user had copied
    /// comes back a moment later: `keyboard::settle` waits for that.
    pub fn deliver(self, text: &str, _on_question: impl Fn()) -> Result<Outcome, String> {
        let text = text.to_owned();
        let (tell, outcome) = mpsc::channel();
        thread::Builder::new()
            .name("paste".into())
            .spawn(move || {
                let _busy = keyboard::busy();
                let tell = |outcome| drop(tell.send(outcome));
                let mut clipboard = match Clipboard::open() {
                    Ok(clipboard) => clipboard,
                    Err(reason) => return tell(Err(reason)),
                };
                if self.paste {
                    match paste(&mut clipboard, &text) {
                        Ok(true) => {
                            tell(Ok(Outcome::Pasted));
                            if let Err(reason) = clipboard.put_back() {
                                eprintln!("micfloat: the old clipboard is lost: {reason}");
                            }
                            return;
                        }
                        Ok(false) => {}
                        Err(reason) => eprintln!("micfloat: copied instead of pasted: {reason}"),
                    }
                }
                tell(clipboard.copy(&text).map(|()| Outcome::Copied));
            })
            .map_err(|error| error.to_string())?;
        outcome.recv().unwrap_or_else(|_| Err("the paste broke off".into()))
    }
}

/// Returns false if no app read the text.
fn paste(clipboard: &mut Clipboard, text: &str) -> Result<bool, String> {
    keyboard::wait_for_modifiers(MODIFIER_TIMEOUT);
    keyboard::window_takes_keys()?;
    clipboard.offer_for_paste(text)?;
    keyboard::paste()?;
    timing::mark("paste keys sent");
    let read = clipboard.was_read(READ_TIMEOUT);
    timing::mark(if read {
        "text read by the app"
    } else {
        "text not read by any app"
    });
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::clipboard::text_on_the_clipboard;
    use crate::platform::wide;
    use std::ptr::{null, null_mut};
    use std::time::Instant;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, GetWindowTextW, MSG,
        PM_REMOVE, PeekMessageW, SetForegroundWindow, TranslateMessage, WS_OVERLAPPEDWINDOW,
        WS_VISIBLE,
    };

    #[test]
    fn a_text_that_shall_not_be_pasted_is_copied() {
        let _alone = keyboard::alone();
        let outcome = Delivery::prepare(false).deliver("only copied", || ());
        assert_eq!(outcome, Ok(Outcome::Copied));
        drop(keyboard::busy());
        assert_eq!(text_on_the_clipboard().as_deref(), Some("only copied"));
    }

    /// The whole way: real keys into a real window of Windows.
    #[test]
    fn a_text_is_pasted_into_the_window_in_front() {
        let _alone = keyboard::alone();
        Delivery::prepare(false).deliver("from before", || ()).unwrap();
        let class = wide("EDIT");
        // SAFETY: the name ends in a zero, and the rest may be missing. The
        // window belongs to this thread.
        let window = unsafe {
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                300,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            SetForegroundWindow(window);
            SetFocus(window);
            window
        };
        let work = |until: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut message = MSG::default();
            while !until() && Instant::now() < deadline {
                // SAFETY: `message` is there to be written to.
                unsafe {
                    while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        };
        // SAFETY: the call takes nothing.
        let in_front = || unsafe { GetForegroundWindow() } == window;
        work(&in_front);
        assert!(in_front(), "the window did not come to the front");
        let app = thread::spawn(|| Delivery::prepare(true).deliver("dictated", || ()));
        work(&|| app.is_finished());
        assert_eq!(app.join().unwrap(), Ok(Outcome::Pasted));
        let mut shown = [0; 64];
        // SAFETY: the pointer and the length are those of the buffer, and the
        // window is still there.
        let length = unsafe {
            let length = GetWindowTextW(window, shown.as_mut_ptr(), shown.len() as i32);
            DestroyWindow(window);
            length
        };
        assert_eq!(String::from_utf16_lossy(&shown[..length as usize]), "dictated");
        drop(keyboard::busy());
        assert_eq!(text_on_the_clipboard().as_deref(), Some("from before"));
    }
}
