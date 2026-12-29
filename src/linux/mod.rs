//! Everything that only works on Linux. `desktop` finds out which kind of
//! desktop this is. What is in `x11` is for desktops without layer-shell;
//! the rest is shared, or is the Wayland way of doing the same.

pub mod autostart;
pub mod clipboard;
pub mod clipboard_server;
pub mod color_scheme;
pub mod delivery;
pub mod desktop;
pub mod fonts;
pub mod instance;
pub mod key;
pub mod key_file;
pub mod keyboard;
mod kwin_keys;
pub mod leaving;
pub mod pill;
pub mod portal;
pub mod shortcuts;
pub mod x11;

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use iced::window::{Window, settings::PlatformSpecific};

/// The name the desktop knows the app by. There has to be an installed desktop
/// file with this name: see `packaging/linux`.
pub const APP_ID: &str = "com.alpha.micfloat";

/// Where installed data such as speech models lives.
pub fn data_dir() -> Option<PathBuf> {
    base_dir("XDG_DATA_HOME", ".local/share")
}

/// What to say when `models_dir` finds no place, to a user and in a terminal.
pub const NO_HOME: &str = "There is no home directory to keep models in.";
pub const NO_MODELS_DIR: &str = "neither MICFLOAT_MODEL_DIR nor HOME is set";

/// Where the speech models are installed, each in a directory of its own.
pub fn models_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("micfloat/models"))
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
    Some(facts.f_bavail as u64 * facts.f_frsize as u64)
}

/// Shows a web page in the user's browser.
pub fn open_link(url: &str) {
    match Command::new("xdg-open").arg(url).spawn() {
        // Waiting for it leaves no dead process behind.
        Ok(mut opener) => drop(thread::spawn(move || opener.wait())),
        Err(error) => eprintln!("micfloat: could not open {url}: {error}"),
    }
}

/// What Linux writes after the name of a program file that is gone.
const DELETED: &str = " (deleted)";

/// The file to start this program from: for another role, and for the file
/// that starts the helper with the computer.
///
/// `main` asks first, so that the path is worked out while it is right. An
/// update puts a new file in the place of the program, and from then on the
/// system says that the file of this process was deleted. The path from the
/// start stays good, and starts the new program.
pub fn program() -> io::Result<&'static Path> {
    static PROGRAM: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    PROGRAM
        .get_or_init(|| match std::env::current_exe() {
            Ok(named) => Ok(startable(named, Path::exists)),
            Err(error) => Err(error.to_string()),
        })
        .as_deref()
        .map_err(|error| io::Error::other(error.clone()))
}

/// The path to start the program from, given what the system calls its file.
/// For a process whose file was replaced before it asked, that is the place
/// where the file was: the name without the system's note.
fn startable(named: PathBuf, exists: impl Fn(&Path) -> bool) -> PathBuf {
    if exists(&named) {
        return named;
    }
    match named.as_os_str().as_bytes().strip_suffix(DELETED.as_bytes()) {
        Some(place) if !place.is_empty() => PathBuf::from(OsStr::from_bytes(place)),
        _ => named,
    }
}

/// Makes a program that is about to be started one of its own: Ctrl+C in the
/// terminal of this one is not for it.
pub fn on_its_own(program: &mut Command) -> &mut Command {
    program.process_group(0)
}

/// What the Settings window tells the desktop about itself.
pub fn app_window() -> PlatformSpecific {
    PlatformSpecific {
        application_id: APP_ID.into(),
        ..PlatformSpecific::default()
    }
}

/// Does for the open Settings window what iced leaves undone. Nothing here:
/// the desktop finds the icon through the desktop file.
pub fn dress_window(_window: &dyn Window) {}

/// Whether the user opened the program as an app, which shows the Settings.
/// The app menu says itself which of the two it wants.
pub fn opened_as_app() -> bool {
    false
}

/// Whether the system lets this program hear the microphone. Only macOS has a
/// permission that has to be asked for.
pub fn may_record(_on_question: impl Fn()) -> Result<(), String> {
    Ok(())
}

/// What the Settings say below the switch for pasting. Nothing here.
pub fn paste_note() -> Option<&'static str> {
    None
}

/// Opens the Settings window on the given page, as a program of its own that
/// stays when this one ends.
pub fn open_settings(page: &str) -> io::Result<()> {
    on_its_own(Command::new(program()?).args(["settings", page]).stdin(Stdio::null()))
        .spawn()
        .map(drop)
}

/// Where the user's settings live.
pub fn config_dir() -> Option<PathBuf> {
    base_dir("XDG_CONFIG_HOME", ".config")
}

/// The files that only matter while the program runs.
fn runtime_dir() -> io::Result<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))
}

/// Where the program remembers things between runs.
fn state_dir() -> Option<PathBuf> {
    base_dir("XDG_STATE_HOME", ".local/state")
}

fn base_dir(variable: &str, default: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(default)))
}

/// Puts data in a file that exists only in memory and only until it is dropped.
/// Also returns a path to it, which works in this process.
pub fn memory_file(data: &[u8]) -> io::Result<(File, String)> {
    // SAFETY: the name is a C string, and the new descriptor belongs to `file`.
    let mut file = unsafe {
        let descriptor = libc::memfd_create(c"micfloat".as_ptr(), libc::MFD_CLOEXEC);
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_fd(descriptor)
    };
    file.write_all(data)?;
    let path = format!("/proc/self/fd/{}", file.as_raw_fd());
    Ok((file, path))
}

/// Lets go of the parts of the program that are in memory only because they
/// were run or read. What is needed again comes back by itself, from the copy
/// of the files that the system keeps anyway. For a program that then sleeps
/// for hours.
pub fn forget_what_was_read() {
    let Ok(maps) = std::fs::read_to_string("/proc/self/smaps") else {
        return;
    };
    for (start, end) in unchanged_file_parts(&maps) {
        // SAFETY: the range is a whole mapping of this process, read a moment
        // ago. Every page in it is still as in its file, so the advice loses
        // nothing: the next use reads the page from the file again.
        unsafe { libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_DONTNEED) };
    }
}

/// The address ranges, in the text of `/proc/self/smaps`, that come from a
/// file, cannot be written to, and hold no page that was ever changed.
fn unchanged_file_parts(smaps: &str) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    // The range of the mapping that the lines are about, if it is wanted.
    let mut wanted = None;
    for line in smaps.lines() {
        let mut words = line.split_ascii_whitespace();
        let Some(first) = words.next() else { continue };
        if let Some(pages) = first.strip_suffix(':') {
            // A fact about the mapping, such as "Anonymous:  0 kB". Changed
            // pages are no longer the file's: they count as anonymous.
            if pages == "Anonymous"
                && words.next() == Some("0")
                && let Some(range) = wanted.take()
            {
                parts.push(range);
            }
            continue;
        }
        // The first line of a mapping: "start-end r-xp offset device inode /path".
        let address = |text| usize::from_str_radix(text, 16).ok();
        let range = first
            .split_once('-')
            .and_then(|(start, end)| Some((address(start)?, address(end)?)));
        let flags = words.next().unwrap_or_default();
        let from_a_file = words.nth(3).is_some_and(|path| path.starts_with('/'));
        let read_only = flags.starts_with('r') && !flags.contains('w') && flags.ends_with('p');
        wanted = range.filter(|(start, end)| from_a_file && read_only && start < end);
    }
    parts
}

/// Wakes a thread that sleeps in `wait_for`, from another thread.
pub struct Wake(OwnedFd);

impl Wake {
    pub fn new() -> io::Result<Self> {
        // SAFETY: `eventfd` takes no pointers, and the new descriptor
        // belongs to the returned value.
        unsafe {
            let descriptor = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            if descriptor < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(OwnedFd::from_raw_fd(descriptor)))
        }
    }

    pub fn descriptor(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    pub fn ring(&self) {
        let one = 1u64.to_ne_bytes();
        // SAFETY: the buffer is eight bytes long and lives through the call.
        unsafe { libc::write(self.descriptor(), one.as_ptr().cast(), one.len()) };
    }

    /// Takes the rings so far, so that the next wait really waits.
    pub fn quiet(&self) {
        let mut count = [0u8; 8];
        // SAFETY: the buffer is eight bytes long and lives through the call.
        // The descriptor does not block.
        unsafe { libc::read(self.descriptor(), count.as_mut_ptr().cast(), count.len()) };
    }
}

/// Sleeps until one of the descriptors can be read, or for `patience`.
/// Without it, this sleeps for as long as nothing happens, and costs nothing.
pub fn wait_for(descriptors: &[RawFd], patience: Option<Duration>) {
    let mut waiting: Vec<libc::pollfd> = descriptors
        .iter()
        .map(|fd| libc::pollfd {
            fd: *fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    let patience = patience.map_or(-1, |patience| {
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
        )
    };
}

/// Ends the process at once. The usual exit runs the C++ destructors of the
/// speech library, which is not safe while its threads may still be working.
pub fn quit(code: i32) -> ! {
    // SAFETY: `_exit` takes any status and never returns.
    unsafe { libc::_exit(code) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_started_from_the_place_of_a_replaced_file() {
        let gone = |_: &Path| false;
        let there = |_: &Path| true;
        let replaced = || PathBuf::from("/home/me/.local/bin/micfloat (deleted)");
        assert_eq!(
            startable(replaced(), gone),
            Path::new("/home/me/.local/bin/micfloat")
        );
        // A file that really has such a name keeps it.
        assert_eq!(startable(replaced(), there), replaced());
        let usual = || PathBuf::from("/usr/bin/micfloat");
        assert_eq!(startable(usual(), there), usual());
        // The program was removed: there is nothing better than its old path.
        assert_eq!(startable(usual(), gone), usual());
        assert_eq!(
            startable(PathBuf::from(" (deleted)"), gone),
            Path::new(" (deleted)")
        );
    }

    #[test]
    fn the_program_is_a_file_and_stays_the_same() {
        let program = program().unwrap();
        assert!(program.is_file(), "{}", program.display());
        assert!(std::ptr::eq(program, super::program().unwrap()));
    }

    #[test]
    fn only_unchanged_read_only_parts_of_files_are_forgotten() {
        let smaps = "\
55d0a1000000-55d0a1400000 r--p 00000000 103:02 1234 /usr/bin/micfloat
Size:               4096 kB
Rss:                3000 kB
Anonymous:             0 kB
VmFlags: rd mr mw me
55d0a1400000-55d0a3000000 r-xp 00400000 103:02 1234 /usr/bin/micfloat
Rss:               20000 kB
Anonymous:             0 kB
55d0a3000000-55d0a3200000 r--p 02000000 103:02 1234 /usr/bin/micfloat
Rss:                1500 kB
Anonymous:          1500 kB
55d0a3200000-55d0a3210000 rw-p 02200000 103:02 1234 /usr/bin/micfloat
Anonymous:             0 kB
55d0a4000000-55d0a4100000 rw-p 00000000 00:00 0 [heap]
Anonymous:           300 kB
7f0000000000-7f0000100000 r-xp 00000000 103:02 77 /usr/lib/libc.so.6
Anonymous:             0 kB
7f0000200000-7f0000300000 r--s 00000000 103:02 78 /usr/share/shared.cache
Anonymous:             0 kB
7ffd00000000-7ffd00002000 r-xp 00000000 00:00 0 [vdso]
Anonymous:             0 kB
7ffd00004000-7ffd00006000 r--p 00000000 00:00 0
Anonymous:             0 kB
";
        let parts = [
            (0x55d0a1000000, 0x55d0a1400000),
            (0x55d0a1400000, 0x55d0a3000000),
            (0x7f0000000000, 0x7f0000100000),
        ];
        assert_eq!(unchanged_file_parts(smaps), parts);
        assert!(unchanged_file_parts("").is_empty());
        assert!(unchanged_file_parts("nonsense\nAnonymous: 0 kB\n").is_empty());
    }

    #[test]
    fn forgetting_what_was_read_keeps_the_program_running() {
        const KEPT: &str = "still here";
        forget_what_was_read();
        // The text and this code were just forgotten, and come back.
        assert_eq!(KEPT.len(), 10);
        assert!(free_space(&std::env::temp_dir()).is_some());
    }

    #[test]
    fn free_space_is_known_where_there_is_a_disk() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|bytes| bytes > 0));
        assert_eq!(free_space(Path::new("/there/is/no/such/place")), None);
    }
}
