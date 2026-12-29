//! The key that works in every window. A placeholder: a later step replaces
//! it, and keeps the names and signatures, which `src/helper/` uses.

use std::os::fd::RawFd;

// Most are never made until a later step replaces this file.
#[allow(dead_code)]
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// There is no such key here, and waiting will not change that.
    Unsupported(String),
    /// Trying again later can help.
    Failed(String),
}

/// What happened to the key.
#[allow(dead_code)]
#[derive(Debug, PartialEq)]
pub enum News {
    Down,
    Up,
    /// The user gave the shortcut another key. Empty if it has none now.
    Key(String),
    /// The key is gone: bind again.
    Lost,
}

/// Nothing will be heard of the key any more: the helper ends.
#[allow(dead_code)]
#[derive(Debug)]
pub struct Closed;

/// There is none yet, so nobody can have one.
pub enum Key {}

/// Whether the system keeps the key, asks the user about it and has the
/// window for changing it. Else the key is the one named in the settings.
pub fn desktop_keeps_it() -> bool {
    false
}

/// Whether the Settings window says that the key could not be taken while
/// the helper tries again.
pub const SHOWS_A_REFUSAL: bool = true;

/// Where the key is changed.
pub const KEY_IN_SETTINGS: &str = "The shortcut does not work on a Mac yet.";

/// What the Settings window says when there can be no key, and before macOS
/// has answered. macOS asks the user nothing.
pub const NO_KEY: &str = "MicFloat cannot take a key on a Mac yet.";
pub const WAITING: &str = "Waiting for macOS\u{2026}";
pub const ASKING: &str = WAITING;

/// For users without the helper.
pub fn without_helper() -> String {
    "This version for the Mac is not finished: it has no shortcut and cannot dictate yet.".into()
}

/// macOS has no page for the keys of programs.
pub fn open_settings() {
    eprintln!("micfloat: macOS has no settings for the keys of programs");
}

impl Key {
    /// Makes sure that there can be a key.
    pub fn connect() -> Result<Self, Problem> {
        Err(Problem::Unsupported("not on macOS yet".into()))
    }

    /// Asks for the key. `wish` is the key that the settings name, if they
    /// name one, and `asking` is called when the user is asked. Returns the
    /// key as it is shown. It is empty if there is no key now, and there is
    /// none at all if the user said no.
    pub fn bind(
        &mut self,
        _wish: Option<&str>,
        _asking: impl FnOnce(),
    ) -> Result<Option<String>, Problem> {
        match *self {}
    }

    /// Opens the system's own window for changing the key, if it has one.
    pub fn configure(&self) -> Result<(), String> {
        match *self {}
    }

    /// Can be read when there may be news.
    pub fn descriptor(&self) -> RawFd {
        match *self {}
    }

    /// The next thing that happened to the key, if there is one already.
    pub fn news(&mut self) -> Result<Option<News>, Closed> {
        match *self {}
    }
}
