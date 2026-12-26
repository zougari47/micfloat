//! The key that works in every window. A Wayland desktop gives it through
//! its portal and keeps it for the user. In an X11 session the program
//! takes it from the display itself. The helper uses this, and need not
//! know which of the two it is.

use std::os::fd::RawFd;

pub use super::shortcuts::{Closed, News, Problem};
use super::shortcuts::Shortcuts;
use super::x11::grab::Grab;
use super::desktop;

pub enum Key {
    Portal(Shortcuts),
    X11(Grab),
}

/// Whether the desktop keeps the key, asks the user about it and has the
/// window for changing it. Else the key is the one named in the settings.
pub fn desktop_keeps_it() -> bool {
    !desktop::current().is_ok_and(|desktop| desktop.keys_through_x11())
}

impl Key {
    /// Connects to whoever gives the key, and makes sure that it can.
    pub fn connect() -> Result<Self, Problem> {
        match desktop::current() {
            Ok(desktop) if desktop.keys_through_x11() => Grab::connect().map(Self::X11),
            Ok(_) => Shortcuts::connect().map(Self::Portal),
            Err(reason) => Err(Problem::Failed(reason)),
        }
    }

    /// Asks for the key. A desktop that keeps the key asks the user the
    /// first time, and `asking` is called when that happens. Else `wish`
    /// is the key that the settings name, if they name one. Returns the
    /// key as it is shown, such as "Meta+M". It is empty if there is no key
    /// now, and there is none at all if the user said no.
    pub fn bind(
        &mut self,
        wish: Option<&str>,
        asking: impl FnOnce(),
    ) -> Result<Option<String>, Problem> {
        match self {
            Self::Portal(shortcuts) => shortcuts.bind(asking),
            Self::X11(grab) => grab.bind(wish),
        }
    }

    /// Opens the desktop's own window for changing the key, where the
    /// desktop keeps the key.
    pub fn configure(&self) -> Result<(), String> {
        match self {
            Self::Portal(shortcuts) => shortcuts.configure(),
            Self::X11(_) => Err("in an X11 session the key is the one in the settings".into()),
        }
    }

    /// Becomes readable when there may be news.
    pub fn descriptor(&self) -> RawFd {
        match self {
            Self::Portal(shortcuts) => shortcuts.descriptor(),
            Self::X11(grab) => grab.descriptor(),
        }
    }

    /// The next thing that happened to the key, if there is one already.
    pub fn news(&mut self) -> Result<Option<News>, Closed> {
        match self {
            Self::Portal(shortcuts) => shortcuts.news(),
            Self::X11(grab) => grab.news(),
        }
    }
}
