//! MicFloat through the X11 protocol: for an X11 session, and through
//! XWayland for a Wayland desktop without layer-shell. The program speaks
//! the protocol itself, so it needs no X11 library on the computer.

pub mod clipboard_server;
pub mod pill;

use std::error::Error;
use std::os::fd::{AsRawFd, RawFd};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, ConnectionExt as _, Screen, Window};
use x11rb::rust_connection::RustConnection;

/// Whatever went wrong while talking to the display.
pub type Failure = Box<dyn Error>;

/// A connection to the X11 display that `DISPLAY` names.
pub struct Display {
    pub connection: RustConnection,
    screen: usize,
}

impl Display {
    pub fn open() -> Result<Self, Failure> {
        let (connection, screen) = RustConnection::connect(None)
            .map_err(|error| format!("could not reach the X11 display: {error}"))?;
        Ok(Self { connection, screen })
    }

    pub fn screen(&self) -> &Screen {
        &self.connection.setup().roots[self.screen]
    }

    pub fn screen_number(&self) -> usize {
        self.screen
    }

    /// The window that is the whole screen.
    pub fn root(&self) -> Window {
        self.screen().root
    }

    /// Becomes readable when the display has sent something.
    pub fn descriptor(&self) -> RawFd {
        self.connection.stream().as_raw_fd()
    }

    /// The number that the display gives to a name.
    pub fn atom(&self, name: &str) -> Result<Atom, Failure> {
        Ok(self
            .connection
            .intern_atom(false, name.as_bytes())?
            .reply()?
            .atom)
    }
}
