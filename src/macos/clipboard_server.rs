//! On Linux a process owns the clipboard after the dictation has ended.
//! macOS keeps what was copied itself, so there is nothing to serve here.

/// Only for somebody who types the argument: nothing starts this role here.
pub fn run() {
    eprintln!("micfloat: macOS keeps the clipboard itself, so no process has to");
}
