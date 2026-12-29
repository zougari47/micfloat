//! Presses real keys on a Mac: the key of the helper, and a paste into TextEdit.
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

use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGPreflightPostEventAccess,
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
