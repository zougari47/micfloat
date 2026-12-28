//! The key that works in every window. A Wayland desktop gives it through
//! its portal and keeps it for the user. In an X11 session the program
//! takes it from the display itself. The helper uses this, and need not
//! know which of the two it is.

use std::os::fd::RawFd;
use std::process::Command;
use std::thread;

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

/// Whether the Settings window says that the key could not be taken while
/// the helper tries again. Here the desktop may only be slow to start.
pub const SHOWS_A_REFUSAL: bool = false;

/// Where the key is changed in a session whose desktop does not keep it.
pub const KEY_IN_SETTINGS: &str = "The key is Super+M, or the one that the line \
     key = \u{201c}Ctrl+Alt+D\u{201d} names under [shortcut] in \
     ~/.config/micfloat/settings.toml. Switch the shortcut off and on after you change it.";

/// What the Settings window says of a desktop that has no such key, of one
/// that has not answered yet, and of one that asks the user.
pub const NO_KEY: &str = "This desktop cannot give MicFloat a key that works in every window.";
pub const WAITING: &str = "Waiting for your desktop\u{2026}";
pub const ASKING: &str = "Your desktop is asking you to confirm the key. Look for its window.";

/// For desktops and users without the helper.
const WITHOUT_HELPER: &str = "You can still dictate with a key of your choice: in the system\u{2019}s \
     shortcut settings, give MicFloat\u{2019}s \u{201c}Start dictation\u{201d} a key. Press it \
     to start and again when you are done.";

/// The same for a desktop whose shortcut settings do not list what a
/// program offers, such as GNOME: there a key runs a command.
pub fn without_helper() -> String {
    if desktop::current() == Ok(desktop::Desktop::LayerShell) {
        return WITHOUT_HELPER.into();
    }
    let program = super::program().map_or_else(
        |_| "micfloat".to_owned(),
        |program| program.display().to_string(),
    );
    format!(
        "You can still dictate with a key of your choice: in the keyboard settings of your \
         desktop, add a custom shortcut that runs the command {program}. Press it to start \
         and again when you are done."
    )
}

/// For a KDE whose portal is too old to show the page itself.
pub fn open_settings() {
    match Command::new("systemsettings").arg("kcm_keys").spawn() {
        Ok(mut settings) => drop(thread::spawn(move || settings.wait())),
        Err(error) => eprintln!("micfloat: could not open the system settings: {error}"),
    }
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
