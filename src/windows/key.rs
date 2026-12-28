//! The key that works in every window, taken from Windows as a hot key.
//!
//! Windows tells only that a hot key went down. So once it is down, a thread
//! looks every few milliseconds whether it is still held. While it is not
//! held, the thread sleeps. A keyboard hook would tell both, but it sees
//! everything that the user types, as a keylogger does.

use std::collections::VecDeque;
use std::io;
use std::os::windows::io::RawHandle;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VK_APPS, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME,
    VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PAUSE, VK_PRIOR, VK_RETURN, VK_RIGHT,
    VK_RMENU, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

use super::Wake;

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// There is no such key here, and waiting will not change that.
    // Every Windows has hot keys.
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
    Lost,
}

/// Nothing will be heard of the key any more: the helper ends.
#[derive(Debug)]
// Windows goes on for as long as the helper does.
#[allow(dead_code)]
pub struct Closed;

/// The key if the settings name none. Not Win+M as on Linux: that minimises
/// all windows.
const USUAL_KEY: &str = "Ctrl+Alt+M";

/// How often to look whether the key is still held.
const LOOK: Duration = Duration::from_millis(15);

/// The number of the hot key. Each thread counts for itself, and there is
/// one key per thread.
const HOT_KEY: i32 = 1;

/// Whether the system keeps the key, asks the user about it and has the
/// window for changing it. Else the key is the one named in the settings.
pub fn desktop_keeps_it() -> bool {
    false
}

/// Whether the Settings window says that the key could not be taken while
/// the helper tries again. Windows answers at once, and the user has to know
/// that the key belongs to another program.
pub const SHOWS_A_REFUSAL: bool = true;

/// Where the key is changed.
pub const KEY_IN_SETTINGS: &str = "The key is Ctrl+Alt+M, or the one that the line \
     key = \u{201c}Win+Alt+D\u{201d} names under [shortcut] in \
     %APPDATA%\\micfloat\\settings.toml. Switch the shortcut off and on after you change it.";

/// What the Settings window says when there can be no key, and before Windows
/// has answered. Windows asks the user nothing.
pub const NO_KEY: &str = "Windows cannot give MicFloat a key that works in every window.";
pub const WAITING: &str = "Waiting for Windows\u{2026}";
pub const ASKING: &str = WAITING;

/// For users without the helper.
pub fn without_helper() -> String {
    "You can still dictate with a key of your choice: in the properties of a shortcut to \
     MicFloat in the Start menu or on the desktop, click \u{201c}Shortcut key\u{201d} and \
     press the keys. Press them to start and again when you are done."
        .into()
}

/// Windows has no page for the keys of programs.
pub fn open_settings() {
    eprintln!("micfloat: Windows has no settings for the keys of programs");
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
        let taken = Taken::take(chord, self.told.clone())
            .map_err(|error| Problem::Failed(refused(&name, &error)))?;
        self.taken = Some(taken);
        Ok(Some(name))
    }

    /// Opens the system's own window for changing the key, if it has one.
    pub fn configure(&self) -> Result<(), String> {
        Err("Windows has no window for changing the key".into())
    }

    /// Is set when there may be news.
    pub fn descriptor(&self) -> RawHandle {
        self.told.wake.descriptor()
    }

    /// The next thing that happened to the key, if there is one already.
    pub fn news(&mut self) -> Result<Option<News>, Closed> {
        Ok(self.told.next())
    }

    fn release(&mut self) {
        // Ends the thread, so nothing comes after this.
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

fn refused(name: &str, error: &io::Error) -> String {
    if error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32) {
        format!(
            "another program has the key {name}. Name another key {}",
            in_the_settings()
        )
    } else {
        format!("Windows refused the key {name}: {error}")
    }
}

fn in_the_settings() -> &'static str {
    "in the line \"key =\" under [shortcut] in %APPDATA%\\micfloat\\settings.toml"
}

/// What the thread of the key tells.
struct Told {
    news: Mutex<VecDeque<News>>,
    /// Set for as long as there is news.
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

/// A hot key and the thread that hears of it. Windows tells only the thread
/// that asked for the key, and only that thread can give it back.
struct Taken {
    thread: Option<JoinHandle<()>>,
    id: u32,
    stop: Arc<AtomicBool>,
}

impl Taken {
    fn take(chord: Chord, told: Arc<Told>) -> io::Result<Self> {
        let (answer, answered) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new().name("key".into()).spawn(move || {
            let registered = register(&chord);
            let hears = registered.is_ok();
            // SAFETY: the call takes nothing.
            let _ = answer.send(registered.map(|()| unsafe { GetCurrentThreadId() }));
            if hears {
                hear(&chord, &told, &stopped);
                // SAFETY: this thread registered the key under this number.
                unsafe { UnregisterHotKey(null_mut(), HOT_KEY) };
            }
        })?;
        let id = answered
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("the thread of the key ended")))?;
        Ok(Self {
            thread: Some(thread),
            id,
            stop,
        })
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // SAFETY: the call takes no pointers. The thread has a queue for
        // messages since before it told its number, and that number is not
        // given to another thread while the handle below is open.
        unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn register(chord: &Chord) -> io::Result<()> {
    let mut message = MSG::default();
    // SAFETY: `message` is there to be written to. Looking for a message gives
    // this thread its queue. The key belongs to the thread and to no window.
    unsafe {
        PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
        let modifiers = chord.modifiers | MOD_NOREPEAT;
        if RegisterHotKey(null_mut(), HOT_KEY, modifiers, chord.code.into()) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Tells of the key until the thread is stopped.
fn hear(chord: &Chord, told: &Told, stop: &AtomicBool) {
    let mut message = MSG::default();
    // SAFETY: `message` is there to be written to. The call sleeps until there
    // is a message: 0 means WM_QUIT, and -1 an error.
    while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
        if message.message != WM_HOTKEY || is_alt_gr(chord, is_down) {
            continue;
        }
        told.tell(News::Down);
        // Where Windows does not tell, such as over a program that runs as
        // administrator, no key seems held: the press is then a tap.
        while is_held(chord, is_down) && !stop.load(Ordering::Relaxed) {
            thread::sleep(LOOK);
        }
        told.tell(News::Up);
    }
    if !stop.load(Ordering::Relaxed) {
        told.tell(News::Lost);
    }
}

/// Whether a key is down at this moment, whichever window has the keyboard.
pub(super) fn is_down(code: u16) -> bool {
    // SAFETY: the call takes a number. The highest bit is "down now".
    unsafe { GetAsyncKeyState(code.into()) < 0 }
}

/// Whether the press was made with AltGr, which is Control and Alt for
/// Windows. Such a press writes a character on many keyboards and is not the
/// key.
///
/// Windows has taken the press out of the keyboard by then. So while the
/// helper runs, AltGr with this key writes nothing: on a German keyboard
/// AltGr+M is µ. Typing it for the user would be a guess about their
/// keyboard. Who needs it names another key in the settings.
fn is_alt_gr(chord: &Chord, is_down: impl Fn(u16) -> bool) -> bool {
    let both = MOD_CONTROL | MOD_ALT;
    chord.modifiers & both == both && is_down(VK_RMENU)
}

/// Whether the key is down with all its modifiers.
fn is_held(chord: &Chord, is_down: impl Fn(u16) -> bool) -> bool {
    let holds = |(modifier, _, codes): &(u32, _, &[u16])| {
        chord.modifiers & modifier == 0 || codes.iter().any(|code| is_down(*code))
    };
    is_down(chord.code) && MODIFIERS.iter().all(holds)
}

/// The modifiers in the order in which they are shown, with their names and
/// the keys that are each of them.
const MODIFIERS: [(u32, &[&str], &[u16]); 4] = [
    (MOD_WIN, &["Win", "Meta", "Super", "Logo"], &[VK_LWIN, VK_RWIN]),
    (MOD_CONTROL, &["Ctrl", "Control"], &[VK_CONTROL]),
    (MOD_ALT, &["Alt"], &[VK_MENU]),
    (MOD_SHIFT, &["Shift"], &[VK_SHIFT]),
];

/// The keys that are written as a word. The first name is the one shown.
const NAMED: [(&[&str], u16); 18] = [
    (&["Space"], VK_SPACE),
    (&["Tab"], VK_TAB),
    (&["Enter", "Return"], VK_RETURN),
    (&["Escape", "Esc"], VK_ESCAPE),
    (&["Pause"], VK_PAUSE),
    (&["ScrollLock"], VK_SCROLL),
    (&["Home"], VK_HOME),
    (&["Left"], VK_LEFT),
    (&["Up"], VK_UP),
    (&["Right"], VK_RIGHT),
    (&["Down"], VK_DOWN),
    (&["PageUp"], VK_PRIOR),
    (&["PageDown"], VK_NEXT),
    (&["End"], VK_END),
    (&["Print", "PrintScreen"], VK_SNAPSHOT),
    (&["Insert"], VK_INSERT),
    (&["Menu"], VK_APPS),
    (&["Delete", "Del"], VK_DELETE),
];

/// A key with the modifiers to hold with it.
#[derive(Debug, PartialEq)]
struct Chord {
    modifiers: u32,
    /// The number of the key in Windows.
    code: u16,
    /// The key as it is shown: "M", "F9", "Space".
    key: String,
}

impl Chord {
    /// Understands "Win+M", "ctrl + alt + d", "F9" or "Pause", as on Linux.
    /// Nothing for what is no key, and for a key that is needed for writing:
    /// a letter, a digit or the space bar without Control, Alt or Win.
    fn parse(name: &str) -> Option<Self> {
        let mut parts: Vec<&str> = name.split('+').map(str::trim).collect();
        let key = parts.pop()?;
        let mut modifiers = 0;
        for part in parts {
            let (modifier, ..) = MODIFIERS
                .iter()
                .find(|(_, names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(part)))?;
            modifiers |= modifier;
        }
        let mut characters = key.chars();
        let (code, key) = match (characters.next()?, characters.next()) {
            // Windows numbers these keys by their character.
            (letter, None) if letter.is_ascii_alphanumeric() => {
                let letter = letter.to_ascii_uppercase();
                (letter as u16, letter.to_string())
            }
            _ => named(key)?,
        };
        let writes = key.len() == 1 || code == VK_SPACE;
        if writes && modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
            return None;
        }
        // With Control both are the Break key, so this would never come.
        if modifiers & MOD_CONTROL != 0 && [VK_PAUSE, VK_SCROLL].contains(&code) {
            return None;
        }
        Some(Self {
            modifiers,
            code,
            key,
        })
    }

    /// The key as it is shown, such as "Ctrl+Alt+D".
    fn name(&self) -> String {
        let mut name = String::new();
        for (modifier, names, _) in MODIFIERS {
            if self.modifiers & modifier != 0 {
                name.push_str(names[0]);
                name.push('+');
            }
        }
        name + &self.key
    }
}

/// A key that is written as a word: its number in Windows and how it is shown.
fn named(key: &str) -> Option<(u16, String)> {
    let number = key
        .strip_prefix(['f', 'F'])
        .and_then(|number| number.parse::<u16>().ok())
        .filter(|number| (1..=24).contains(number));
    if let Some(number) = number {
        return Some((VK_F1 + number - 1, format!("F{number}")));
    }
    let (names, code) = NAMED
        .iter()
        .find(|(names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(key)))?;
    Some((*code, names[0].to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{keyboard, wait_for};

    fn chord(name: &str) -> Option<(u32, u16, String)> {
        let chord = Chord::parse(name)?;
        let shown = chord.name();
        Some((chord.modifiers, chord.code, shown))
    }

    #[test]
    fn a_key_is_understood_however_it_is_written() {
        let win_m = Some((MOD_WIN, 0x4d, "Win+M".to_owned()));
        for name in ["Win+M", "super+m", "Meta+M", " Win + m ", "LOGO+m"] {
            assert_eq!(chord(name), win_m, "{name}");
        }
        let both = MOD_CONTROL | MOD_ALT;
        assert_eq!(chord(USUAL_KEY), Some((both, 0x4d, USUAL_KEY.to_owned())));
        assert_eq!(chord("alt+Control+d"), Some((both, 0x44, "Ctrl+Alt+D".to_owned())));
        assert_eq!(
            chord("Shift+Super+7"),
            Some((MOD_SHIFT | MOD_WIN, 0x37, "Win+Shift+7".to_owned()))
        );
        assert_eq!(chord("f9"), Some((0, 0x78, "F9".to_owned())));
        assert_eq!(chord("Ctrl+F24"), Some((MOD_CONTROL, 0x87, "Ctrl+F24".to_owned())));
        assert_eq!(chord("pause"), Some((0, 0x13, "Pause".to_owned())));
        assert_eq!(chord("Alt+return"), Some((MOD_ALT, 0x0d, "Alt+Enter".to_owned())));
        assert_eq!(chord("Ctrl+space"), Some((MOD_CONTROL, 0x20, "Ctrl+Space".to_owned())));
        assert_eq!(chord("Shift+Insert"), Some((MOD_SHIFT, 0x2d, "Shift+Insert".to_owned())));
    }

    #[test]
    fn what_is_no_key_or_is_needed_for_writing_is_not_taken() {
        for name in ["", "+", "Win+", "Hyper+M", "Win+MM", "F0", "F25", "Ctrl+é", "M+Win"] {
            assert_eq!(chord(name), None, "{name:?}");
        }
        // Alone or with Shift these write a letter, a digit or a space.
        for name in ["m", "Shift+M", "7", "Space", "Shift+Space"] {
            assert_eq!(chord(name), None, "{name:?}");
        }
        // These are another key for Windows.
        for name in ["Ctrl+Pause", "Ctrl+Alt+ScrollLock"] {
            assert_eq!(chord(name), None, "{name:?}");
        }
    }

    fn down(keys: &[u16]) -> impl Fn(u16) -> bool {
        move |code| keys.contains(&code)
    }

    #[test]
    fn the_key_is_up_as_soon_as_one_of_its_keys_is() {
        let usual = Chord::parse(USUAL_KEY).unwrap();
        let m = u16::from(b'M');
        assert!(is_held(&usual, down(&[VK_CONTROL, VK_MENU, m])));
        // Another key is no reason to stop.
        assert!(is_held(&usual, down(&[VK_CONTROL, VK_MENU, m, VK_SHIFT])));
        assert!(!is_held(&usual, down(&[VK_CONTROL, VK_MENU])));
        assert!(!is_held(&usual, down(&[VK_CONTROL, m])));
        assert!(!is_held(&usual, down(&[VK_MENU, m])));
        assert!(!is_held(&usual, down(&[])));
        // Either of the two Windows keys will do.
        let win = Chord::parse("Win+F9").unwrap();
        assert!(is_held(&win, down(&[VK_LWIN, VK_F1 + 8])));
        assert!(is_held(&win, down(&[VK_RWIN, VK_F1 + 8])));
        assert!(!is_held(&win, down(&[VK_F1 + 8])));
        assert!(is_held(&Chord::parse("F9").unwrap(), down(&[VK_F1 + 8])));
    }

    #[test]
    fn alt_gr_is_not_control_and_alt() {
        let usual = Chord::parse(USUAL_KEY).unwrap();
        let alt_gr = [VK_CONTROL, VK_MENU, VK_RMENU];
        assert!(is_alt_gr(&usual, down(&alt_gr)));
        assert!(!is_alt_gr(&usual, down(&[VK_CONTROL, VK_MENU])));
        // Without Control the right Alt is an Alt like the other.
        assert!(!is_alt_gr(&Chord::parse("Alt+M").unwrap(), down(&[VK_MENU, VK_RMENU])));
    }

    fn problem(answer: Result<Option<String>, Problem>) -> String {
        match answer {
            Err(Problem::Failed(reason)) => reason,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_name_that_is_no_key_says_where_to_change_it() {
        let mut key = Key::connect().unwrap();
        let reason = problem(key.bind(Some("Hyper+M"), || ()));
        assert!(reason.contains("Hyper+M") && reason.contains("settings.toml"), "{reason}");
    }

    #[test]
    fn a_key_belongs_to_one_and_is_given_back() {
        // No keyboard has this one, and no other test takes it.
        let name = Some("Ctrl+Alt+Shift+F22");
        let mut first = Key::connect().unwrap();
        let mut second = Key::connect().unwrap();
        assert_eq!(first.bind(name, || ()).unwrap().as_deref(), name);
        // The same one again, as after a change of the settings.
        assert_eq!(first.bind(name, || ()).unwrap().as_deref(), name);
        let reason = problem(second.bind(name, || ()));
        assert!(reason.contains("another program") && reason.contains("[shortcut]"), "{reason}");
        drop(first);
        assert_eq!(second.bind(name, || ()).unwrap().as_deref(), name);
        assert_eq!(second.news().unwrap(), None);
    }

    #[test]
    fn a_press_is_told_with_its_end() {
        let mut key = Key::connect().unwrap();
        key.bind(Some("Ctrl+Alt+Shift+F21"), || ()).unwrap();
        // As Windows tells it. Nobody holds the key, so it is up at once.
        let id = key.taken.as_ref().unwrap().id;
        // SAFETY: the call takes no pointers.
        unsafe { PostThreadMessageW(id, WM_HOTKEY, HOT_KEY as usize, 0) };
        for expected in [News::Down, News::Up] {
            wait_for(&[key.descriptor()], Some(Duration::from_secs(10)));
            assert_eq!(key.news().unwrap(), Some(expected));
        }
        assert_eq!(key.news().unwrap(), None);
    }

    /// With real presses, as from a keyboard.
    #[test]
    fn a_held_key_is_down_until_it_is_let_go() {
        let _alone = keyboard::alone();
        let mut key = Key::connect().unwrap();
        key.bind(Some("Ctrl+Alt+Shift+F20"), || ()).unwrap();
        let next = |key: &mut Key, patience| {
            wait_for(&[key.descriptor()], Some(Duration::from_millis(patience)));
            key.news().unwrap()
        };
        let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_F1 + 19];
        keyboard::press(&keys).unwrap();
        let pressed = next(&mut key, 10_000);
        let held = next(&mut key, 200);
        keyboard::lift(&keys).unwrap();
        assert_eq!((pressed, held), (Some(News::Down), None));
        assert_eq!(next(&mut key, 10_000), Some(News::Up));
    }
}
