//! Everything that only works on Windows: the sibling of the folder `linux`. It
//! offers the same names to the code outside it.

pub mod autostart;
pub mod clipboard;
pub mod clipboard_server;
pub mod color_scheme;
pub mod console;
pub mod delivery;
pub mod fonts;
pub mod instance;
pub mod key;
pub mod key_file;
pub mod keyboard;
pub mod leaving;
pub mod pill;
mod pipe;
mod registry;

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{self, null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use iced::window::settings::PlatformSpecific;
use windows_sys::Win32::Foundation::{HANDLE, HWND, WAIT_FAILED};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, GetDiskFreeSpaceExW};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateEventW, GetCurrentProcess, INFINITE,
    ResetEvent, SetEvent, SetProcessWorkingSetSize, TerminateProcess, WaitForMultipleObjects,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON,
    SW_SHOWNORMAL, SendMessageW, WM_SETICON,
};

/// The name of the app for the system.
pub const APP_ID: &str = "com.alpha.micfloat";

/// What the Settings window tells the system about itself.
pub fn app_window() -> PlatformSpecific {
    PlatformSpecific::default()
}

/// The number that `build.rs` gives to the icon.
const ICON: u16 = 1;

/// Gives the open Settings window its icon, in the size of the title bar and
/// in that of the taskbar.
pub fn dress_window(window: u64) {
    let window = window as usize as HWND;
    // SAFETY: Windows checks the window. An icon that is asked for as shared
    // stays for as long as the program.
    unsafe {
        let dpi = GetDpiForWindow(window);
        for (which, measure) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let icon = icon(GetSystemMetricsForDpi(measure, dpi));
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

/// The icon of the program, so many pixels wide. Null if it has none.
fn icon(size: i32) -> HANDLE {
    // SAFETY: a small number stands for a name here. The call may do without
    // the name of the program, and then means this one.
    unsafe {
        let name = ptr::without_provenance(usize::from(ICON));
        LoadImageW(GetModuleHandleW(null()), name, IMAGE_ICON, size, size, LR_SHARED)
    }
}

/// Where data lives that stays on this computer, such as speech models.
pub fn data_dir() -> Option<PathBuf> {
    base_dir("LOCALAPPDATA", "AppData\\Local", |name| std::env::var_os(name))
}

/// What to say when `models_dir` finds no place, to a user and in a terminal.
pub const NO_HOME: &str = "There is no user folder to keep models in.";
pub const NO_MODELS_DIR: &str = "neither MICFLOAT_MODEL_DIR nor LOCALAPPDATA is set";

/// Where the speech models are installed, each in a directory of its own.
pub fn models_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("micfloat\\models"))
}

/// Where the user's settings live.
pub fn config_dir() -> Option<PathBuf> {
    base_dir("APPDATA", "AppData\\Roaming", |name| std::env::var_os(name))
}

/// The files that only matter while the program runs. Like all of the
/// user's profile, Windows closes this place to other users.
fn runtime_dir() -> io::Result<PathBuf> {
    let data = data_dir().ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    let dir = data.join("micfloat\\run");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn base_dir(
    variable: &str,
    default: &str,
    value: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    value(variable)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| Some(PathBuf::from(value("USERPROFILE")?).join(default)))
}

/// The text as Windows wants it: UTF-16, with a zero at the end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// The bytes that can still be written to the disk that holds the directory
/// `path`.
pub fn free_space(path: &Path) -> Option<u64> {
    let path = wide(path);
    let mut free = 0;
    // SAFETY: the path ends in a zero, and the call only writes to `free`.
    let known = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, null_mut(), null_mut()) };
    (known != 0).then_some(free)
}

/// Shows a web page in the user's browser.
pub fn open_link(url: &str) {
    let (open, page) = (wide("open"), wide(url));
    // SAFETY: both texts end in a zero and live through the call.
    let answer = unsafe {
        ShellExecuteW(null_mut(), open.as_ptr(), page.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
    // Windows says so: more than 32 is success, the rest are error codes.
    let code = answer as usize;
    if code <= 32 {
        eprintln!("micfloat: could not open {url}: error {code}");
    }
}

/// The file to start this program from: for another role, and for the entry
/// that starts the helper with the computer.
///
/// Windows does not let an update write over a program that runs, but lets
/// it rename the file. So an update has to move the old file aside, such as
/// to `micfloat.old.exe`, and put the new one in its place. `main` asks first,
/// so that this is the path from before: it then starts the new program.
pub fn program() -> io::Result<&'static Path> {
    static PROGRAM: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    PROGRAM
        .get_or_init(|| std::env::current_exe().map_err(|error| error.to_string()))
        .as_deref()
        .map_err(|error| io::Error::other(error.clone()))
}

/// Makes a program that is about to be started one of its own: Ctrl+C in the
/// terminal of this one, or closing it, is not for it. It gets no window of
/// a terminal either.
pub fn on_its_own(program: &mut Command) -> &mut Command {
    program
        .env(console::ON_ITS_OWN, "1")
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
}

/// Opens the Settings window on the given page, as a program of its own that
/// stays when this one ends.
pub fn open_settings(page: &str) -> io::Result<()> {
    on_its_own(Command::new(program()?).args(["settings", page]).stdin(Stdio::null()))
        .spawn()
        .map(drop)
}

/// A file that is there only until this is dropped.
pub struct MemoryFile {
    /// Open for reading, and closed before the file is taken away.
    file: Option<File>,
    path: PathBuf,
}

impl Drop for MemoryFile {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
    }
}

/// How the names of these files begin.
const MEMORY_FILE: &str = "memory-";
/// No program needs such a file for this long. An older one is what a crash
/// left behind.
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// Puts data in a file that exists only until it is dropped. Also returns
/// the path to it.
///
/// Windows has no files without a name. It can delete a file when its last
/// handle is closed, but such a handle keeps out everyone who does not agree
/// to the deletion, and the speech library, which opens the path, does not.
/// So this is a plain file, and `MemoryFile` takes it away.
pub fn memory_file(data: &[u8]) -> io::Result<(MemoryFile, String)> {
    memory_file_in(&runtime_dir()?, data)
}

fn memory_file_in(dir: &Path, data: &[u8]) -> io::Result<(MemoryFile, String)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    take_away_what_was_left(dir);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{MEMORY_FILE}{}-{count}", std::process::id()));
    let name = path
        .to_str()
        .ok_or_else(|| io::Error::other("the path is not valid Unicode"))?
        .to_owned();
    // A crashed process may have had the same number.
    let _ = fs::remove_file(&path);
    let mut written = File::create_new(&path)?;
    // From here on the file goes away, whatever happens.
    let mut memory = MemoryFile { file: None, path };
    let result = written.write_all(data);
    drop(written);
    result?;
    // While this is open, others can read the file but not change it.
    let reading = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&memory.path)?;
    memory.file = Some(reading);
    Ok((memory, name))
}

fn take_away_what_was_left(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(MEMORY_FILE);
        let written = entry.metadata().and_then(|facts| facts.modified());
        if ours && written.is_ok_and(|written| is_left_behind(written, SystemTime::now())) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn is_left_behind(written: SystemTime, now: SystemTime) -> bool {
    now.duration_since(written).is_ok_and(|age| age > LEFT_BEHIND)
}

/// Lets go of the memory that the program does not use at the moment. What
/// is needed again comes back by itself. For a program that then sleeps for
/// hours.
pub fn forget_what_was_read() {
    // SAFETY: the call takes no pointers. Twice the largest number asks for
    // this and changes no limits.
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

/// A new event that is not set, and stays set once it is.
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: the call may do without all its pointers, and the new handle
    // belongs to the returned value.
    unsafe {
        let event = CreateEventW(null(), 1, 0, null());
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(event))
    }
}

/// Wakes a thread that sleeps in `wait_for`, from another thread.
pub struct Wake(OwnedHandle);

impl Wake {
    pub fn new() -> io::Result<Self> {
        event().map(Self)
    }

    pub fn descriptor(&self) -> RawHandle {
        self.0.as_raw_handle()
    }

    pub fn ring(&self) {
        // SAFETY: the handle is an event that lives as long as this.
        unsafe { SetEvent(self.descriptor()) };
    }

    /// Takes the rings so far, so that the next wait really waits.
    pub fn quiet(&self) {
        // SAFETY: the handle is an event that lives as long as this.
        unsafe { ResetEvent(self.descriptor()) };
    }
}

/// How long to wait when Windows refuses to.
const REFUSED: Duration = Duration::from_millis(100);

/// Sleeps until one of the handles, such as events, is set, or for
/// `patience`. Without it, this sleeps for as long as nothing happens, and
/// costs nothing. Windows waits for at most 64 handles.
pub fn wait_for(descriptors: &[RawHandle], patience: Option<Duration>) {
    // SAFETY: the pointer and the length are those of the slice.
    let answer = unsafe {
        WaitForMultipleObjects(
            descriptors.len() as u32,
            descriptors.as_ptr(),
            0,
            milliseconds(patience),
        )
    };
    if answer == WAIT_FAILED {
        // Callers wait in a loop, which must not become a busy one.
        thread::sleep(patience.unwrap_or(REFUSED).min(REFUSED));
    }
}

/// The time as Windows takes it. Rounded up, so that a wait for less than a
/// millisecond is one.
fn milliseconds(patience: Option<Duration>) -> u32 {
    patience.map_or(INFINITE, |patience| {
        // The largest number means forever.
        patience.as_millis().saturating_add(1).min(u128::from(INFINITE - 1)) as u32
    })
}

/// Ends the process at once. The usual exit runs the C++ destructors of the
/// speech library, which is not safe while its threads may still be working.
/// Only a paste may finish first: it puts the user's clipboard back.
pub fn quit(code: i32) -> ! {
    keyboard::settle();
    // SAFETY: this ends the process itself, and takes any code.
    unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
    // Not reached.
    std::process::abort()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn the_places_of_the_files_come_from_windows() {
        let set = |name: &str| match name {
            "APPDATA" => Some("D:\\Roaming".into()),
            "USERPROFILE" => Some("C:\\Users\\me".into()),
            _ => None,
        };
        let place = |variable, default| base_dir(variable, default, set).unwrap();
        assert_eq!(place("APPDATA", "AppData\\Roaming"), Path::new("D:\\Roaming"));
        assert_eq!(
            place("LOCALAPPDATA", "AppData\\Local"),
            Path::new("C:\\Users\\me\\AppData\\Local")
        );
        // A place that depends on the current directory is none.
        let odd = |name: &str| (name == "APPDATA").then(|| "here".into());
        assert_eq!(base_dir("APPDATA", "AppData\\Roaming", odd), None);
        assert!(models_dir().unwrap().ends_with("micfloat\\models"));
    }

    #[test]
    fn the_program_is_a_file_and_stays_the_same() {
        let program = program().unwrap();
        assert!(program.is_file(), "{}", program.display());
        assert!(std::ptr::eq(program, super::program().unwrap()));
    }

    /// The tests have the same manifest as the program.
    #[test]
    fn windows_has_read_the_manifest() {
        use windows_sys::Win32::Globalization::GetACP;
        use windows_sys::Win32::UI::HiDpi::{
            AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            GetThreadDpiAwarenessContext,
        };
        const UTF_8: u32 = 65001;
        // SAFETY: the calls take nothing, or a value of Windows.
        let (page, sharp) = unsafe {
            let context = GetThreadDpiAwarenessContext();
            let wanted = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
            (GetACP(), AreDpiAwarenessContextsEqual(context, wanted))
        };
        assert_eq!(page, UTF_8);
        assert_ne!(sharp, 0);
    }

    #[test]
    fn the_program_has_its_icon() {
        for size in [16, 24, 32, 48, 256] {
            assert!(!icon(size).is_null(), "{size}");
        }
    }

    #[test]
    fn free_space_is_known_where_there_is_a_disk() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|bytes| bytes > 0));
        assert_eq!(free_space(Path::new("C:\\there\\is\\no\\such\\place")), None);
    }

    #[test]
    fn forgetting_what_was_read_keeps_the_program_running() {
        let kept = vec![7u8; 100_000];
        forget_what_was_read();
        assert!(kept.iter().all(|byte| *byte == 7));
    }

    #[test]
    fn a_memory_file_can_be_read_and_goes_away() {
        let dir = std::env::temp_dir().join(format!("micfloat-memory-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let (memory, path) = memory_file_in(&dir, b"some data").unwrap();
        let (other, other_path) = memory_file_in(&dir, b"other data").unwrap();
        assert_ne!(path, other_path);
        // As the speech library does it: a reader that does not agree to
        // the deletion of the file.
        let library = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path);
        drop(library.unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"some data");
        assert_eq!(fs::read(&other_path).unwrap(), b"other data");
        // Nobody can change it.
        assert!(fs::write(&path, "changed").is_err());
        drop((memory, other));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_old_memory_files_were_left_behind() {
        let now = SystemTime::now();
        assert!(!is_left_behind(now, now));
        assert!(!is_left_behind(now - LEFT_BEHIND, now));
        assert!(is_left_behind(now - LEFT_BEHIND * 2, now));
        // The clock was changed.
        assert!(!is_left_behind(now + LEFT_BEHIND * 2, now));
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
        second.ring();
        second.ring();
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

    #[test]
    fn times_are_rounded_up_and_never_forever() {
        assert_eq!(milliseconds(None), INFINITE);
        assert_eq!(milliseconds(Some(Duration::ZERO)), 1);
        assert_eq!(milliseconds(Some(Duration::from_micros(1500))), 2);
        assert_eq!(milliseconds(Some(Duration::MAX)), INFINITE - 1);
    }
}
