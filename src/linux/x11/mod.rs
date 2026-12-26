//! MicFloat through the X11 protocol: for an X11 session, and through
//! XWayland for a Wayland desktop without layer-shell. The program speaks
//! the protocol itself, so it needs no X11 library on the computer.

pub mod clipboard_server;
pub mod grab;
pub mod keys;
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

/// The numbers of two keys, as X11 names keys (keysyms).
pub const SHIFT: u32 = 0xffe1;
pub const INSERT: u32 = 0xff63;

/// Which key of the keyboard gives which sign, as the display tells it.
pub struct Keymap {
    /// The code of the first key in `signs`.
    first: u8,
    /// How many signs each key has: with Shift, with AltGr and so on.
    per_key: usize,
    signs: Vec<u32>,
}

impl Keymap {
    pub fn read(display: &Display) -> Result<Self, Failure> {
        let setup = display.connection.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let count = last.saturating_sub(first).saturating_add(1);
        let mapping = display
            .connection
            .get_keyboard_mapping(first, count)?
            .reply()?;
        Ok(Self {
            first,
            per_key: usize::from(mapping.keysyms_per_keycode),
            signs: mapping.keysyms,
        })
    }

    /// The code of the key that gives `sign`: one that gives it without
    /// Shift if there is one, and else the first that gives it at all.
    pub fn code_of(&self, sign: u32) -> Option<u8> {
        if self.per_key == 0 {
            return None;
        }
        let key_with = |column: usize| {
            self.signs
                .chunks(self.per_key)
                .position(|signs| signs.get(column) == Some(&sign))
        };
        let index = (0..self.per_key).find_map(key_with)?;
        u8::try_from(usize::from(self.first) + index).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_found_by_its_sign_and_best_without_shift() {
        // Three keys from code 38 on, each with two signs: a A, s S, and a
        // key that gives "a" only with Shift.
        let keymap = Keymap {
            first: 38,
            per_key: 2,
            signs: vec![0x61, 0x41, 0x73, 0x53, 0x31, 0x61],
        };
        assert_eq!(keymap.code_of(0x61), Some(38));
        assert_eq!(keymap.code_of(0x73), Some(39));
        assert_eq!(keymap.code_of(0x53), Some(39));
        assert_eq!(keymap.code_of(0x31), Some(40));
        assert_eq!(keymap.code_of(INSERT), None);

        let shifted_first = Keymap {
            first: 8,
            per_key: 2,
            signs: vec![0x31, 0x61, 0x61, 0x41],
        };
        assert_eq!(shifted_first.code_of(0x61), Some(9));
    }

    #[test]
    fn a_keymap_without_keys_finds_nothing() {
        let empty = Keymap {
            first: 8,
            per_key: 0,
            signs: Vec::new(),
        };
        assert_eq!(empty.code_of(SHIFT), None);
        let past_the_end = Keymap {
            first: 255,
            per_key: 1,
            signs: vec![0, SHIFT],
        };
        assert_eq!(past_the_end.code_of(SHIFT), None);
    }
}
