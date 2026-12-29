//! Where the messages of the program go: to the terminal that it was started
//! from, or without one to the file of `log.rs`. An app that is started from
//! the Finder or the Dock, or at login, has no terminal.

use std::fs::{self, File};
use std::io::{self, IsTerminal};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};

use super::log;

/// Makes what this program tells go to the log file if nobody would see it
/// otherwise. Call it first of all in `main`. The terminal needs no work here,
/// unlike on Windows, from where the name is.
pub fn join_terminal() {
    let messages = io::stderr();
    if messages.is_terminal() {
        return;
    }
    let messages = messages.as_fd().try_clone_to_owned().map(File::from);
    if !messages.is_ok_and(|messages| is_kept(&messages) && !is_the_log(&messages)) {
        log::start();
    }
}

/// Whether somebody reads what is written there: it goes to a file or another
/// program, not to `/dev/null`.
fn is_kept(output: &File) -> bool {
    output.metadata().is_ok_and(|facts| {
        let kind = facts.file_type();
        kind.is_file() || kind.is_fifo() || kind.is_socket()
    })
}

/// Whether this is the log file, handed on by the program of MicFloat that
/// started this one. Then this one opens it itself, which keeps it small and
/// notes a crash.
fn is_the_log(output: &File) -> bool {
    let log = super::log_dir().and_then(|dir| fs::metadata(dir.join(log::NAME)).ok());
    let output = output.metadata().ok();
    log.zip(output).is_some_and(|(log, output)| {
        (log.dev(), log.ino()) == (output.dev(), output.ino())
    })
}

/// Makes everything that is printed as a message go to this file, until the
/// end. False if macOS refuses.
pub fn send_messages_to(file: File) -> bool {
    // SAFETY: both descriptors are open. The new one is a copy, so `file` may
    // be closed.
    unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) != -1 }
}

/// The time on the user's clock.
pub fn now() -> String {
    // SAFETY: `time` may do without its pointer. `localtime_r` only writes to
    // `now`, for which all zeros is a valid value.
    let now = unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        let mut now: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut now);
        now
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.tm_year + 1900,
        now.tm_mon + 1,
        now.tm_mday,
        now.tm_hour,
        now.tm_min,
        now.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_messages_and_nothing_does_not() {
        let program = File::open(std::env::current_exe().unwrap()).unwrap();
        assert!(is_kept(&program));
        assert!(!is_the_log(&program));
        assert!(!is_kept(&File::open("/dev/null").unwrap()));
    }

    #[test]
    fn the_time_is_written_in_full() {
        let now = now();
        assert_eq!(now.len(), "2026-01-31 08:05:09".len(), "{now}");
        assert!(now.starts_with("20"), "{now}");
    }
}
