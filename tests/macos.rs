//! Presses real keys on a Mac: the key of the helper, and a paste into TextEdit.
//! Clicks on the pill with a real pointer.
//!
//! These tests type, change the clipboard and leave TextEdit open. So they only
//! run on GitHub's machine, or where `MICFLOAT_TYPE=1` allows it. macOS has to
//! let the tests press keys. Where it does not, they say so and prove nothing.
//!
//! They start the program itself: the event loop needs the main thread, which
//! a test does not get.
#![cfg(target_os = "macos")]

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CGPoint, CGRect};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
    CGMouseButton, CGPreflightPostEventAccess, CGRectMakeWithDictionaryRepresentation,
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds, kCGWindowOwnerPID,
};

const PATIENCE: Duration = Duration::from_secs(20);
/// Long enough for news that must not come.
const QUIET: Duration = Duration::from_secs(1);

const KEY: &str = "waiting for Control+Option+M";
const TAKEN: &str = "another program has the key";
const DOWN: &str = "key down";
const UP: &str = "key up";

// Places on the keyboard.
const M: u16 = 46;
const S: u16 = 1;
const ONE: u16 = 18;
const TWO: u16 = 19;
const OPTION: u16 = 58;
const CONTROL: u16 = 59;
const COMMAND: u16 = 55;

/// There is one keyboard and one clipboard, so one test runs at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shown even when the test passes, unlike what `println` writes.
fn say(what: &str) {
    let _ = writeln!(std::io::stderr(), "tests/macos.rs: {what}");
}

fn may_type(test: &str) -> bool {
    if env::var_os("GITHUB_ACTIONS").is_none() && env::var_os("MICFLOAT_TYPE").is_none() {
        say(&format!("{test}: LEFT OUT, it types and changes the clipboard"));
        return false;
    }
    true
}

fn can_press(test: &str) -> bool {
    let can = CGPreflightPostEventAccess();
    if !can {
        say(&format!("{test}: NOT TESTED, macOS lets no test press keys here"));
    }
    can
}

/// Moves keys one after the other, as a keyboard does.
struct Keyboard {
    held: CGEventFlags,
}

impl Keyboard {
    fn new() -> Self {
        Self { held: CGEventFlags(0) }
    }

    fn down(&mut self, code: u16) {
        self.held.0 |= flag(code).0;
        self.send(code, true);
    }

    fn up(&mut self, code: u16) {
        self.held.0 &= !flag(code).0;
        self.send(code, false);
    }

    fn send(&self, code: u16, down: bool) {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
        let event = CGEvent::new_keyboard_event(source.as_deref(), code, down).unwrap();
        CGEvent::set_flags(Some(&event), self.held);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
        thread::sleep(Duration::from_millis(40));
    }
}

/// Which modifier a place is, if it is one.
fn flag(code: u16) -> CGEventFlags {
    match code {
        OPTION => CGEventFlags::MaskAlternate,
        CONTROL => CGEventFlags::MaskControl,
        COMMAND => CGEventFlags::MaskCommand,
        _ => CGEventFlags(0),
    }
}

/// A home that only the test knows. The path is short, as sockets are in it.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let home = PathBuf::from(format!("/tmp/micfloat-{}-{name}", process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("models")).unwrap();
        Self(home)
    }

    fn program(&self, argument: &str) -> Command {
        let mut program = Command::new(env!("CARGO_BIN_EXE_micfloat"));
        program
            .arg(argument)
            .env("HOME", &self.0)
            .env("MICFLOAT_MODEL_DIR", self.0.join("models"))
            .env("MICFLOAT_TIMING", "1");
        program
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A helper with a home of its own, and what it tells.
struct Helper {
    process: Child,
    lines: Receiver<String>,
    _home: Home,
}

impl Helper {
    fn start(name: &str) -> Self {
        let home = Home::new(name);
        let mut process = home.program("helper").stderr(Stdio::piped()).spawn().unwrap();
        let messages = BufReader::new(process.stderr.take().unwrap());
        let (tell, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in messages.lines().map_while(Result::ok) {
                if tell.send(line).is_err() {
                    return;
                }
            }
        });
        Self { process, lines, _home: home }
    }

    /// Whether the helper tells this in time.
    fn tells(&self, what: &str, patience: Duration) -> bool {
        let end = Instant::now() + patience;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) if line.contains(what) => return true,
                Ok(line) => say(&format!("(helper) {line}")),
                Err(_) => return false,
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn a_key_belongs_to_one_helper_until_it_ends() {
    let _alone = alone();
    if !may_type("the key of two helpers") {
        return;
    }
    let first = Helper::start("first");
    assert!(first.tells(KEY, PATIENCE));
    let second = Helper::start("second");
    assert!(second.tells(TAKEN, PATIENCE));
    drop(first);
    // It tries again by itself.
    assert!(second.tells(KEY, PATIENCE));
}

#[test]
fn the_helper_hears_the_key_go_down_and_up() {
    let _alone = alone();
    if !may_type("a press of the key") {
        return;
    }
    let helper = Helper::start("press");
    assert!(helper.tells(KEY, PATIENCE));
    if !can_press("a press of the key") {
        return;
    }
    let mut keyboard = Keyboard::new();
    // The letter is let go first, then the modifiers first.
    for modifiers_first in [false, true] {
        for code in [CONTROL, OPTION, M] {
            keyboard.down(code);
        }
        assert!(helper.tells(DOWN, PATIENCE), "no press");
        for _ in 0..3 {
            keyboard.down(M);
        }
        assert!(!helper.tells(DOWN, QUIET), "a held key repeats");
        let order = if modifiers_first { [OPTION, CONTROL, M] } else { [M, OPTION, CONTROL] };
        for code in order {
            keyboard.up(code);
        }
        assert!(helper.tells(UP, PATIENCE), "no release, modifiers first: {modifiers_first}");
    }
    say("a press of the key: TESTED with real keys");
}

#[test]
fn a_text_is_pasted_into_textedit() {
    let _alone = alone();
    if !may_type("a paste") {
        return;
    }
    let home = Home::new("paste");
    let page = home.0.join("page.txt");
    fs::write(&page, "").unwrap();
    let opened = Command::new("open").args(["-a", "TextEdit"]).arg(&page).status().unwrap();
    assert!(opened.success());
    let in_front = wait_until(|| front_app().contains("TextEdit"));
    // The window comes a moment after the app.
    thread::sleep(Duration::from_secs(2));

    let old = "copied before";
    copy(old);
    let text = "Gr\u{fc}\u{df}e from the test";
    let messages = paste(&home, text);
    if !can_press("a paste") {
        assert!(messages.contains("does not let MicFloat press keys"));
        assert!(messages.contains("Copied"));
        assert_eq!(copied(), text);
        return;
    }
    assert!(in_front, "TextEdit is not in front, but {}", front_app());
    assert!(messages.contains("Pasted"));
    assert_eq!(copied(), old);

    // The user still holds the modifiers of the key, for longer than the
    // program waits.
    let mut keyboard = Keyboard::new();
    keyboard.down(CONTROL);
    keyboard.down(OPTION);
    let start = Instant::now();
    let messages = paste(&home, " and more");
    let waited = start.elapsed();
    keyboard.up(OPTION);
    keyboard.up(CONTROL);
    assert!(messages.contains("Pasted"));
    // A second for the keys, and half a one until the clipboard is back.
    assert!(waited >= Duration::from_millis(1500), "the held keys were not seen: {waited:?}");

    for code in [COMMAND, S] {
        keyboard.down(code);
    }
    for code in [S, COMMAND] {
        keyboard.up(code);
    }
    let whole = format!("{text} and more");
    assert!(wait_until(|| read(&page) == whole), "TextEdit has {:?}", read(&page));
    say("a paste, also with held keys: TESTED with real keys");
}

/// The pill in a home of its own, and what it tells.
struct Pill {
    process: Child,
    lines: Receiver<String>,
    _home: Home,
}

impl Pill {
    /// Each state stays for three seconds. The settings are those of the
    /// part `[pill]`.
    fn start(name: &str, settings: &str) -> Self {
        let home = Home::new(name);
        let place = home.0.join("Library/Application Support/micfloat");
        fs::create_dir_all(&place).unwrap();
        fs::write(place.join("settings.toml"), format!("[pill]\n{settings}\n")).unwrap();
        let mut process =
            home.program("pill").arg("3").stdout(Stdio::piped()).spawn().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (tell, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if tell.send(line).is_err() {
                    return;
                }
            }
        });
        Self { process, lines, _home: home }
    }

    fn tells(&self, what: &str) -> bool {
        let end = Instant::now() + PATIENCE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) if line == what => return true,
                Ok(line) => say(&format!("(pill) {line}")),
                Err(_) => return false,
            }
        }
    }

    /// Where its window is, counted from the top left of the screen.
    fn place(&self) -> Option<CGRect> {
        let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0)?;
        // SAFETY: macOS gives an array of dictionaries. Their keys are texts,
        // the owner is a number, and the bounds are a dictionary. All of it
        // lives as long as the list.
        unsafe {
            (0..list.count()).find_map(|index| {
                let window = &*list.value_at_index(index).cast::<CFDictionary>();
                let value = |key: &CFString| window.value((&raw const *key).cast());
                let owner = value(kCGWindowOwnerPID).cast::<CFNumber>().as_ref()?;
                if owner.as_i32() != Some(self.process.id() as i32) {
                    return None;
                }
                let bounds = value(kCGWindowBounds).cast::<CFDictionary>().as_ref()?;
                let mut place = CGRect::default();
                CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut place).then_some(place)
            })
        }
    }
}

impl Drop for Pill {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn click(x: f64, y: f64) {
    move_pointer(x, y, &[CGEventType::LeftMouseDown, CGEventType::LeftMouseUp]);
}

/// Moves the pointer there and does the rest in that place.
fn move_pointer(x: f64, y: f64, rest: &[CGEventType]) {
    let at = CGPoint { x, y };
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
    for &kind in [CGEventType::MouseMoved].iter().chain(rest) {
        let event =
            CGEvent::new_mouse_event(source.as_deref(), kind, at, CGMouseButton::Left).unwrap();
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
        thread::sleep(Duration::from_millis(60));
    }
}

#[test]
fn the_pill_takes_clicks_and_leaves_the_keyboard_to_the_app_in_front() {
    let _alone = alone();
    if !may_type("the pill") {
        return;
    }
    let home = Home::new("typed");
    let page = home.0.join("typed.txt");
    fs::write(&page, "").unwrap();
    let opened = Command::new("open").args(["-a", "TextEdit"]).arg(&page).status().unwrap();
    assert!(opened.success());
    let is_in_front = || front_app().contains("TextEdit");
    assert!(wait_until(is_in_front), "TextEdit is not in front, but {}", front_app());
    // The window comes a moment after the app.
    thread::sleep(Duration::from_secs(2));

    let pill = Pill::start("click", "");
    assert!(pill.tells("speaking"));
    let place = pill.place().expect("the pill has no window");
    say(&format!("the window of the pill is at {place:?}"));
    assert!(is_in_front(), "the pill took the front from TextEdit: {}", front_app());
    if !can_press("a click on the pill") {
        return;
    }
    // An app can be in front and still not get the keys, so the test types:
    // once before the click and once after it, while the pill is there.
    let mut keyboard = Keyboard::new();
    keyboard.down(ONE);
    keyboard.up(ONE);
    click(place.origin.x + place.size.width / 2.0, place.origin.y + place.size.height / 2.0);
    assert!(pill.tells("finish 1"), "the first click did not count");
    assert!(is_in_front(), "a click took the front from TextEdit: {}", front_app());
    keyboard.down(TWO);
    keyboard.up(TWO);
    for code in [COMMAND, S] {
        keyboard.down(code);
    }
    for code in [S, COMMAND] {
        keyboard.up(code);
    }
    assert!(pill.place().is_some(), "the pill was gone before the keys were typed");
    assert!(wait_until(|| read(&page) == "12"), "TextEdit has {:?}", read(&page));
    say("typing under the pill: TESTED with real keys");
    drop(pill);

    // Without room around the pill the cross is at the right edge of the window.
    let pill = Pill::start("cross", "smooth_animations = false");
    assert!(pill.tells("speaking"));
    let place = pill.place().expect("the pill has no window");
    click(place.origin.x + place.size.width - 12.0, place.origin.y + place.size.height / 2.0);
    assert!(pill.tells("cancel"));
    assert!(pill.tells("cancelled"));
    assert!(is_in_front(), "the end took the front from TextEdit: {}", front_app());
    // Out of the way, or the pictures that are taken later show the cross.
    move_pointer(2.0, place.origin.y, &[]);
    say("clicks on the pill: TESTED with a real pointer");
}

/// Lets the program paste, and returns what it told.
fn paste(home: &Home, text: &str) -> String {
    let mut paste = home
        .program("paste")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    paste.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    let output = paste.wait_with_output().unwrap();
    let messages = String::from_utf8_lossy(&output.stderr).into_owned();
    say(&format!("(paste) {messages}"));
    assert!(output.status.success());
    messages
}

fn wait_until(done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + PATIENCE;
    while !done() {
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(200));
    }
    true
}

fn read(page: &Path) -> String {
    fs::read_to_string(page).unwrap_or_default()
}

fn front_app() -> String {
    let front = answer(Command::new("lsappinfo").arg("front"));
    answer(Command::new("lsappinfo").args(["info", "-only", "name", front.trim()]))
}

fn copy(text: &str) {
    let mut pbcopy = Command::new("pbcopy")
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    pbcopy.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(pbcopy.wait().unwrap().success());
}

fn copied() -> String {
    answer(Command::new("pbpaste").env("LC_ALL", "en_US.UTF-8"))
}

fn answer(command: &mut Command) -> String {
    String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned()
}
