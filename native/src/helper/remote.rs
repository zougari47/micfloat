//! The helper as the Settings window sees it: a program that it switches on
//! and off, and whose state it shows.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use super::status::Status;
use super::{CONFIGURE, QUIT};
use crate::linux::{autostart, instance};

/// How often `watch` looks at the helper.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);
/// A helper that has just been started needs a moment to say something.
const FIRST_LOOK: Duration = Duration::from_millis(400);
/// How long a window that is being opened needs to be on the screen.
const WINDOW_FIRST: Duration = Duration::from_millis(700);

/// What is known about the helper at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub running: bool,
    /// What it last told. This can be left from a helper that has ended.
    pub status: Option<Status>,
}

impl Seen {
    fn now() -> Self {
        Self {
            running: instance::tell_helper(""),
            status: Status::read(),
        }
    }

    /// The key that the helper waits for, as the desktop writes it.
    pub fn key(&self) -> Option<&str> {
        match &self.status {
            Some(Status::Ready(key)) if self.running && !key.is_empty() => Some(key),
            _ => None,
        }
    }

    /// Whether the helper gave up because this desktop has no global keys.
    pub fn unsupported(&self) -> bool {
        !self.running && self.status == Some(Status::Unsupported)
    }
}

/// Makes the helper start with the computer, and starts it now unless it
/// runs already.
pub fn turn_on() -> io::Result<()> {
    autostart::enable()?;
    if instance::tell_helper("") {
        return Ok(());
    }
    // As a program of its own, which stays when the Settings are closed.
    let helper = Command::new(std::env::current_exe()?)
        .arg("helper")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()?;
    // Waiting for it leaves no dead process behind.
    let mut helper = helper;
    thread::spawn(move || helper.wait());
    Ok(())
}

/// Ends the helper and stops it from starting with the computer.
pub fn turn_off() -> io::Result<()> {
    let disabled = autostart::disable();
    instance::tell_helper(QUIT);
    disabled
}

/// Asks the helper to show the desktop's window for changing the key.
pub fn configure() {
    instance::tell_helper(CONFIGURE);
}

/// A running `watch`.
pub struct Watch {
    again: Sender<()>,
}

impl Watch {
    /// Call after the helper was switched on or off: what is seen of it a
    /// moment later is told even if it is the same as before.
    pub fn look_again(&self) {
        let _ = self.again.send(());
    }
}

/// Calls `on_change`, from another thread, with what is seen of the helper:
/// soon after the call, and then whenever it has changed.
///
/// With `start`, first makes sure that the helper starts with the computer
/// and runs now. A helper that has to be started is started a moment later:
/// the desktop may ask about the key then, and its question should come up
/// in front of the window that the caller is opening, not behind it.
pub fn watch(start: bool, on_change: impl Fn(Seen) + Send + 'static) -> Watch {
    let (again, asked_again) = mpsc::channel();
    thread::spawn(move || {
        if start {
            let started = autostart::enable().and_then(|()| {
                if !instance::tell_helper("") {
                    thread::sleep(WINDOW_FIRST);
                }
                turn_on()
            });
            if let Err(error) = started {
                eprintln!("micfloat-native: could not start the shortcut's helper: {error}");
            }
        }
        thread::sleep(FIRST_LOOK);
        let mut last = None;
        loop {
            let seen = Seen::now();
            if last.as_ref() != Some(&seen) {
                on_change(seen.clone());
                last = Some(seen);
            }
            match asked_again.recv_timeout(WATCH_INTERVAL) {
                Ok(()) => {
                    thread::sleep(FIRST_LOOK);
                    last = None;
                }
                Err(RecvTimeoutError::Timeout) => {}
                // Nobody is left to tell.
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    Watch { again }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(running: bool, status: Option<Status>) -> Seen {
        Seen { running, status }
    }

    #[test]
    fn the_key_is_known_only_from_a_helper_that_runs_and_has_one() {
        let ready = |key: &str| Some(Status::Ready(key.into()));
        assert_eq!(seen(true, ready("Meta+M")).key(), Some("Meta+M"));
        assert_eq!(seen(true, ready("")).key(), None);
        // Left behind by a helper that was killed.
        assert_eq!(seen(false, ready("Meta+M")).key(), None);
        assert_eq!(seen(true, Some(Status::Asking)).key(), None);
        assert_eq!(seen(true, None).key(), None);
    }

    #[test]
    fn unsupported_is_what_a_helper_that_gave_up_left_behind() {
        assert!(seen(false, Some(Status::Unsupported)).unsupported());
        // A new helper is trying again.
        assert!(!seen(true, Some(Status::Unsupported)).unsupported());
        assert!(!seen(false, None).unsupported());
    }
}
