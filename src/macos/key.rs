//! The key that works in every window, taken from macOS as a hot key.
//!
//! macOS tells when a hot key goes down and when it is let go, and needs no
//! permission for it. An event tap or a monitor would tell too, but they see
//! everything that the user types, as a keylogger does.
//!
//! The calls are those of Carbon: there are no others for this. They only work
//! on the main thread, and the news comes through its event loop. The helper
//! lives on that thread, and `wait_for` runs the loop while a key is taken.

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem;
use std::os::fd::RawFd;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use super::Wake;
use super::event_loop::on_main_thread;
use super::layout;
use super::opening;

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// There is no such key here, and waiting will not change that.
    // Every Mac has hot keys.
    #[allow(dead_code)]
    Unsupported(String),
    /// Trying again later can help.
    Failed(String),
}

/// What happened to the key.
#[derive(Debug, PartialEq)]
pub enum News {
    Down,
    Up,
    /// The user gave the shortcut another key. Empty if it has none now.
    // Only the settings change the key here.
    #[allow(dead_code)]
    Key(String),
    /// The key is gone: bind again.
    // macOS takes no key away.
    #[allow(dead_code)]
    Lost,
}

/// Nothing will be heard of the key any more: the helper ends.
#[derive(Debug)]
// macOS goes on for as long as the helper does.
#[allow(dead_code)]
pub struct Closed;

/// The key if the settings name none. Not Command+M as the name on Linux would
/// be: that minimises the window.
const USUAL_KEY: &str = "Control+Option+M";

/// Whether the system keeps the key, asks the user about it and has the
/// window for changing it. Else the key is the one named in the settings.
pub fn desktop_keeps_it() -> bool {
    false
}

/// Whether the Settings window says that the key could not be taken while
/// the helper tries again. macOS answers at once, and the user has to know
/// that the key belongs to another program.
pub const SHOWS_A_REFUSAL: bool = true;

/// Where the key is changed.
pub const KEY_IN_SETTINGS: &str = "The key is Control+Option+M, or the one that the line \
     key = \u{201c}Command+Option+D\u{201d} names under [shortcut] in \
     ~/Library/Application Support/micfloat/settings.toml. Switch the shortcut off and on after \
     you change it.";

/// What the Settings window says when there can be no key, and before macOS
/// has answered. macOS asks the user nothing.
pub const NO_KEY: &str = "macOS cannot give MicFloat a key that works in every window.";
pub const WAITING: &str = "Waiting for macOS\u{2026}";
pub const ASKING: &str = WAITING;

/// For users without the helper.
pub fn without_helper() -> String {
    let program = super::program()
        .map_or_else(|_| "micfloat".into(), |program| program.display().to_string());
    format!(
        "You can still dictate with a key of your choice: in the app Shortcuts, make a shortcut \
         with the action \u{201c}Run Shell Script\u{201d} and the script \u{201c}'{program}'\
         \u{201d}, and give it a key. Press it to start and again when you are done."
    )
}

/// macOS has no page for the keys of programs.
pub fn open_settings() {
    eprintln!("micfloat: macOS has no settings for the keys of programs");
}

/// The hot key. Dropping this gives it back.
pub struct Key {
    told: Arc<Told>,
    taken: Option<Taken>,
}

impl Key {
    /// Makes sure that there can be a key.
    pub fn connect() -> Result<Self, Problem> {
        let wake = Wake::new().map_err(|error| Problem::Failed(error.to_string()))?;
        let news = Mutex::default();
        Ok(Self {
            told: Arc::new(Told { news, wake }),
            taken: None,
        })
    }

    /// Asks for the key. `wish` is the key that the settings name, if they
    /// name one, and `asking` is called when the user is asked. Returns the
    /// key as it is shown. It is empty if there is no key now, and there is
    /// none at all if the user said no.
    pub fn bind(
        &mut self,
        wish: Option<&str>,
        _asking: impl FnOnce(),
    ) -> Result<Option<String>, Problem> {
        // Another key may be wished for now, or the same one again.
        self.release();
        let wish = wish.unwrap_or(USUAL_KEY);
        let chord = Chord::parse(wish).ok_or_else(|| Problem::Failed(not_a_key(wish)))?;
        let name = chord.name();
        let taken = Taken::take(&chord, self.told.clone())
            .map_err(|status| Problem::Failed(refused(&name, status)))?;
        self.taken = Some(taken);
        Ok(Some(name))
    }

    /// Opens the system's own window for changing the key, if it has one.
    pub fn configure(&self) -> Result<(), String> {
        Err("macOS has no window for changing the key".into())
    }

    /// Can be read when there may be news.
    pub fn descriptor(&self) -> RawFd {
        self.told.wake.descriptor()
    }

    /// The next thing that happened to the key, if there is one already.
    pub fn news(&mut self) -> Result<Option<News>, Closed> {
        Ok(self.told.next())
    }

    fn release(&mut self) {
        // Ends the hearing, so nothing comes after this.
        self.taken = None;
        while self.told.next().is_some() {}
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        self.release();
    }
}

/// The settings name a key that is none.
fn not_a_key(wish: &str) -> String {
    format!(
        "\u{201c}{wish}\u{201d} is not a key that can be used. Name one, such as {USUAL_KEY}, {}",
        in_the_settings()
    )
}

fn refused(name: &str, status: i32) -> String {
    match status {
        HOT_KEY_EXISTS => format!(
            "another program has the key {name}. Name another key {}",
            in_the_settings()
        ),
        NOT_THE_MAIN_THREAD => "a key can only be taken on the main thread".into(),
        _ => format!("macOS refused the key {name}: error {status}"),
    }
}

fn in_the_settings() -> &'static str {
    "in the line \"key =\" under [shortcut] in ~/Library/Application Support/micfloat/settings.toml"
}

/// What the event loop tells.
struct Told {
    news: Mutex<VecDeque<News>>,
    /// Rings for as long as there is news.
    wake: Wake,
}

impl Told {
    fn tell(&self, news: News) {
        let mut waiting = self.news.lock().unwrap();
        waiting.push_back(news);
        self.wake.ring();
    }

    fn next(&self) -> Option<News> {
        let mut waiting = self.news.lock().unwrap();
        let next = waiting.pop_front();
        if waiting.is_empty() {
            self.wake.quiet();
        }
        next
    }
}

/// Makes presses and releases out of what macOS tells. A key that is held
/// tells once, and there is no release without a press.
#[derive(Default)]
struct Finger {
    held: Cell<bool>,
}

impl Finger {
    fn moved(&self, down: bool) -> Option<News> {
        if self.held.replace(down) == down {
            return None;
        }
        Some(if down { News::Down } else { News::Up })
    }
}

const HOT_KEY_EXISTS: i32 = -9878;
const NOT_HANDLED: i32 = -9874;
/// `paramErr` of macOS, which stands for this here: no call was made.
const NOT_THE_MAIN_THREAD: i32 = -50;
const NO_ERROR: i32 = 0;

/// Makes macOS say so when another program holds the key in the same way. Who
/// took it without this is not told of the key any more while we have it, and
/// macOS does not say that there is such a program.
const EXCLUSIVE: u32 = 1;

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;
const RELEASED: u32 = 6;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const SIGNATURE: u32 = u32::from_be_bytes(*b"MicF");

#[repr(C)]
struct EventKind {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Id {
    signature: u32,
    number: u32,
}

type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

// From CarbonEvents.h and CarbonEventsCore.h.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: Id,
        target: *mut c_void,
        options: u32,
        hot_key: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> i32;
    fn GetEventDispatcherTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: usize,
        kinds: *const EventKind,
        data: *mut c_void,
        installed: *mut *mut c_void,
    ) -> i32;
    fn RemoveEventHandler(installed: *mut c_void) -> i32;
    fn GetEventKind(event: *mut c_void) -> u32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        kind: u32,
        actual_kind: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> i32;
}

thread_local! {
    /// The keys that this thread has taken.
    static TAKEN: Cell<usize> = const { Cell::new(0) };
}

/// Whether a wait on this thread has to run the event loop.
pub(super) fn is_heard_here() -> bool {
    TAKEN.get() > 0
}

/// A hot key and the function that hears of it. It stays on the main thread,
/// as its pointers cannot be sent to another one.
struct Taken {
    hot_key: *mut c_void,
    handler: *mut c_void,
    /// The handler reads this. It goes last.
    ear: *mut Ear,
}

/// What the handler needs to know.
struct Ear {
    id: Id,
    finger: Finger,
    told: Arc<Told>,
}

impl Taken {
    /// The error is the number that macOS gives.
    fn take(chord: &Chord, told: Arc<Told>) -> Result<Self, i32> {
        if !on_main_thread() {
            return Err(NOT_THE_MAIN_THREAD);
        }
        static NUMBER: AtomicU32 = AtomicU32::new(1);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let id = Id { signature: SIGNATURE, number };
        let finger = Finger::default();
        TAKEN.set(TAKEN.get() + 1);
        // From here on `drop` gives everything back, whatever happens.
        let mut taken = Self {
            hot_key: null_mut(),
            handler: null_mut(),
            ear: Box::into_raw(Box::new(Ear { id, finger, told })),
        };
        let kinds = [PRESSED, RELEASED].map(|kind| EventKind { class: KEYBOARD, kind });
        // SAFETY: this is the main thread. The kinds are copied, and the ear
        // lives until the handler is removed. The rest is there to be written
        // to.
        let status = unsafe {
            InstallEventHandler(
                GetEventDispatcherTarget(),
                hear,
                kinds.len(),
                kinds.as_ptr(),
                taken.ear.cast(),
                &mut taken.handler,
            )
        };
        if status != NO_ERROR {
            return Err(status);
        }
        // SAFETY: as above.
        let status = unsafe {
            RegisterEventHotKey(
                chord.code.into(),
                chord.modifiers,
                id,
                GetEventDispatcherTarget(),
                EXCLUSIVE,
                &mut taken.hot_key,
            )
        };
        if status != NO_ERROR {
            return Err(status);
        }
        // The loop that brings the key runs from now on, and brings this too.
        opening::listen();
        Ok(taken)
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        // SAFETY: this is the main thread, which made all three. Each is given
        // back once, and only if it was made. The ear goes when nobody can
        // read it any more.
        unsafe {
            if !self.hot_key.is_null() {
                UnregisterEventHotKey(self.hot_key);
            }
            if !self.handler.is_null() {
                RemoveEventHandler(self.handler);
            }
            drop(Box::from_raw(self.ear));
        }
        TAKEN.set(TAKEN.get() - 1);
    }
}

/// The event loop calls this when a hot key of this process moves.
unsafe extern "C" fn hear(_next: *mut c_void, event: *mut c_void, ear: *mut c_void) -> i32 {
    let mut id = Id::default();
    // SAFETY: macOS gives an event that lives through this call, and the ear
    // that the handler was installed with. The size is that of `id`.
    let (ear, kind, status) = unsafe {
        let status = GetEventParameter(
            event,
            DIRECT_OBJECT,
            HOT_KEY_ID,
            null_mut(),
            mem::size_of::<Id>(),
            null_mut(),
            (&raw mut id).cast(),
        );
        (&*ear.cast::<Ear>(), GetEventKind(event), status)
    };
    if status != NO_ERROR || id != ear.id {
        return NOT_HANDLED;
    }
    if let Some(news) = ear.finger.moved(kind == PRESSED) {
        ear.told.tell(news);
    }
    NO_ERROR
}

/// As Events.h numbers them.
const COMMAND: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

/// The modifiers in the order in which a Mac shows them, with their names. The
/// first name is the one shown. The names of Windows and Linux are understood
/// too.
const MODIFIERS: [(u32, &[&str]); 4] = [
    (CONTROL, &["Control", "Ctrl"]),
    (OPTION, &["Option", "Opt", "Alt"]),
    (SHIFT, &["Shift"]),
    (COMMAND, &["Command", "Cmd", "Win", "Meta", "Super", "Logo"]),
];

/// The keys that are written as a word, with their places. The first name is
/// the one shown. Delete is the one above Return, as on the keys of a Mac.
const NAMED: [(&[&str], u16); 15] = [
    (&["Space"], SPACE),
    (&["Tab"], 48),
    (&["Return", "Enter"], 36),
    (&["Escape", "Esc"], 53),
    (&["Delete", "Backspace"], DELETE),
    (&["ForwardDelete", "Del"], 117),
    (&["Home"], 115),
    (&["End"], 119),
    (&["PageUp"], 116),
    (&["PageDown"], 121),
    (&["Left"], 123),
    (&["Right"], 124),
    (&["Down"], 125),
    (&["Up"], 126),
    (&["Help", "Insert"], 114),
];
const SPACE: u16 = 49;
const DELETE: u16 = 51;

/// The places of F1 to F20.
const FUNCTION_KEYS: [u16; 20] = [
    122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
];

/// A key with the modifiers to hold with it.
#[derive(Debug, PartialEq)]
struct Chord {
    modifiers: u32,
    /// The place of the key on the keyboard.
    code: u16,
    /// The key as it is shown: "M", "F9", "Space".
    key: String,
}

impl Chord {
    /// Understands "Cmd+M", "ctrl + option + d", "F9" or "Home", as on Linux.
    /// Nothing for what is no key, and for a key that is needed for writing: a
    /// letter, a digit, the space bar or Delete without Control, Option or
    /// Command.
    fn parse(name: &str) -> Option<Self> {
        let mut parts: Vec<&str> = name.split('+').map(str::trim).collect();
        let key = parts.pop()?;
        let mut modifiers = 0;
        for part in parts {
            let (modifier, _) = MODIFIERS
                .iter()
                .find(|(_, names)| names.iter().any(|name| name.eq_ignore_ascii_case(part)))?;
            modifiers |= modifier;
        }
        let mut characters = key.chars();
        let (code, key) = match (characters.next()?, characters.next()) {
            (letter, None) if letter.is_ascii_alphanumeric() => {
                let letter = letter.to_ascii_uppercase();
                (layout::place_of(letter)?, letter.to_string())
            }
            _ => named(key)?,
        };
        let writes = key.len() == 1 || code == SPACE || code == DELETE;
        if writes && modifiers & (CONTROL | OPTION | COMMAND) == 0 {
            return None;
        }
        Some(Self {
            modifiers,
            code,
            key,
        })
    }

    /// The key as it is shown, such as "Control+Option+D".
    fn name(&self) -> String {
        let mut name = String::new();
        for (modifier, names) in MODIFIERS {
            if self.modifiers & modifier != 0 {
                name.push_str(names[0]);
                name.push('+');
            }
        }
        name + &self.key
    }
}

/// A key that is written as a word: its place and how it is shown.
fn named(key: &str) -> Option<(u16, String)> {
    let number = key
        .strip_prefix(['f', 'F'])
        .and_then(|number| number.parse::<usize>().ok())
        .filter(|number| (1..=FUNCTION_KEYS.len()).contains(number));
    if let Some(number) = number {
        return Some((FUNCTION_KEYS[number - 1], format!("F{number}")));
    }
    let (names, code) = NAMED
        .iter()
        .find(|(names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(key)))?;
    Some((*code, names[0].to_owned()))
}

// A key that is really pressed is in `tests/macos.rs`: tests in here do not run
// on the main thread.
#[cfg(test)]
mod tests {
    use super::*;

    fn chord(name: &str) -> Option<(u32, u16, String)> {
        let chord = Chord::parse(name)?;
        let shown = chord.name();
        Some((chord.modifiers, chord.code, shown))
    }

    #[test]
    fn a_key_is_understood_however_it_is_written() {
        let command_m = Some((COMMAND, 46, "Command+M".to_owned()));
        for name in ["Command+M", "cmd+m", "Win+M", "super+m", " Meta + m ", "LOGO+m"] {
            assert_eq!(chord(name), command_m, "{name}");
        }
        let both = CONTROL | OPTION;
        assert_eq!(chord(USUAL_KEY), Some((both, 46, USUAL_KEY.to_owned())));
        assert_eq!(chord("Ctrl+Option+M"), chord(USUAL_KEY));
        assert_eq!(chord("alt+Control+d"), Some((both, 2, "Control+Option+D".to_owned())));
        assert_eq!(
            chord("Cmd+shift+7"),
            Some((SHIFT | COMMAND, 26, "Shift+Command+7".to_owned()))
        );
        assert_eq!(chord("f9"), Some((0, 101, "F9".to_owned())));
        assert_eq!(chord("Ctrl+F20"), Some((CONTROL, 90, "Control+F20".to_owned())));
        assert_eq!(chord("Opt+enter"), Some((OPTION, 36, "Option+Return".to_owned())));
        assert_eq!(chord("Ctrl+space"), Some((CONTROL, 49, "Control+Space".to_owned())));
        assert_eq!(chord("Shift+Home"), Some((SHIFT, 115, "Shift+Home".to_owned())));
    }

    #[test]
    fn what_is_no_key_or_is_needed_for_writing_is_not_taken() {
        for name in ["", "+", "Cmd+", "Hyper+M", "Cmd+MM", "F0", "F21", "Ctrl+é", "M+Cmd"] {
            assert_eq!(chord(name), None, "{name:?}");
        }
        // Alone or with Shift these write, or take away what is written.
        for name in ["m", "Shift+M", "7", "space", "Shift+Space", "Delete"] {
            assert_eq!(chord(name), None, "{name}");
        }
    }

    #[test]
    fn a_held_key_tells_once() {
        let finger = Finger::default();
        assert_eq!(finger.moved(false), None);
        assert_eq!(finger.moved(true), Some(News::Down));
        assert_eq!(finger.moved(true), None);
        assert_eq!(finger.moved(false), Some(News::Up));
        assert_eq!(finger.moved(false), None);
        assert_eq!(finger.moved(true), Some(News::Down));
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        let taken = refused("F9", HOT_KEY_EXISTS);
        assert!(taken.starts_with("another program has the key F9"), "{taken}");
        assert!(taken.contains("settings.toml"), "{taken}");
        assert!(refused("F9", -1).contains("-1"));
        assert!(not_a_key("Hyper+M").contains("Hyper+M"));
        assert!(KEY_IN_SETTINGS.contains(USUAL_KEY));
    }

    #[test]
    fn news_comes_in_order_and_rings() {
        let mut key = Key::connect().unwrap();
        key.told.tell(News::Down);
        key.told.tell(News::Up);
        // Would sleep forever.
        super::super::wait_for(&[key.descriptor()], None);
        assert_eq!(key.news().unwrap(), Some(News::Down));
        assert_eq!(key.news().unwrap(), Some(News::Up));
        assert_eq!(key.news().unwrap(), None);
    }

    #[test]
    fn a_key_can_only_be_taken_on_the_main_thread() {
        let mut key = Key::connect().unwrap();
        let answer = key.bind(None, || ());
        assert!(matches!(answer, Err(Problem::Failed(_))), "{answer:?}");
        assert!(!is_heard_here());
    }
}
