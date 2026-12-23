//! The key that works in every window, in an X11 session. X11 lets a
//! program take a key for itself: from then on the display tells this
//! program, and nobody else, when the key goes down and up.

use std::collections::VecDeque;
use std::os::fd::RawFd;

use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, Mapping, ModMask};
use x11rb::wrapper::ConnectionExt as _;

use super::{Display, Keymap};
use crate::linux::shortcuts::{Closed, News, Problem};

/// The key of a user who has named none.
const USUAL_KEY: &str = "Super+M";

const SHIFT: u16 = 1 << 0;
const CAPS_LOCK: u16 = 1 << 1;
const CONTROL: u16 = 1 << 2;
const ALT: u16 = 1 << 3;
const NUM_LOCK: u16 = 1 << 4;
const SUPER: u16 = 1 << 6;

/// A key is taken together with the modifiers that are down. Caps Lock and
/// Num Lock count as down while they are on, so the key is taken four
/// times: with neither, with each and with both.
const LOCKS: [u16; 4] = [0, CAPS_LOCK, NUM_LOCK, CAPS_LOCK | NUM_LOCK];

/// The modifiers by the names that users write, in the order in which a
/// key is shown.
const MODIFIERS: [(u16, &[&str]); 4] = [
    (CONTROL, &["ctrl", "control"]),
    (ALT, &["alt"]),
    (SHIFT, &["shift"]),
    (SUPER, &["super", "meta", "win", "logo"]),
];

/// The keys that have a name, with their numbers in X11 (keysyms).
const NAMED: [(&str, u32); 18] = [
    ("Space", 0x20),
    ("Tab", 0xff09),
    ("Return", 0xff0d),
    ("Escape", 0xff1b),
    ("Pause", 0xff13),
    ("ScrollLock", 0xff14),
    ("Home", 0xff50),
    ("Left", 0xff51),
    ("Up", 0xff52),
    ("Right", 0xff53),
    ("Down", 0xff54),
    ("PageUp", 0xff55),
    ("PageDown", 0xff56),
    ("End", 0xff57),
    ("Print", 0xff61),
    ("Insert", 0xff63),
    ("Menu", 0xff67),
    ("Delete", 0xffff),
];
const F1: u32 = 0xffbe;

pub struct Grab {
    display: Display,
    /// The key that is taken now.
    taken: Option<Taken>,
    /// What the key did and `news` has not told yet.
    strokes: VecDeque<Stroke>,
    /// Whether the key is down, as far as `news` has told.
    held: bool,
    /// The keyboard has changed, and the key may be another one now.
    changed: bool,
}

/// A key that the display gives to this program.
struct Taken {
    /// The key of the keyboard.
    code: u8,
    /// The modifiers that go with it.
    modifiers: u16,
    /// What the key is, whichever key of the keyboard that is.
    sign: u32,
}

impl Grab {
    pub fn connect() -> Result<Self, Problem> {
        let display = Display::open().map_err(|error| Problem::Failed(error.to_string()))?;
        Ok(Self {
            display,
            taken: None,
            strokes: VecDeque::new(),
            held: false,
            changed: false,
        })
    }

    /// Takes the key that `wish` names, such as "Ctrl+Alt+D", or Super+M
    /// without a wish. Returns the key as it is shown. It is empty if the
    /// key cannot be taken: stderr says why.
    pub fn bind(&mut self, wish: Option<&str>) -> Result<Option<String>, Problem> {
        let failed = |error: &dyn std::fmt::Display| Problem::Failed(error.to_string());
        self.release();
        let wish = wish.unwrap_or(USUAL_KEY);
        let Some(chord) = Chord::parse(wish) else {
            eprintln!("micfloat: {wish:?} in the settings is not a key that MicFloat can take");
            return Ok(Some(String::new()));
        };
        let keymap = Keymap::read(&self.display).map_err(|error| failed(&error))?;
        let Some(code) = keymap.code_of(chord.sign) else {
            eprintln!("micfloat: this keyboard has no key for {}", chord.name());
            return Ok(Some(String::new()));
        };
        let connection = &self.display.connection;
        let root = self.display.root();
        // Remembered before it is whole, so that a part is let go as well.
        self.taken = Some(Taken {
            code,
            modifiers: chord.modifiers,
            sign: chord.sign,
        });
        for locks in LOCKS {
            let modifiers = ModMask::from(chord.modifiers | locks);
            let taken = connection
                .grab_key(false, root, modifiers, code, GrabMode::ASYNC, GrabMode::ASYNC)
                .map_err(|error| failed(&error))?
                .check();
            match taken {
                Ok(()) => {}
                // The display gives a key to one program only.
                Err(ReplyError::X11Error(_)) => {
                    self.release();
                    eprintln!("micfloat: another program has the key {}", chord.name());
                    return Ok(Some(String::new()));
                }
                Err(error) => return Err(failed(&error)),
            }
        }
        Ok(Some(chord.name()))
    }

    /// Becomes readable when there may be news.
    pub fn descriptor(&self) -> RawFd {
        self.display.descriptor()
    }

    /// The next thing that the key did, if there is one already.
    pub fn news(&mut self) -> Result<Option<News>, Closed> {
        loop {
            if self.pull()? {
                // A key that goes up may be the keyboard repeating it.
                // Then the display has sent the key going down again right
                // behind it, and an answer to any question comes after
                // both.
                self.display.connection.sync().map_err(|_| Closed)?;
            } else if self.changed {
                self.changed = false;
                if self.has_moved() {
                    self.release();
                    return Ok(Some(News::Lost));
                }
            } else {
                return Ok(next_news(&mut self.strokes, &mut self.held));
            }
        }
    }

    /// Whether the key that was taken is another key of the keyboard now.
    /// Mostly it is not: the display also tells of a change when a second
    /// keyboard is typed on, or when a program presses keys, as a paste of
    /// MicFloat does. What the key did must not get lost over that.
    fn has_moved(&self) -> bool {
        let Some(taken) = &self.taken else {
            return false;
        };
        let keymap = Keymap::read(&self.display);
        keymap.is_ok_and(|keymap| keymap.code_of(taken.sign) != Some(taken.code))
    }

    /// Reads what the display has sent. True if the key went up.
    fn pull(&mut self) -> Result<bool, Closed> {
        let mut went_up = false;
        loop {
            let (down, key) = match self.display.connection.poll_for_event() {
                Ok(Some(Event::KeyPress(key))) => (true, key),
                Ok(Some(Event::KeyRelease(key))) => (false, key),
                Ok(Some(Event::MappingNotify(change))) => {
                    self.changed |= change.request != Mapping::POINTER;
                    continue;
                }
                Ok(Some(_)) => continue,
                Ok(None) => return Ok(went_up),
                // The user logged out.
                Err(_) => return Err(Closed),
            };
            // While the key is down the display sends every key here.
            if self.taken.as_ref().is_some_and(|taken| taken.code == key.detail) {
                went_up |= !down;
                self.strokes.push_back(Stroke {
                    down,
                    time: key.time,
                });
            }
        }
    }

    /// Lets go of the key.
    fn release(&mut self) {
        if let Some(taken) = self.taken.take() {
            let connection = &self.display.connection;
            for locks in LOCKS {
                let modifiers = ModMask::from(taken.modifiers | locks);
                let _ = connection.ungrab_key(taken.code, self.display.root(), modifiers);
            }
            let _ = connection.flush();
        }
        self.strokes.clear();
        self.held = false;
    }
}

/// The key going down or up, and when, in the time of the display.
#[derive(Debug, Clone, Copy)]
struct Stroke {
    down: bool,
    time: u32,
}

/// What the strokes mean. A keyboard that repeats a held key sends it
/// going up and down again at the same moment: that is no news.
fn next_news(strokes: &mut VecDeque<Stroke>, held: &mut bool) -> Option<News> {
    while let Some(stroke) = strokes.pop_front() {
        if stroke.down {
            if !*held {
                *held = true;
                return Some(News::Down);
            }
        } else if strokes
            .front()
            .is_some_and(|next| next.down && next.time == stroke.time)
        {
            strokes.pop_front();
        } else if *held {
            *held = false;
            return Some(News::Up);
        }
    }
    None
}

/// A key with the modifiers to hold with it.
#[derive(Debug, PartialEq)]
struct Chord {
    modifiers: u16,
    /// The number of the key in X11.
    sign: u32,
    /// The key as it is shown: "M", "F9", "Space".
    key: String,
}

impl Chord {
    /// Understands "Super+M", "ctrl + alt + d", "F9" or "Pause". Nothing
    /// for what is no key, and for a key that is needed for writing: a
    /// letter, a digit or the space bar without Control, Alt or Super.
    fn parse(name: &str) -> Option<Self> {
        let mut parts: Vec<&str> = name.split('+').map(str::trim).collect();
        let key = parts.pop()?;
        let mut modifiers = 0;
        for part in parts {
            let part = part.to_ascii_lowercase();
            let (modifier, _) = MODIFIERS
                .iter()
                .find(|(_, names)| names.contains(&part.as_str()))?;
            modifiers |= modifier;
        }
        let mut characters = key.chars();
        let (sign, key) = match (characters.next()?, characters.next()) {
            (letter, None) if letter.is_ascii_alphanumeric() => (
                u32::from(letter.to_ascii_lowercase()),
                letter.to_ascii_uppercase().to_string(),
            ),
            _ => named(key)?,
        };
        let writes = sign < 0x100;
        if writes && modifiers & (CONTROL | ALT | SUPER) == 0 {
            return None;
        }
        Some(Self {
            modifiers,
            sign,
            key,
        })
    }

    /// The key as it is shown, such as "Ctrl+Alt+D".
    fn name(&self) -> String {
        let mut name = String::new();
        for (modifier, names) in MODIFIERS {
            if self.modifiers & modifier != 0 {
                let shown = names[0];
                name.push_str(&shown[..1].to_ascii_uppercase());
                name.push_str(&shown[1..]);
                name.push('+');
            }
        }
        name + &self.key
    }
}

/// A key that is written as a word: its number in X11 and how it is shown.
fn named(key: &str) -> Option<(u32, String)> {
    let number = key
        .strip_prefix(['f', 'F'])
        .and_then(|number| number.parse::<u32>().ok())
        .filter(|number| (1..=24).contains(number));
    if let Some(number) = number {
        return Some((F1 + number - 1, format!("F{number}")));
    }
    let (name, sign) = NAMED
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))?;
    Some((*sign, (*name).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(name: &str) -> Option<(u16, u32, String)> {
        let chord = Chord::parse(name)?;
        let shown = chord.name();
        Some((chord.modifiers, chord.sign, shown))
    }

    #[test]
    fn a_key_is_understood_however_it_is_written() {
        let super_m = Some((SUPER, 0x6d, "Super+M".to_owned()));
        for name in ["Super+M", "super+m", "Meta+M", " Win + m ", "LOGO+m"] {
            assert_eq!(chord(name), super_m, "{name}");
        }
        assert_eq!(
            chord("alt+Control+d"),
            Some((CONTROL | ALT, 0x64, "Ctrl+Alt+D".to_owned()))
        );
        assert_eq!(
            chord("Shift+Super+7"),
            Some((SHIFT | SUPER, 0x37, "Shift+Super+7".to_owned()))
        );
        assert_eq!(chord("f9"), Some((0, 0xffc6, "F9".to_owned())));
        assert_eq!(chord("Ctrl+F12"), Some((CONTROL, 0xffc9, "Ctrl+F12".to_owned())));
        assert_eq!(chord("pause"), Some((0, 0xff13, "Pause".to_owned())));
        assert_eq!(chord("Ctrl+space"), Some((CONTROL, 0x20, "Ctrl+Space".to_owned())));
        assert_eq!(chord("Shift+Insert"), Some((SHIFT, 0xff63, "Shift+Insert".to_owned())));
    }

    #[test]
    fn what_is_no_key_or_is_needed_for_writing_is_not_taken() {
        for name in ["", "+", "Super+", "Hyper+M", "Super+MM", "F0", "F25", "Ctrl+é", "M+Super"] {
            assert_eq!(chord(name), None, "{name:?}");
        }
        // Alone or with Shift these write a letter, a digit or a space.
        for name in ["m", "Shift+M", "7", "Space", "Shift+Space"] {
            assert_eq!(chord(name), None, "{name:?}");
        }
    }

    fn strokes(strokes: &[(bool, u32)]) -> VecDeque<Stroke> {
        let stroke = |(down, time): &(bool, u32)| Stroke {
            down: *down,
            time: *time,
        };
        strokes.iter().map(stroke).collect()
    }

    fn all_news(mut strokes: VecDeque<Stroke>, held: &mut bool) -> Vec<News> {
        std::iter::from_fn(|| next_news(&mut strokes, held)).collect()
    }

    #[test]
    fn a_press_and_a_release_are_told_once_each() {
        let mut held = false;
        let news = all_news(strokes(&[(true, 100), (false, 900)]), &mut held);
        assert_eq!(news, [News::Down, News::Up]);
        assert!(!held);
        // Two taps.
        let taps = strokes(&[(true, 100), (false, 180), (true, 400), (false, 470)]);
        let news = all_news(taps, &mut held);
        assert_eq!(news, [News::Down, News::Up, News::Down, News::Up]);
    }

    #[test]
    fn a_held_key_that_repeats_stays_down() {
        let mut held = false;
        // Up and down at the same moment is the keyboard repeating.
        let repeating = [(true, 100), (false, 600), (true, 600), (false, 640), (true, 640)];
        assert_eq!(all_news(strokes(&repeating), &mut held), [News::Down]);
        assert!(held);
        // The news can come in parts: the key is still down in the next.
        let rest = strokes(&[(false, 680), (true, 680), (false, 700)]);
        assert_eq!(all_news(rest, &mut held), [News::Up]);
        assert!(!held);
    }

    #[test]
    fn strokes_that_make_no_sense_tell_nothing() {
        // A release without a press, as after the key was taken again.
        let mut held = false;
        assert_eq!(all_news(strokes(&[(false, 50)]), &mut held), []);
        // A press of a key that is down already.
        let mut held = true;
        assert_eq!(all_news(strokes(&[(true, 60), (true, 70)]), &mut held), []);
        assert!(held);
    }
}
