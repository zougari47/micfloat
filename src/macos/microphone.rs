//! The permission to use the microphone.
//!
//! Without it macOS opens the microphone all the same and sends silence, with
//! no error. So a dictation asks here before it opens the microphone, and the
//! user is told what is wrong instead of getting no text.
//!
//! As with the permission to press keys, macOS asks for the program that it
//! holds responsible: the app, or the terminal that MicFloat was started from.
//! The app has to say why it wants to listen (`NSMicrophoneUsageDescription`
//! in `packaging/macos/build-app.sh`). macOS ends a program that asks and does
//! not say it.

use std::ffi::c_int;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, Bool};
use objc2_foundation::NSString;

/// How long to wait for the user's answer.
const PATIENCE: Duration = Duration::from_secs(120);

/// `AVMediaTypeAudio`, as AVMediaFormat.h writes it.
const AUDIO: &str = "soun";

const NOT_ALLOWED: &str = "macOS does not let MicFloat use the microphone. Allow it in System \
     Settings under Privacy & Security, Microphone";
const NO_ANSWER: &str = "macOS asked whether MicFloat may use the microphone, and nobody answered";

/// What macOS says, with its numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Answer {
    /// The user was never asked.
    Open,
    /// By the user, or by those who look after this Mac.
    No,
    Yes,
}

impl Answer {
    fn from(status: isize) -> Self {
        match status {
            0 => Self::Open,
            1 | 2 => Self::No,
            _ => Self::Yes,
        }
    }
}

/// Whether macOS lets this program hear the microphone. If the user was never
/// asked, macOS asks now: `on_question` is called, and this waits for the
/// answer. Not for the main thread, which has to go on.
pub fn may_record(on_question: impl Fn()) -> Result<(), String> {
    autoreleasepool(|_| {
        let Some(devices) = devices() else {
            // Then nobody can be asked, and the microphone may work anyway.
            eprintln!("micfloat: could not ask macOS about the microphone");
            return Ok(());
        };
        let audio = NSString::from_str(AUDIO);
        // SAFETY: the class has this method, which takes the name of a kind of
        // device and gives a number.
        let status: isize = unsafe { msg_send![devices, authorizationStatusForMediaType: &*audio] };
        match Answer::from(status) {
            Answer::Yes => return Ok(()),
            Answer::No => return Err(NOT_ALLOWED.into()),
            Answer::Open => on_question(),
        }
        let (tell, told) = mpsc::channel();
        let answered = RcBlock::new(move |yes: Bool| {
            // Nobody waits any more after a long time.
            let _ = tell.send(yes.as_bool());
        });
        // SAFETY: as above. macOS copies the block, and calls it on a thread
        // of its own with a yes or a no.
        let _: () = unsafe {
            msg_send![devices, requestAccessForMediaType: &*audio, completionHandler: &*answered]
        };
        match told.recv_timeout(PATIENCE) {
            Ok(true) => Ok(()),
            Ok(false) => Err(NOT_ALLOWED.into()),
            Err(_) => Err(NO_ANSWER.into()),
        }
    })
}

/// The class that knows the permission. Its framework is large, so it is only
/// loaded here and not at the start of every process.
fn devices() -> Option<&'static AnyClass> {
    const LAZY: c_int = libc::RTLD_LAZY;
    let path = c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation";
    // SAFETY: the path is a C string. The framework stays loaded.
    unsafe { libc::dlopen(path.as_ptr(), LAZY) };
    AnyClass::get("AVCaptureDevice")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_can_be_asked() {
        // It says what it says, but the class has to be there.
        assert!(devices().is_some());
    }

    #[test]
    fn only_a_no_keeps_the_microphone_closed() {
        let answers = [0, 1, 2, 3].map(Answer::from);
        assert_eq!(answers, [Answer::Open, Answer::No, Answer::No, Answer::Yes]);
    }
}
