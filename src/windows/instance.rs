//! Makes sure only one dictation runs, and lets a second launch end it. The
//! Settings window and the helper use the same idea, each with a place of its
//! own, to stay single.
//!
//! The lock file decides who is first. Windows releases it however the
//! process ends. The words between two processes go through a named pipe,
//! which goes away with its process: see `pipe.rs`.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use super::pipe::{self, Pipe};
use super::runtime_dir;

pub enum Claim {
    /// This process does the work.
    First(Instance),
    /// Another process does it already and has been told about this launch.
    Told,
}

pub struct Instance {
    lock: File,
    /// Where the first caller arrives, until `on_launch` takes it.
    place: Mutex<Option<Pipe>>,
    socket: PathBuf,
}

/// How long a second launch may take to say its words, and the first
/// process to answer them.
const WORDS_TIMEOUT: Duration = Duration::from_secs(1);
/// How often a launch tries for a place that is taken by a process which
/// cannot be told yet, or no more, and how long it waits in between.
const TRIES: u32 = 20;
const TRY_AGAIN: Duration = Duration::from_millis(10);

const DICTATION: &str = "micfloat";
const HELPER: &str = "micfloat-helper";

/// The words that only finish a dictation. A launch says no words: it
/// finishes a dictation that takes in speech, and takes the place of one
/// that only shows how it ended.
pub const FINISH: &str = "finish";
/// What a process that makes way answers, once its place is free.
const FREE: &str = "free";

/// For a dictation. The other process takes a second launch as "finish",
/// or makes way for it: see `Instance::on_launch_or_leave`.
pub fn claim() -> io::Result<Claim> {
    claim_in(&runtime_dir()?, DICTATION, "")
}

/// For the Settings window. The other process takes a second launch as "show
/// yourself", and gets `words`: the page to show, or nothing.
pub fn claim_settings(words: &str) -> io::Result<Claim> {
    // Windows lets only the program that the user has just started, which is
    // this one, come to the front. It may pass that on to the open window.
    // SAFETY: the call takes a number.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    claim_in(&runtime_dir()?, "micfloat-settings", words)
}

/// For the helper that waits for the key. The other process takes the words
/// as a command, and no words as a question whether it is there.
pub fn claim_helper() -> io::Result<Claim> {
    claim_in(&runtime_dir()?, HELPER, "")
}

/// Tells the running dictation that the user is done talking. One that is
/// over already, and only shows how it ended, ignores this. False if no
/// dictation listens.
pub fn finish_dictation() -> bool {
    runtime_dir().is_ok_and(|dir| say(&pipe_name(&dir, DICTATION), FINISH).is_ok())
}

/// Meets the running dictation as a second launch does: it finishes. False
/// if there is no dictation in the way of a new one: none listens, or the
/// one that did only showed how it ended, and has made way.
pub fn launch_meets_dictation() -> bool {
    let pipe = runtime_dir().map(|dir| pipe_name(&dir, DICTATION));
    pipe.is_ok_and(|pipe| ask(&pipe, "").is_ok_and(|answer| answer != FREE))
}

/// Gives the helper a command, or with no words only finds out whether it
/// runs. False if no helper listens.
pub fn tell_helper(words: &str) -> bool {
    runtime_dir().is_ok_and(|dir| say(&pipe_name(&dir, HELPER), words).is_ok())
}

/// A file in the same place as the files of the helper.
pub fn helper_file(suffix: &str) -> io::Result<PathBuf> {
    Ok(runtime_dir()?.join(format!("{HELPER}.{suffix}")))
}

/// The pipe that belongs to a lock file. All pipes of the computer are in one
/// place, so the name also stands for the directory, which is another one
/// for each user and each test.
fn pipe_name(dir: &Path, name: &str) -> String {
    // FNV-1a, short and the same in every version of the program.
    let hash = dir.as_os_str().as_encoded_bytes().iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{}{name}-{hash:016x}", pipe::PLACE)
}

fn claim_in(dir: &Path, name: &str, words: &str) -> io::Result<Claim> {
    let pipe = pipe_name(dir, name);
    let mut tries = 0;
    loop {
        tries += 1;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(format!("{name}.lock")))?;
        let error = if lock.try_lock().is_ok() {
            match Pipe::open(&pipe, true) {
                Ok(place) => {
                    return Ok(Claim::First(Instance {
                        lock,
                        place: Mutex::new(Some(place)),
                        socket: pipe.into(),
                    }));
                }
                // The process that was here before lets go of its pipe
                // a moment after the lock.
                Err(error) => error,
            }
        } else {
            match ask(&pipe, words) {
                // The other process made way: its place is free now.
                Ok(answer) if answer == FREE && tries < TRIES => continue,
                Ok(_) => return Ok(Claim::Told),
                // It has had its time.
                Err(error) if pipe::is_busy(&error) => return Err(error),
                // The first process may have the lock but not the pipe yet,
                // or it is just leaving.
                Err(error) => error,
            }
        };
        // Not kept while this sleeps.
        drop(lock);
        if tries >= TRIES {
            return Err(error);
        }
        thread::sleep(TRY_AGAIN);
    }
}

/// Connecting is the message. The words, if any, say more. They arrive even
/// if this process ends right after.
fn say(pipe: &str, words: &str) -> io::Result<()> {
    Pipe::call(pipe, WORDS_TIMEOUT)?.say(words, WORDS_TIMEOUT)
}

/// The same, and waits for what the other process answers: nothing, if it
/// took the message and stays.
fn ask(pipe: &str, words: &str) -> io::Result<String> {
    let caller = Pipe::call(pipe, WORDS_TIMEOUT)?;
    caller.say(words, WORDS_TIMEOUT)?;
    Ok(caller.hear(WORDS_TIMEOUT).unwrap_or_default())
}

impl Instance {
    /// Where later launches reach this one.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Calls `on_launch`, from another thread, for every later launch, with
    /// the words of that launch.
    pub fn on_launch(&self, on_launch: impl Fn(String) + Send + 'static) -> io::Result<()> {
        self.on_launch_or_leave(
            move |words| {
                on_launch(words);
                false
            },
            || {},
        )
    }

    /// The same, for a process that can make way. As long as `on_launch`
    /// returns false, the process has taken the launch as a message and
    /// stays. When it returns true, the process gives up its place: the
    /// later launch is told that the place is free, and then `leave` is
    /// called, which is to end the process.
    pub fn on_launch_or_leave(
        &self,
        on_launch: impl Fn(String) -> bool + Send + 'static,
        leave: impl FnOnce() + Send + 'static,
    ) -> io::Result<()> {
        let mut place = self
            .place
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| io::Error::other("launches are listened to already"))?;
        // The lock is held by the open file, whichever of its handles
        // lets go of it.
        let lock = self.lock.try_clone()?;
        let name = self.socket.to_string_lossy().into_owned();
        thread::spawn(move || {
            while place.wait_for_caller().is_ok() {
                // Made first, so that the next caller finds a place too.
                let next = Pipe::open(&name, false);
                // Words that do not arrive whole count as none.
                if !on_launch(place.hear(WORDS_TIMEOUT).unwrap_or_default()) {
                    // Closes the pipe of this caller, which ends its wait.
                    drop(place);
                    place = match next.or_else(|_| Pipe::open(&name, false)) {
                        Ok(next) => next,
                        Err(error) => {
                            eprintln!("micfloat: cannot hear later launches: {error}");
                            return;
                        }
                    };
                    continue;
                }
                // In this order: whoever gets the lock next wants a pipe of
                // its own with this name.
                drop(next);
                let _ = lock.unlock();
                let _ = place.say(FREE, WORDS_TIMEOUT);
                drop(place);
                leave();
                return;
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    fn first(claim: io::Result<Claim>) -> Instance {
        match claim.unwrap() {
            Claim::First(instance) => instance,
            Claim::Told => panic!("another instance is running"),
        }
    }

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("micfloat-test-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn every_directory_and_role_has_a_pipe_of_its_own() {
        let one = pipe_name(Path::new("C:\\one"), "micfloat");
        // An older helper has to find the pipe of a newer program.
        assert_eq!(one, pipe_name(Path::new("C:\\one"), "micfloat"));
        assert!(one.starts_with("\\\\.\\pipe\\micfloat-"), "{one}");
        assert_ne!(one, pipe_name(Path::new("C:\\two"), "micfloat"));
        assert_ne!(one, pipe_name(Path::new("C:\\one"), "micfloat-helper"));
    }

    #[test]
    fn second_launch_ends_the_first() {
        let dir = dir("launch");
        let instance = first(claim_in(&dir, "micfloat", ""));
        let (sender, finished) = mpsc::channel();
        instance
            .on_launch(move |words| sender.send(words).unwrap())
            .unwrap();
        let second = Duration::from_secs(1);
        for words in ["", "models"] {
            assert!(matches!(
                claim_in(&dir, "micfloat", words).unwrap(),
                Claim::Told
            ));
            assert_eq!(finished.recv_timeout(second).unwrap(), words);
        }
        // One that does not wait for an answer is heard as well.
        say(&pipe_name(&dir, "micfloat"), FINISH).unwrap();
        assert_eq!(finished.recv_timeout(second).unwrap(), FINISH);
        // Nobody listens where there is no instance.
        assert!(say(&pipe_name(&dir, "micfloat-helper"), "quit").is_err());
        // The Settings window does not get in the way of a dictation.
        let settings = first(claim_in(&dir, "micfloat-settings", ""));
        assert!(finished.try_recv().is_err());
        drop(settings);
        // What it leaves is not in the way of the next one.
        drop(first(claim_in(&dir, "micfloat-settings", "")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_launch_is_heard_that_came_before_anybody_listened() {
        let dir = dir("early");
        let instance = first(claim_in(&dir, "micfloat", ""));
        say(&pipe_name(&dir, "micfloat"), "models").unwrap();
        let (sender, heard) = mpsc::channel();
        instance
            .on_launch(move |words| sender.send(words).unwrap())
            .unwrap();
        assert_eq!(heard.recv_timeout(Duration::from_secs(1)).unwrap(), "models");
        assert!(instance.on_launch(drop).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_process_that_is_done_makes_way_for_a_later_launch() {
        let dir = dir("way");
        let pipe = pipe_name(&dir, "micfloat");

        let old = first(claim_in(&dir, "micfloat", ""));
        let done = Arc::new(AtomicBool::new(false));
        let (sender, heard) = mpsc::channel();
        let (left, has_left) = mpsc::channel();
        {
            let done = done.clone();
            // While it works a launch finishes it. Once it is done, a
            // launch gets its place, but not one that only says "finish".
            let on_launch = move |words: String| {
                let leaves = done.load(Ordering::Relaxed) && words != FINISH;
                sender.send(words).unwrap();
                leaves
            };
            old.on_launch_or_leave(on_launch, move || left.send(()).unwrap())
                .unwrap();
        }
        let second = Duration::from_secs(1);

        // At work: both are messages, and the place stays taken.
        assert!(matches!(claim_in(&dir, "micfloat", "").unwrap(), Claim::Told));
        assert_eq!(heard.recv_timeout(second).unwrap(), "");
        assert_eq!(ask(&pipe, FINISH).unwrap(), "");
        assert_eq!(heard.recv_timeout(second).unwrap(), FINISH);
        assert!(has_left.try_recv().is_err());

        // Done: "finish" changes nothing, and a launch takes the place.
        done.store(true, Ordering::Relaxed);
        assert_eq!(ask(&pipe, FINISH).unwrap(), "");
        assert_eq!(heard.recv_timeout(second).unwrap(), FINISH);
        assert!(has_left.try_recv().is_err());
        let next = first(claim_in(&dir, "micfloat", ""));
        assert_eq!(heard.recv_timeout(second).unwrap(), "");
        has_left.recv_timeout(second).unwrap();

        // The one that left does not take the place away when it ends.
        drop(old);
        let (sender, heard) = mpsc::channel();
        next.on_launch(move |words| sender.send(words).unwrap())
            .unwrap();
        assert!(matches!(claim_in(&dir, "micfloat", "again").unwrap(), Claim::Told));
        assert_eq!(heard.recv_timeout(second).unwrap(), "again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_launch_gives_up_on_a_place_that_is_taken_but_never_answers() {
        let dir = dir("deaf");
        // Somebody has the lock and no pipe.
        let lock = File::create(dir.join("micfloat.lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(claim_in(&dir, "micfloat", "").is_err());
        drop(lock);
        // Somebody has the pipe and no lock.
        let pipe = Pipe::open(&pipe_name(&dir, "micfloat"), true).unwrap();
        assert!(claim_in(&dir, "micfloat", "").is_err());
        drop(pipe);
        drop(first(claim_in(&dir, "micfloat", "")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
