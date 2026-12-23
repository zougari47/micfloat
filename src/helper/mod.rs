//! The helper: a small program that waits in the background for the key and
//! starts and finishes dictations. It only talks to the desktop and starts
//! programs. It never opens a window, a microphone or a speech model.
//!
//! A dictation is the same program without arguments, as when the user
//! starts one in another way, and it is finished as a second launch finishes
//! it. So the helper is not needed for dictating, and the two ways mix.

pub mod presses;
pub mod remote;
pub mod status;

use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::linux;
use crate::linux::instance::{self, Claim};
use crate::linux::shortcuts::{Closed, News, Problem, Shortcuts};
use crate::settings::Settings;
use crate::timing;
use presses::{Action, Event, Presses};
use status::Status;

/// The exit code that says: this desktop gives no global key.
pub const UNSUPPORTED: i32 = 3;

/// What a later launch, or the Settings window, can tell the helper.
pub const QUIT: &str = "quit";
/// Show the desktop's own window for changing the key.
pub const CONFIGURE: &str = "configure";
/// A dictation says this, with the number of its process, when it has
/// nothing left to do but show how it ended.
const OVER: &str = "over";

/// Tells the helper, if one runs, that the dictation of this process is
/// over. Its pill may stay for a moment, and the next press of the key
/// must not wait for that.
pub fn tell_over() {
    instance::tell_helper(&format!("{OVER} {}", std::process::id()));
}

/// The process whose dictation is over, if that is what the words say.
fn over(words: &str) -> Option<u32> {
    words.strip_prefix(OVER)?.strip_prefix(' ')?.parse().ok()
}

/// The process of the dictation that the helper started last, and the flag
/// that says that this dictation has ended.
type Started = Arc<Mutex<Option<(u32, Arc<AtomicBool>)>>>;

/// How long the first wait is before something that failed is tried again.
/// Each wait after it is twice as long, up to `LONGEST_WAIT`.
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// A desktop that has just started its portal again needs a moment.
const SETTLE: Duration = Duration::from_secs(1);
/// How often the bus is tried at the start before the helper gives up.
const BUS_TRIES: u32 = 6;
/// How long a dictation that has just been started may take to listen.
const FINISH_PATIENCE: Duration = Duration::from_secs(2);

/// Waits for the key until told to quit. Returns at once if a helper runs
/// already.
pub fn run() -> Result<i32, String> {
    let instance = match instance::claim_helper() {
        Ok(Claim::First(instance)) => instance,
        Ok(Claim::Told) => return Ok(0),
        Err(error) => return Err(format!("could not check for a running helper: {error}")),
    };
    let program = linux::program().map_err(|error| error.to_string())?.to_path_buf();
    leave_no_files(instance.socket());

    let wake = Arc::new(Wake::new().map_err(|error| error.to_string())?);
    let configure = Arc::new(AtomicBool::new(false));
    let started = Started::default();
    {
        let (wake, configure, started) = (wake.clone(), configure.clone(), started.clone());
        instance
            .on_launch(move |words| match words.as_str() {
                QUIT => leave(0),
                CONFIGURE => {
                    configure.store(true, Ordering::Relaxed);
                    wake.ring();
                }
                // Found out at the next press of the key, like the end of
                // its process.
                words => {
                    if let Some(process) = over(words)
                        && let Some((ours, ended)) = &*started.lock().unwrap()
                        && *ours == process
                    {
                        ended.store(true, Ordering::Relaxed);
                    }
                    // Else somebody only wanted to know whether the helper
                    // is there.
                }
            })
            .map_err(|error| format!("could not listen for commands: {error}"))?;
    }
    leave_on_signals();

    Status::Starting.write();
    let shortcuts = match connect() {
        Ok(shortcuts) => shortcuts,
        Err(Problem::Unsupported(reason)) => return Ok(unsupported(&reason)),
        Err(Problem::Failed(reason)) => {
            remove_status();
            return Err(format!("could not reach the desktop: {reason}"));
        }
    };
    let mut helper = Helper {
        shortcuts,
        program,
        presses: Presses::default(),
        dictation: None,
        started,
        key: None,
        bind_at: Some(Instant::now()),
        wait: FIRST_WAIT,
    };
    let code = helper.serve(&wake, &configure);
    if code != UNSUPPORTED {
        remove_status();
    }
    Ok(code)
}

/// Prints whether a helper runs and what it last told. The exit code is 0 if
/// one runs.
pub fn report() -> i32 {
    let running = instance::tell_helper("");
    let status =
        Status::read().map_or_else(|| "nothing".to_owned(), |status| format!("{status:?}"));
    println!(
        "{}, last status: {status}",
        if running { "running" } else { "not running" }
    );
    i32::from(!running)
}

/// Tells the running helper to end. The exit code is 0 if there was one.
pub fn stop() -> i32 {
    i32::from(!instance::tell_helper(QUIT))
}

/// The bus may not be there yet when the computer has just started.
fn connect() -> Result<Shortcuts, Problem> {
    let mut wait = FIRST_WAIT;
    let mut tries = 1;
    loop {
        match Shortcuts::connect() {
            Err(Problem::Failed(reason)) if tries < BUS_TRIES => {
                eprintln!("micfloat: the desktop is not ready ({reason}), trying again");
                thread::sleep(wait);
                wait = (wait * 2).min(LONGEST_WAIT);
                tries += 1;
            }
            result => return result,
        }
    }
}

fn unsupported(reason: &str) -> i32 {
    Status::Unsupported.write();
    eprintln!(
        "micfloat: this desktop cannot give MicFloat a global key ({reason}). \
         Bind \"Start dictation\" of MicFloat to a key in the system's shortcut settings instead."
    );
    UNSUPPORTED
}

struct Helper {
    shortcuts: Shortcuts,
    /// This program, which is also the one that dictates.
    program: PathBuf,
    presses: Presses,
    /// The last dictation that the helper started.
    dictation: Option<Dictation>,
    /// The same, for the thread that hears a dictation say that it is over.
    started: Started,
    /// The key as the desktop writes it. Empty if the shortcut has no key,
    /// and nothing if the user said no when the desktop asked.
    key: Option<String>,
    /// When to ask the desktop for the key, if that has to be done.
    bind_at: Option<Instant>,
    /// How long to wait if asking fails.
    wait: Duration,
}

/// A dictation that the helper started.
struct Dictation {
    /// Set when its process is gone, or has said that it is over.
    ended: Arc<AtomicBool>,
}

impl Dictation {
    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

impl Helper {
    /// Runs until the bus is gone or the desktop turns out to have no global
    /// keys. Returns the exit code.
    fn serve(&mut self, wake: &Wake, configure: &AtomicBool) -> i32 {
        loop {
            if self.bind_at.is_some_and(|at| Instant::now() >= at)
                && let Err(code) = self.bind()
            {
                return code;
            }
            loop {
                match self.shortcuts.news() {
                    Ok(Some(news)) => self.hear(news),
                    Ok(None) => break,
                    // The user logged out.
                    Err(Closed) => return 0,
                }
            }
            if configure.swap(false, Ordering::Relaxed)
                && let Err(code) = self.configure()
            {
                return code;
            }
            // The helper may sleep for hours now. The code that just ran
            // need not stay in memory for that.
            crate::linux::forget_what_was_read();
            let patience = self
                .bind_at
                .map(|at| at.saturating_duration_since(Instant::now()));
            wait_for(&[self.shortcuts.descriptor(), wake.descriptor()], patience);
            wake.quiet();
        }
    }

    /// Asks the desktop for the key. An error is the exit code.
    fn bind(&mut self) -> Result<(), i32> {
        self.bind_at = None;
        match self.shortcuts.bind(|| Status::Asking.write()) {
            Ok(key) => {
                self.wait = FIRST_WAIT;
                match key.as_deref() {
                    None | Some("") => eprintln!("micfloat: the shortcut has no key yet"),
                    Some(key) => eprintln!("micfloat: waiting for {key}"),
                }
                Status::Ready(key.clone().unwrap_or_default()).write();
                self.key = key;
                Ok(())
            }
            Err(Problem::Unsupported(reason)) => Err(unsupported(&reason)),
            Err(Problem::Failed(reason)) => {
                eprintln!(
                    "micfloat: {reason}, trying again in {} s",
                    self.wait.as_secs()
                );
                Status::Starting.write();
                self.bind_at = Some(Instant::now() + self.wait);
                self.wait = (self.wait * 2).min(LONGEST_WAIT);
                Ok(())
            }
        }
    }

    fn hear(&mut self, news: News) {
        match news {
            News::Down => {
                timing::mark("key down");
                self.key(Event::Down);
            }
            News::Up => {
                timing::mark("key up");
                self.key(Event::Up(Settings::load().shortcut.mode));
            }
            News::Key(key) => {
                eprintln!("micfloat: the key is now {key:?}");
                Status::Ready(key.clone()).write();
                self.key = Some(key);
            }
            News::Lost => {
                eprintln!("micfloat: the desktop let go of the key, asking for it again");
                self.presses.forget_the_key();
                Status::Starting.write();
                self.bind_at = Some(Instant::now() + SETTLE);
            }
        }
    }

    fn key(&mut self, event: Event) {
        let now = Instant::now();
        // A dictation of ours that is over since the key was last touched:
        // it gave its text, the user closed the pill, or it failed or grew
        // too long.
        if self.dictation.as_ref().is_some_and(Dictation::has_ended) {
            self.dictation = None;
            self.presses.handle(Event::Ended, now);
        }
        match self.presses.handle(event, now) {
            Some(Action::Start) => {
                if !self.start() {
                    self.presses.handle(Event::Ended, now);
                }
            }
            Some(Action::Finish) => self.finish(),
            None => {}
        }
    }

    /// Starts a dictation, unless one runs already, however it was started:
    /// then that one is told to finish, as a second launch would, and this
    /// returns false. One that only shows how it ended makes way.
    fn start(&mut self) -> bool {
        if instance::launch_meets_dictation() {
            return false;
        }
        let dictation = Command::new(&self.program)
            .stdin(Stdio::null())
            // The user's Ctrl+C in the helper's terminal is not for it.
            .process_group(0)
            .spawn();
        let mut dictation = match dictation {
            Ok(dictation) => dictation,
            Err(error) => {
                let program = self.program.display();
                eprintln!("micfloat: could not start {program}: {error}");
                return false;
            }
        };
        timing::mark("dictation started");
        let ended = Arc::new(AtomicBool::new(false));
        self.dictation = Some(Dictation {
            ended: ended.clone(),
        });
        *self.started.lock().unwrap() = Some((dictation.id(), ended.clone()));
        // Waiting for it leaves no dead process behind.
        thread::spawn(move || {
            let _ = dictation.wait();
            ended.store(true, Ordering::Relaxed);
            crate::linux::forget_what_was_read();
        });
        true
    }

    /// Tells the dictation that the user is done talking.
    fn finish(&self) {
        let deadline = Instant::now() + FINISH_PATIENCE;
        while !instance::finish_dictation() {
            // A dictation that has just been started may not listen yet. One
            // that is over never will.
            let over = self.dictation.as_ref().is_none_or(Dictation::has_ended);
            if over || Instant::now() >= deadline {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Shows the desktop's window for changing the key. An error is the
    /// exit code.
    fn configure(&mut self) -> Result<(), i32> {
        if self.key.is_none() {
            // The user said no before, and the desktop may ask again now.
            // KDE does not: it keeps the shortcut without a key, to be given
            // one in its settings.
            self.bind()?;
            let has_key = self.key.as_ref().is_some_and(|key| !key.is_empty());
            if has_key || self.bind_at.is_some() {
                return Ok(());
            }
        }
        if let Err(error) = self.shortcuts.configure() {
            eprintln!("micfloat: could not show the key's settings: {error}");
            open_kde_shortcuts();
        }
        Ok(())
    }
}

/// For a KDE whose portal is too old to show the page itself.
fn open_kde_shortcuts() {
    match Command::new("systemsettings").arg("kcm_keys").spawn() {
        Ok(mut settings) => drop(thread::spawn(move || settings.wait())),
        Err(error) => eprintln!("micfloat: could not open the system settings: {error}"),
    }
}

/// Wakes the helper from another thread.
struct Wake(OwnedFd);

impl Wake {
    fn new() -> std::io::Result<Self> {
        // SAFETY: `eventfd` takes no pointers, and the new descriptor
        // belongs to the returned value.
        unsafe {
            let descriptor = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            if descriptor < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self(OwnedFd::from_raw_fd(descriptor)))
        }
    }

    fn descriptor(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    fn ring(&self) {
        let one = 1u64.to_ne_bytes();
        // SAFETY: the buffer is eight bytes long and lives through the call.
        unsafe { libc::write(self.descriptor(), one.as_ptr().cast(), one.len()) };
    }

    /// Takes the rings so far, so that the next wait really waits.
    fn quiet(&self) {
        let mut count = [0u8; 8];
        // SAFETY: the buffer is eight bytes long and lives through the call.
        // The descriptor does not block.
        unsafe { libc::read(self.descriptor(), count.as_mut_ptr().cast(), count.len()) };
    }
}

/// Sleeps until one of the descriptors can be read, or for `patience`.
/// Without it, this sleeps for as long as nothing happens, and costs nothing.
fn wait_for(descriptors: &[RawFd], patience: Option<Duration>) {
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

/// The files to take away when the helper ends.
static FILES: OnceLock<Vec<CString>> = OnceLock::new();

fn leave_no_files(socket: &Path) {
    let name = |path: &Path| CString::new(path.as_os_str().as_bytes()).ok();
    let status = status::path().ok();
    let files = [name(socket), status.as_deref().and_then(name)];
    let _ = FILES.set(files.into_iter().flatten().collect());
}

fn remove_status() {
    if let Ok(path) = status::path() {
        let _ = std::fs::remove_file(path);
    }
}

/// Ends the helper at once, from any thread, and leaves no file behind. A
/// dictation that runs goes on: it is a program of its own.
fn leave(code: i32) -> ! {
    for file in FILES.get().into_iter().flatten() {
        // SAFETY: the name is a C string that lives as long as the program.
        unsafe { libc::unlink(file.as_ptr()) };
    }
    crate::linux::quit(code)
}

/// Ends the helper in the same clean way when it is told to stop: by the
/// desktop at logout, by `kill`, or by Ctrl+C in a terminal.
fn leave_on_signals() {
    extern "C" fn on_signal(_: libc::c_int) {
        // Only `unlink` and `_exit` are called, which is safe in a signal
        // handler, and the list of files is not changed any more.
        leave(0);
    }
    let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler is a function that lives as long as the program.
        unsafe { libc::signal(signal, handler) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dictation_says_which_process_is_over() {
        assert_eq!(over("over 4711"), Some(4711));
        assert_eq!(over(&format!("{OVER} {}", std::process::id())), Some(std::process::id()));
        // The other words of the helper, and words that are not whole.
        for words in ["", QUIT, CONFIGURE, "over", "over ", "over4711", "over -1", "over 12 34", "overt 5"] {
            assert_eq!(over(words), None, "{words:?}");
        }
    }
}
