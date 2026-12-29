//! What a double click on MicFloat.app means: the Settings window.
//!
//! Finder starts the program with no arguments, as the helper does for a
//! dictation. The two are told apart by who the parent is. And when a helper
//! runs already, Finder starts nothing: for macOS that is the app, and it is
//! only told that the user wants to see it.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::OnceLock;

use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::MainThreadMarker;

use super::APP_ID;

/// Whether the user opened the app, in Finder, the Dock, Launchpad or with
/// `open`.
pub fn opened_as_app() -> bool {
    // SAFETY: the call takes nothing.
    let parent = unsafe { libc::getppid() };
    is_opened(parent, std::env::var("XPC_SERVICE_NAME").ok().as_deref())
}

/// launchd, the first process, starts what the user opens, and names it in
/// this way. A dictation has the helper as its parent, or a shell, and can have
/// the name from there.
fn is_opened(parent: i32, name: Option<&str>) -> bool {
    parent == 1
        && name
            .and_then(|name| name.strip_prefix("application."))
            .and_then(|name| name.strip_prefix(APP_ID))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The four letters that macOS uses as a number.
const fn code(letters: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*letters)
}

const CORE_EVENT: u32 = code(b"aevt");
const OPENED_AGAIN: u32 = code(b"rapp");
/// The class of the events of the loop that carry such a message.
const MESSAGE: u32 = code(b"eppc");
const NO_ERROR: i32 = 0;

type Handler = unsafe extern "C" fn(*const c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn AEInstallEventHandler(
        class: u32,
        id: u32,
        handler: Handler,
        context: *mut c_void,
        for_all_apps: u8,
    ) -> i16;
    fn AEProcessEvent(event: *mut c_void) -> i32;
    fn GetEventClass(event: *mut c_void) -> u32;
}

/// From now on the Settings window opens when the user opens the app again.
/// For the helper, which has no window that could come to the front.
pub(super) fn listen() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        // For macOS the helper is the running app, but nobody can send it a
        // message before it has said that it is ready, as every app does.
        // AppKit listens as well from then on, so the function below, which
        // takes its place, comes after it.
        if let Some(main_thread) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(main_thread);
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            // SAFETY: called once, as nothing else in the helper does it.
            unsafe { app.finishLaunching() };
        }
        // SAFETY: the function has the shape that macOS asks for, and stays as
        // long as the program. It takes no context.
        let status = unsafe {
            AEInstallEventHandler(CORE_EVENT, OPENED_AGAIN, opened_again, null_mut(), 0)
        };
        if i32::from(status) != NO_ERROR {
            eprintln!("micfloat: could not listen for the app being opened: error {status}");
        }
    });
}

/// Hands a message of another program to the function that listens for it.
/// Returns false if the event is something else.
///
/// # Safety
///
/// `event` has to be an event that came out of the loop and still lives.
pub(super) unsafe fn hand_over(event: *mut c_void) -> bool {
    // SAFETY: as the caller promises.
    unsafe {
        if GetEventClass(event) != MESSAGE {
            return false;
        }
        AEProcessEvent(event);
    }
    true
}

unsafe extern "C" fn opened_again(_: *const c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    if let Err(error) = super::open_settings("general") {
        eprintln!("micfloat: could not open the Settings: {error}");
    }
    NO_ERROR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_opened_app_shows_the_settings() {
        let finder = Some("application.com.alpha.micfloat.12345.67890");
        assert!(is_opened(1, finder));
        assert!(is_opened(1, Some("application.com.alpha.micfloat")));
        // A dictation of a helper that was started by the opened app.
        assert!(!is_opened(4711, finder));
        // From the file that starts it at login, and from a terminal.
        assert!(!is_opened(1, Some("com.alpha.micfloat.helper")));
        assert!(!is_opened(4711, Some("application.com.apple.Terminal.1.2")));
        assert!(!is_opened(1, Some("application.com.alpha.micfloatier.1.2")));
        assert!(!is_opened(1, None));
    }
}
