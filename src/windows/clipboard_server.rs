//! On Linux a process owns the clipboard after the dictation has ended.
//! Windows keeps what was copied itself, so there is nothing to serve here:
//! `delivery` does all of it before the dictation ends.

/// Only for somebody who types the argument: nothing starts this role here.
pub fn run() {
    eprintln!("micfloat: Windows keeps the clipboard itself, so no process has to");
}
