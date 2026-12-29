//! The log file: where messages go when there is no terminal to print them in,
//! which is how MicFloat runs from the Start menu, at login and for a
//! dictation.
//!
//! The file never holds what the user says, nor their key. The messages of
//! the program have neither in them, and of a crash only the place is noted:
//! the words of a crash can quote the text that the program worked on.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::io::IntoRawHandle;
use std::panic::PanicHookInfo;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// The names of the files, next to the speech models.
const NAME: &str = "micfloat.log";
const OLD_NAME: &str = "micfloat.old.log";
/// How many bytes the file may have when a program starts. With more, it
/// becomes the old one, and a new one begins.
const LARGE: u64 = 256 * 1024;

static IS_ON: AtomicBool = AtomicBool::new(false);

/// Whether the messages of this program go to the log file.
pub fn is_on() -> bool {
    IS_ON.load(Ordering::Relaxed)
}

/// Sends all messages of this program to the log file from now on. Without a
/// place for the file they are lost, which is no reason to stop.
pub fn start() {
    let Some(dir) = super::data_dir() else { return };
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let begin = || {
        let mut log = open(&dir.join("micfloat"), LARGE)?;
        let version = env!("CARGO_PKG_VERSION");
        writeln!(log, "--- {} MicFloat {version}, {}", now(), role(&arguments))?;
        io::Result::Ok(log)
    };
    let Ok(log) = begin() else { return };
    // SAFETY: the handle is open, and stays so until the end.
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, log.into_raw_handle()) } == 0 {
        return;
    }
    IS_ON.store(true, Ordering::Relaxed);
    std::panic::set_hook(Box::new(|crash| eprintln!("micfloat: {}", place(crash))));
}

/// Opens the log file in `dir` for adding to it.
///
/// Other programs of MicFloat may have it open at this moment, and the helper
/// has it open for days. So a large file is copied and emptied, not renamed:
/// all of them go on writing to the file that is read first.
fn open(dir: &Path, large: u64) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let path = dir.join(NAME);
    if fs::metadata(&path).is_ok_and(|facts| facts.len() > large) {
        // Emptied also if the copy fails: the limit comes first.
        let _ = fs::copy(&path, dir.join(OLD_NAME));
        OpenOptions::new().write(true).open(&path)?.set_len(0)?;
    }
    OpenOptions::new().append(true).create(true).open(&path)
}

/// What this program was started for, in words of our own: arguments can be
/// anything, such as the name of a recording.
fn role(arguments: &[String]) -> &'static str {
    match arguments.first().map(String::as_str) {
        None => "dictation",
        Some("settings") => "settings",
        Some("helper") if arguments.len() == 1 => "helper",
        Some("helper") => "word to the helper",
        Some(_) => "other",
    }
}

/// The time on the user's clock.
fn now() -> String {
    let mut now = SYSTEMTIME::default();
    // SAFETY: the call only writes to `now`.
    unsafe { GetLocalTime(&mut now) };
    let SYSTEMTIME { wYear, wMonth, wDay, wHour, wMinute, wSecond, .. } = now;
    format!("{wYear}-{wMonth:02}-{wDay:02} {wHour:02}:{wMinute:02}:{wSecond:02}")
}

/// Where the program crashed. The reason only if it is a fixed text of the
/// source: one that was put together while running can hold anything.
fn place(crash: &PanicHookInfo) -> String {
    let place = crash
        .location()
        .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
    match crash.payload().downcast_ref::<&'static str>() {
        Some(reason) => format!("crashed at {place}: {reason}"),
        None => format!("crashed at {place}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_log_becomes_the_old_one_under_a_program_that_has_it_open() {
        let dir = std::env::temp_dir().join(format!("micfloat-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let read = |name| fs::read_to_string(dir.join(name)).unwrap();
        let mut helper = open(&dir, 10).unwrap();
        writeln!(helper, "first").unwrap();
        // Small enough to go on.
        let mut dictation = open(&dir, 10).unwrap();
        writeln!(dictation, "second").unwrap();
        assert_eq!(read(NAME), "first\nsecond\n");
        let mut next = open(&dir, 10).unwrap();
        writeln!(next, "third").unwrap();
        writeln!(helper, "4").unwrap();
        assert_eq!(read(OLD_NAME), "first\nsecond\n");
        assert_eq!(read(NAME), "third\n4\n");
        // There is only ever one old file.
        writeln!(helper, "5 and more").unwrap();
        open(&dir, 10).unwrap();
        assert_eq!(read(OLD_NAME), "third\n4\n5 and more\n");
        assert_eq!(read(NAME), "");
        drop((helper, dictation, next));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_role_is_named_without_the_arguments() {
        let role = |arguments: &[&str]| {
            super::role(&arguments.iter().map(|&word| word.to_owned()).collect::<Vec<_>>())
        };
        assert_eq!(role(&[]), "dictation");
        assert_eq!(role(&["settings", "private"]), "settings");
        assert_eq!(role(&["helper"]), "helper");
        assert_eq!(role(&["helper", "stop"]), "word to the helper");
        assert_eq!(role(&["transcribe", "private.wav"]), "other");
    }

    #[test]
    fn a_crash_is_noted_without_the_text_it_may_quote() {
        use std::sync::{Arc, Mutex};
        let noted = Arc::new(Mutex::new(Vec::new()));
        let before = std::panic::take_hook();
        {
            // Other tests may crash meanwhile, in threads of other names.
            let noted = noted.clone();
            std::panic::set_hook(Box::new(move |crash| {
                if std::thread::current().name() == Some("crashes") {
                    noted.lock().unwrap().push(place(crash));
                }
            }));
        }
        let said = String::from("private words");
        let crashes: [Box<dyn FnOnce() + Send>; 3] = [
            Box::new(|| panic!("a fixed reason")),
            Box::new(|| panic!("no place for {}", String::from("private words"))),
            Box::new(move || drop(said.parse::<u8>().map_err(|_| said).unwrap())),
        ];
        for crash in crashes {
            let thread = std::thread::Builder::new().name("crashes".into());
            assert!(thread.spawn(crash).unwrap().join().is_err());
        }
        std::panic::set_hook(before);
        let noted = noted.lock().unwrap();
        assert_eq!(noted.len(), 3);
        assert!(noted[0].contains("log.rs") && noted[0].ends_with(": a fixed reason"));
        assert!(noted.iter().all(|crash| !crash.contains("private")), "{noted:?}");
    }
}
