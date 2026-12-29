//! Presses the paste keys, and finds out whether macOS will let it.
//!
//! macOS lets a program press keys only when the user has allowed it, under
//! Accessibility. The permission belongs to the program that macOS holds
//! responsible, and a dictation is started by another program:
//!
//! - From the app, or at login by launchd, it is the app or the program file
//!   that was started there. The helper and each dictation count as that one.
//! - From a terminal it is the terminal. The user would allow the terminal to
//!   press keys, not this program.
//!
//! This is how Apple describes it for the microphone, and how programs of this
//! kind behave. Nobody has tried it with this program on a real Mac yet. macOS
//! knows a program by its signature. One that is not signed by a known
//! developer is a new program after each update, and has to be allowed again.

use std::ffi::c_void;
use std::fs;
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGPreflightPostEventAccess,
};

use super::event_loop::{self, on_main_thread};
use super::layout;

/// Held while a text is pasted and the old clipboard is not back yet.
static BUSY: Mutex<()> = Mutex::new(());
/// Whether `settle` has been through.
static SETTLED: Mutex<bool> = Mutex::new(false);
/// Whether there was ever such work in this process.
static WORKED: AtomicBool = AtomicBool::new(false);

/// How long the end of the process waits: longer than a paste into an app
/// that does not read it.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(4);
const SETTLE_STEP: Duration = Duration::from_millis(5);
/// How often to look whether the user still holds a key.
const LOOK: Duration = Duration::from_millis(15);

/// What the user may still hold from the key of the dictation.
const MODIFIERS: CGEventFlags = CGEventFlags(
    CGEventFlags::MaskShift.0
        | CGEventFlags::MaskControl.0
        | CGEventFlags::MaskAlternate.0
        | CGEventFlags::MaskCommand.0,
);
/// Command, and that it is the left one. Some apps look at that.
const COMMAND: CGEventFlags = CGEventFlags(CGEventFlags::MaskCommand.0 | 0x8);

// From AXUIElement.h.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
}

// From CarbonEventsCore.h.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// Work that the end of the process must not interrupt.
pub(super) fn busy() -> MutexGuard<'static, ()> {
    WORKED.store(true, Ordering::Relaxed);
    BUSY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `settle` may have something to wait for. It never has in the
/// helper, which ends in a signal handler: only this may be called there.
pub(super) fn has_worked() -> bool {
    WORKED.load(Ordering::Relaxed)
}

/// Call before ending the process early. Waits a moment for work that should
/// not be interrupted, and keeps new work from starting.
pub fn settle() {
    let mut settled = SETTLED.lock().unwrap_or_else(PoisonError::into_inner);
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    while !*settled {
        match BUSY.try_lock() {
            Ok(guard) => mem::forget(guard),
            Err(TryLockError::Poisoned(guard)) => mem::forget(guard),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                pause(SETTLE_STEP);
                continue;
            }
            Err(TryLockError::WouldBlock) => {}
        }
        *settled = true;
    }
}

/// Sleeps for a moment. macOS may ask the main thread for the promised text,
/// so that one keeps answering.
pub(super) fn pause(time: Duration) {
    if on_main_thread() {
        event_loop::turn(time);
    } else {
        thread::sleep(time);
    }
}

/// Waits until the user holds no modifier key, for at most `patience`.
pub(super) fn wait_for_modifiers(patience: Duration) {
    let deadline = Instant::now() + patience;
    while modifiers_are_held() && Instant::now() < deadline {
        thread::sleep(LOOK);
    }
}

fn modifiers_are_held() -> bool {
    let held = CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState);
    held.0 & MODIFIERS.0 != 0
}

/// Presses Command+V. Only V goes down: the event itself says that Command is
/// held, and only Command, whatever the user still holds.
pub(super) fn paste() -> Result<(), String> {
    press(layout::paste_key(), COMMAND)
}

fn press(code: u16, flags: CGEventFlags) -> Result<(), String> {
    let source = CGEventSource::new(CGEventSourceStateID::Private);
    // Else macOS ignores the real keyboard for a quarter of a second.
    CGEventSource::set_local_events_suppression_interval(source.as_deref(), 0.0);
    let stroke = |down| CGEvent::new_keyboard_event(source.as_deref(), code, down);
    // Both are made first, so that no key can stay down.
    let (Some(down), Some(up)) = (stroke(true), stroke(false)) else {
        return Err("macOS did not make the keys".into());
    };
    for event in [down, up] {
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&event));
    }
    Ok(())
}

/// What the program does about the permission to press keys.
#[derive(Debug, PartialEq)]
enum Step {
    Press,
    /// macOS shows its question.
    Ask,
    /// The user has seen the question and has not said yes.
    Leave,
}

fn next_step(allowed: bool, asked: bool) -> Step {
    match (allowed, asked) {
        (true, _) => Step::Press,
        (false, false) => Step::Ask,
        (false, true) => Step::Leave,
    }
}

/// Whether macOS takes keys from this program now. Asks the user for it once:
/// `on_question` is called then. The answer is given in System Settings, which
/// takes the keyboard away from the app, so nobody waits for it here.
pub(super) fn may_press(on_question: impl Fn()) -> Result<(), String> {
    let asked = asked_file();
    let was_asked = asked.as_ref().is_some_and(|file| file.exists());
    match next_step(is_allowed(false), was_asked) {
        Step::Press => {
            // Should the permission get lost, the question comes once more.
            if let Some(asked) = asked.filter(|_| was_asked) {
                let _ = fs::remove_file(asked);
            }
        }
        Step::Ask => {
            on_question();
            is_allowed(true);
            if let Some(asked) = asked {
                let noted = asked.parent().map_or(Ok(()), fs::create_dir_all);
                if let Err(error) = noted.and_then(|()| fs::write(&asked, "")) {
                    eprintln!("micfloat: could not note that you were asked: {error}");
                }
            }
            return Err(NOT_ALLOWED.into());
        }
        Step::Leave => return Err(NOT_ALLOWED.into()),
    }
    // SAFETY: the call takes nothing.
    if unsafe { IsSecureEventInputEnabled() } != 0 {
        return Err(SECURE_INPUT.into());
    }
    Ok(())
}

const NOT_ALLOWED: &str = "macOS does not let MicFloat press keys. Allow it in System Settings \
     under Privacy & Security, Accessibility. If it is on there already, remove it from the \
     list and add it again";
const SECURE_INPUT: &str = "an app keeps the keyboard to itself, as password fields do";

/// Notes that the user has seen the question of macOS.
fn asked_file() -> Option<PathBuf> {
    Some(super::config_dir()?.join("micfloat/paste-question"))
}

/// Whether the user has allowed it. With `ask`, macOS shows its question if
/// not.
pub(super) fn is_allowed(ask: bool) -> bool {
    // SAFETY: the name is set by the system and never changes. The dictionary
    // lives through the call.
    let trusted = unsafe {
        let answer = CFBoolean::new(ask);
        let options = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[answer]);
        let options: *const CFDictionary<CFString, CFBoolean> = &*options;
        AXIsProcessTrustedWithOptions(options.cast()) != 0
    };
    trusted || CGPreflightPostEventAccess()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_is_asked_once() {
        assert_eq!(next_step(false, false), Step::Ask);
        assert_eq!(next_step(false, true), Step::Leave);
        for asked in [false, true] {
            assert_eq!(next_step(true, asked), Step::Press);
        }
    }

    #[test]
    fn only_command_is_held_for_the_paste() {
        assert_eq!(COMMAND.0 & MODIFIERS.0, CGEventFlags::MaskCommand.0);
    }

    #[test]
    fn a_wait_for_modifiers_ends() {
        let start = Instant::now();
        wait_for_modifiers(Duration::from_millis(50));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
