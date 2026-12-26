//! Presses the paste keys in an X11 session, and tells whether the user
//! holds a modifier key. X11 lets every program do both, so nobody is asked.

use std::thread;
use std::time::{Duration, Instant};

use x11rb::protocol::xproto::{self, ConnectionExt as _, KeyButMask};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::wrapper::ConnectionExt as _;

use super::{Display, INSERT, Keymap, SHIFT};

/// The keys that Shift and Insert are on nearly every keyboard, for a
/// display that does not tell.
const USUAL_SHIFT: u8 = 50;
const USUAL_INSERT: u8 = 118;

/// The right to press keys. On X11 it only has to be taken.
pub struct Keys {
    display: Display,
    /// Shift and Insert, as the keys of this keyboard.
    paste_keys: [u8; 2],
}

impl Keys {
    pub fn open() -> Result<Self, String> {
        let display = Display::open().map_err(|error| error.to_string())?;
        let version = display.connection.xtest_get_version(2, 2);
        if version.map_err(|error| error.to_string())?.reply().is_err() {
            return Err("this X11 display does not let programs press keys (no XTEST)".into());
        }
        let keymap = Keymap::read(&display).ok();
        let key = |sign, usual| {
            let found = keymap.as_ref().and_then(|keymap| keymap.code_of(sign));
            found.unwrap_or(usual)
        };
        let paste_keys = [key(SHIFT, USUAL_SHIFT), key(INSERT, USUAL_INSERT)];
        Ok(Self {
            display,
            paste_keys,
        })
    }

    /// Presses Shift+Insert. Whatever happens, no key stays pressed.
    pub fn paste(&self) -> Result<(), String> {
        let mut result = Ok(());
        let mut pressed = Vec::new();
        for key in self.paste_keys {
            // Even a failed call may have pressed the key.
            pressed.push(key);
            result = self.key(key, true);
            if result.is_err() {
                break;
            }
        }
        for key in pressed.into_iter().rev() {
            result = result.and(self.key(key, false).or_else(|_| self.key(key, false)));
        }
        result
    }

    fn key(&self, code: u8, pressed: bool) -> Result<(), String> {
        let kind = if pressed {
            xproto::KEY_PRESS_EVENT
        } else {
            xproto::KEY_RELEASE_EVENT
        };
        let connection = &self.display.connection;
        let root = self.display.root();
        let failed = |error: &dyn std::fmt::Display| format!("could not press a key: {error}");
        connection
            .xtest_fake_input(kind, code, x11rb::CURRENT_TIME, root, 0, 0, 0)
            .map_err(|error| failed(&error))?;
        // The answer of the display is waited for, so that the key is down
        // or up when this returns.
        connection.sync().map_err(|error| failed(&error))
    }
}

/// Waits until the user holds no modifier key, which would turn the paste
/// into another shortcut. False if one is still held after `limit`.
pub fn modifiers_released(limit: Duration) -> bool {
    let Ok(display) = Display::open() else {
        return true;
    };
    let deadline = Instant::now() + limit;
    loop {
        let pointer = display.connection.query_pointer(display.root());
        let Some(pointer) = pointer.ok().and_then(|asked| asked.reply().ok()) else {
            return true;
        };
        if !holds_modifier(pointer.mask) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(15));
    }
}

/// Whether Shift, Control, Alt, Super or AltGr is down. Caps Lock and Num
/// Lock stay on between presses and do no harm, and nor do mouse buttons.
fn holds_modifier(state: KeyButMask) -> bool {
    let modifiers = KeyButMask::SHIFT
        | KeyButMask::CONTROL
        | KeyButMask::MOD1
        | KeyButMask::MOD4
        | KeyButMask::MOD5;
    u16::from(state) & u16::from(modifiers) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_and_mouse_buttons_are_not_held_modifiers() {
        assert!(!holds_modifier(KeyButMask::from(0u16)));
        assert!(!holds_modifier(KeyButMask::LOCK | KeyButMask::MOD2));
        assert!(!holds_modifier(KeyButMask::BUTTON1 | KeyButMask::BUTTON3));
        for held in [
            KeyButMask::SHIFT,
            KeyButMask::CONTROL,
            KeyButMask::MOD1,
            KeyButMask::MOD4,
            KeyButMask::MOD5,
        ] {
            assert!(holds_modifier(held));
            assert!(holds_modifier(held | KeyButMask::MOD2 | KeyButMask::BUTTON1));
        }
    }
}
