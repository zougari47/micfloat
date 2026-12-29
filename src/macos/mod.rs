//! Everything that only works on macOS: the sibling of the folders `linux` and
//! `windows`. It offers the same names to the code outside it.
//!
//! What is plain Unix, or knows no system at all, is used from those two
//! folders and not written again.

pub mod autostart;
pub mod clipboard;
pub mod clipboard_server;
pub mod color_scheme;
pub mod console;
pub mod delivery;
mod event_loop;
pub mod fonts;
#[path = "../linux/instance.rs"]
pub mod instance;
pub mod key;
#[path = "../linux/key_file.rs"]
pub mod key_file;
pub mod keyboard;
mod layout;
#[path = "../linux/leaving.rs"]
pub mod leaving;
#[path = "../windows/log.rs"]
mod log;
mod microphone;
mod opening;
pub mod pill;
mod window;

use std::ffi::{CString, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use iced::window::settings::PlatformSpecific;

/// The name of the app for the system. The app bundle has to have the same.
pub const APP_ID: &str = "com.alpha.micfloat";

/// What the Settings window tells the system about itself.
pub fn app_window() -> PlatformSpecific {
    PlatformSpecific::default()
}

pub use microphone::may_record;
pub use opening::opened_as_app;
pub use window::dress_window;

/// What the Settings say below the switch for pasting: whether macOS lets
/// MicFloat press the keys. This only looks and asks the user nothing.
pub fn paste_note() -> Option<&'static str> {
    Some(if keyboard::is_allowed(false) {
        "macOS lets MicFloat paste."
    } else {
        "macOS does not let MicFloat paste yet, so the text is only copied. Allow it in System \
         Settings under Privacy & Security, Accessibility."
    })
}

/// What to say when `models_dir` finds no place, to a user and in a terminal.
pub const NO_HOME: &str = "There is no home directory to keep models in.";
pub const NO_MODELS_DIR: &str = "neither MICFLOAT_MODEL_DIR nor HOME is set";

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|dir| dir.is_absolute())
}

/// Where the user's settings live. macOS has one place for the settings and
/// for the data of an app.
pub fn config_dir() -> Option<PathBuf> {
    Some(home()?.join("Library/Application Support"))
}

/// Where the speech models are installed, each in a directory of its own.
pub fn models_dir() -> Option<PathBuf> {
    Some(config_dir()?.join("micfloat/models"))
}

/// Where the log file is. The app Console shows what is in this place.
fn log_dir() -> Option<PathBuf> {
    Some(home()?.join("Library/Logs/micfloat"))
}

/// The longest path of a socket: macOS has 104 bytes for it, and the last one
/// is a zero.
const LONGEST_SOCKET: usize = 103;
/// The longest name that `instance` gives to a socket.
const LONGEST_NAME: &str = "micfloat-settings.sock";

/// The files that only matter while the program runs, closed to other users.
///
/// Not the user's temporary folder, which would be the usual place: macOS
/// takes files away there that nobody has touched for three days, and a helper
/// can wait for longer than that. Only a home with a very long path has to do
/// with it, as the path of a socket has to be short.
fn runtime_dir() -> io::Result<PathBuf> {
    let data = config_dir().ok_or_else(|| io::Error::other("HOME is not set"))?;
    let dir = short_enough(data.join("micfloat/run"), || Some(temporary_dir()?.join("micfloat")));
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    Ok(dir)
}

/// The usual place, or the other one if the path of a socket would get too
/// long there.
fn short_enough(usual: PathBuf, other: impl FnOnce() -> Option<PathBuf>) -> PathBuf {
    if usual.join(LONGEST_NAME).as_os_str().len() <= LONGEST_SOCKET {
        return usual;
    }
    other().unwrap_or(usual)
}

/// The temporary folder of this user, as the system names it. `TMPDIR` can
/// be another one in each terminal, and all roles have to meet in one place.
fn temporary_dir() -> Option<PathBuf> {
    let mut name = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: the pointer and the length are those of `name`.
    let length = unsafe {
        libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, name.as_mut_ptr().cast(), name.len())
    };
    // The length counts the zero at the end.
    if length < 2 || length > name.len() {
        return None;
    }
    name.truncate(length - 1);
    Some(PathBuf::from(OsString::from_vec(name)))
}

/// The bytes that can still be written to the disk that holds `path`.
pub fn free_space(path: &Path) -> Option<u64> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: the path is a C string, and `statvfs` only writes to `facts`,
    // for which all zeros is a valid value.
    let facts = unsafe {
        let mut facts: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut facts) != 0 {
            return None;
        }
        facts
    };
    Some(u64::from(facts.f_bavail) * facts.f_frsize)
}

/// Shows a web page in the user's browser.
pub fn open_link(url: &str) {
    match Command::new("/usr/bin/open").arg(url).spawn() {
        // Waiting for it leaves no dead process behind.
        Ok(mut opener) => drop(thread::spawn(move || opener.wait())),
        Err(error) => eprintln!("micfloat: could not open {url}: {error}"),
    }
}

/// The file to start this program from: for another role, and for the file
/// that starts the helper with the computer. Inside an app bundle it is the
/// one in `Contents/MacOS`.
///
/// macOS tells the path that the program was started with, and tells the same
/// after an update has put a new file there. It can hold the `./` of a
/// terminal, which is taken out. Links stay: an update may change where they
/// lead.
pub fn program() -> io::Result<&'static Path> {
    static PROGRAM: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    PROGRAM
        .get_or_init(|| {
            std::env::current_exe()
                .and_then(std::path::absolute)
                .map_err(|error| error.to_string())
        })
        .as_deref()
        .map_err(|error| io::Error::other(error.clone()))
}

/// Makes a program that is about to be started one of its own: Ctrl+C in the
/// terminal of this one is not for it.
///
/// For its permissions, such as the microphone, macOS still holds the program
/// responsible that started all of this: the app, or the terminal.
pub fn on_its_own(program: &mut Command) -> &mut Command {
    program.process_group(0)
}

/// Opens the Settings window on the given page, as a program of its own that
/// stays when this one ends.
pub fn open_settings(page: &str) -> io::Result<()> {
    on_its_own(Command::new(program()?).args(["settings", page]).stdin(Stdio::null()))
        .spawn()
        .map(drop)
}

/// A file that is there only until this is dropped.
pub struct MemoryFile(PathBuf);

impl Drop for MemoryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Puts data in a file that exists only until it is dropped. Also returns the
/// path to it.
///
/// macOS can open a file without a name again, through `/dev/fd`, but all who
/// do so share one place in it: the speech library, which opens the path more
/// than once, would go on where it stopped reading. So this is a plain file.
/// What a crash leaves behind goes away here, as macOS tidies up its own
/// temporary folder.
pub fn memory_file(data: &[u8]) -> io::Result<(MemoryFile, String)> {
    let dir = temporary_dir().unwrap_or_else(std::env::temp_dir);
    memory_file_in(&dir, data)
}

fn memory_file_in(dir: &Path, data: &[u8]) -> io::Result<(MemoryFile, String)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("micfloat-memory-{}-{count}", std::process::id()));
    let name = path
        .to_str()
        .ok_or_else(|| io::Error::other("the path is not valid Unicode"))?
        .to_owned();
    // A crashed process may have had the same number.
    let _ = fs::remove_file(&path);
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
    // From here on the file goes away, whatever happens.
    let memory = MemoryFile(path);
    file.write_all(data)?;
    Ok((memory, name))
}

/// Lets go of what was read from the files of the program. Nothing to do
/// here: macOS takes such memory back by itself when it is short of it.
pub fn forget_what_was_read() {}

/// Wakes a thread that sleeps in `wait_for`, from another thread. macOS has no
/// `eventfd`: this is a pair of sockets, and a byte in it is a ring.
pub struct Wake {
    bell: UnixStream,
    ear: UnixStream,
}

impl Wake {
    pub fn new() -> io::Result<Self> {
        let (bell, ear) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        ear.set_nonblocking(true)?;
        Ok(Self { bell, ear })
    }

    pub fn descriptor(&self) -> RawFd {
        self.ear.as_raw_fd()
    }

    pub fn ring(&self) {
        // It fails only when there are so many rings already that no more
        // fit, and then the thread wakes anyway.
        let _ = (&self.bell).write(&[1]);
    }

    /// Takes the rings so far, so that the next wait really waits.
    pub fn quiet(&self) {
        let mut rings = [0; 64];
        while (&self.ear).read(&mut rings).is_ok_and(|count| count > 0) {}
    }
}

/// Sleeps until one of the descriptors can be read, or for `patience`.
/// Without it, this sleeps for as long as nothing happens, and costs nothing.
pub fn wait_for(descriptors: &[RawFd], patience: Option<Duration>) {
    if key::is_heard_here() {
        // macOS tells of the key through the event loop of this thread.
        event_loop::wait(descriptors, || poll(descriptors, Some(Duration::ZERO)), patience);
    } else {
        poll(descriptors, patience);
    }
}

/// Returns whether one of the descriptors can be read.
fn poll(descriptors: &[RawFd], patience: Option<Duration>) -> bool {
    let mut waiting: Vec<libc::pollfd> = descriptors
        .iter()
        .map(|fd| libc::pollfd {
            fd: *fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    let patience = patience.map_or(-1, |patience| {
        if patience.is_zero() {
            return 0;
        }
        // Rounded up, so that a wait for less than a millisecond is one.
        patience.as_millis().saturating_add(1).min(i32::MAX as u128) as i32
    });
    // SAFETY: the pointer and the length are those of `waiting`, which lives
    // through the call.
    unsafe {
        libc::poll(
            waiting.as_mut_ptr(),
            waiting.len() as libc::nfds_t,
            patience,
        ) > 0
    }
}

/// Ends the process at once. The usual exit runs the C++ destructors of the
/// speech library, which is not safe while its threads may still be working.
///
/// The helper calls this in a signal handler, where nothing but `_exit` is
/// safe. It never pastes, so it has nothing to wait for.
pub fn quit(code: i32) -> ! {
    if keyboard::has_worked() {
        keyboard::settle();
    }
    // SAFETY: `_exit` takes any status and never returns.
    unsafe { libc::_exit(code) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    #[test]
    fn the_files_are_in_the_library_of_the_user() {
        assert!(config_dir().unwrap().ends_with("Library/Application Support"));
        assert!(models_dir().unwrap().ends_with("Library/Application Support/micfloat/models"));
        assert!(log_dir().unwrap().ends_with("Library/Logs/micfloat"));
    }

    #[test]
    fn sockets_go_where_their_path_is_short_enough() {
        let place = |home: &str| {
            let usual = Path::new(home).join("Library/Application Support/micfloat/run");
            let is_usual = short_enough(usual.clone(), || Some("/tmp/other".into())) == usual;
            // With nowhere else to go it stays, and the error comes later.
            assert_eq!(short_enough(usual.clone(), || None), usual);
            is_usual
        };
        assert!(place("/Users/me"));
        assert!(place(&format!("/Users/{}", "a".repeat(30))));
        assert!(!place(&format!("/Users/{}", "a".repeat(40))));
        // The other place is short enough for every user.
        let other = temporary_dir().unwrap().join("micfloat").join(LONGEST_NAME);
        assert!(other.is_absolute() && other.as_os_str().len() <= LONGEST_SOCKET);
    }

    #[test]
    fn the_program_is_a_file_and_stays_the_same() {
        let program = program().unwrap();
        assert!(program.is_file(), "{}", program.display());
        assert!(std::ptr::eq(program, super::program().unwrap()));
    }

    #[test]
    fn free_space_is_known_where_there_is_a_disk() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|bytes| bytes > 0));
        assert_eq!(free_space(Path::new("/there/is/no/such/place")), None);
    }

    #[test]
    fn a_memory_file_is_for_this_user_only_and_goes_away() {
        let (memory, path) = memory_file(b"some data").unwrap();
        let (other, other_path) = memory_file(b"other data").unwrap();
        assert_ne!(path, other_path);
        // It can be read more than once.
        for _ in 0..2 {
            assert_eq!(fs::read(&path).unwrap(), b"some data");
        }
        assert_eq!(fs::read(&other_path).unwrap(), b"other data");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        drop((memory, other));
        assert!(!Path::new(&path).exists() && !Path::new(&other_path).exists());
    }

    #[test]
    fn a_wake_ends_a_wait_until_it_is_quiet_again() {
        let (first, second) = (Wake::new().unwrap(), Wake::new().unwrap());
        let both = [first.descriptor(), second.descriptor()];
        let short = Duration::from_millis(50);
        let waited = |patience| {
            let start = Instant::now();
            wait_for(&both, patience);
            start.elapsed()
        };
        assert!(waited(Some(short)) >= short);
        // More rings than fit do not block.
        for _ in 0..100_000 {
            second.ring();
        }
        // Would sleep forever.
        waited(None);
        waited(None);
        second.quiet();
        assert!(waited(Some(short)) >= short);
        thread::scope(|scope| {
            scope.spawn(|| first.ring());
            waited(None);
        });
    }
}
