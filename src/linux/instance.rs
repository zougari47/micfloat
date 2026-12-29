//! Makes sure only one dictation runs, and lets a second launch end it. The
//! Settings window and the helper use the same idea, each with files of its
//! own, to stay single.
//!
//! The lock file decides who is first. The kernel releases it however the
//! process ends, so a socket left behind by a crash is simply replaced.
//!
//! `src/macos/` uses this file as well: it is plain Unix, and asks the module
//! around it where the files go.

use std::fs::File;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use super::runtime_dir;

pub enum Claim {
    /// This process does the work.
    First(Instance),
    /// Another process does it already and has been told about this launch.
    Told,
}

pub struct Instance {
    lock: File,
    listener: UnixListener,
    socket: PathBuf,
    /// This process has made way: the place, and the socket file of that
    /// name, may be another's by now.
    left: Arc<AtomicBool>,
}

/// How long a second launch may take to say its words, and the first
/// process to answer them.
const WORDS_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_WORDS: u64 = 64;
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
    runtime_dir().is_ok_and(|dir| say(&dir.join(format!("{DICTATION}.sock")), FINISH).is_ok())
}

/// Meets the running dictation as a second launch does: it finishes. False
/// if there is no dictation in the way of a new one: none listens, or the
/// one that did only showed how it ended, and has made way.
pub fn launch_meets_dictation() -> bool {
    let socket = runtime_dir().map(|dir| dir.join(format!("{DICTATION}.sock")));
    socket.is_ok_and(|socket| ask(&socket, "").is_ok_and(|answer| answer != FREE))
}

/// Gives the helper a command, or with no words only finds out whether it
/// runs. False if no helper listens.
pub fn tell_helper(words: &str) -> bool {
    runtime_dir().is_ok_and(|dir| say(&dir.join(format!("{HELPER}.sock")), words).is_ok())
}

/// A file in the same place as the files of the helper.
pub fn helper_file(suffix: &str) -> io::Result<PathBuf> {
    Ok(runtime_dir()?.join(format!("{HELPER}.{suffix}")))
}

fn claim_in(dir: &Path, name: &str, words: &str) -> io::Result<Claim> {
    let socket = dir.join(format!("{name}.sock"));
    let mut tries = 0;
    loop {
        let lock = File::create(dir.join(format!("{name}.lock")))?;
        if lock.try_lock().is_ok() {
            if let Err(error) = std::fs::remove_file(&socket)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
            return Ok(Claim::First(Instance {
                lock,
                listener: UnixListener::bind(&socket)?,
                socket,
                left: Arc::default(),
            }));
        }
        tries += 1;
        match ask(&socket, words) {
            // The other process made way: its place is free now.
            Ok(answer) if answer == FREE && tries < TRIES => {}
            Ok(_) => return Ok(Claim::Told),
            Err(error) if tries >= TRIES => return Err(error),
            // The first process may have the lock but not the socket yet,
            // or it is just leaving.
            Err(_) => thread::sleep(TRY_AGAIN),
        }
    }
}

/// Connecting is the message. The words, if any, say more.
fn say(socket: &Path, words: &str) -> io::Result<()> {
    // Linux keeps the message for the other process. macOS may drop one whose
    // sender is gone before the other process has taken it, so there this
    // waits until it was heard.
    if cfg!(target_os = "macos") {
        return ask(socket, words).map(drop);
    }
    UnixStream::connect(socket)?.write_all(words.as_bytes())
}

/// The same, and waits for what the other process answers: nothing, if it
/// took the message and stays.
fn ask(socket: &Path, words: &str) -> io::Result<String> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(words.as_bytes())?;
    // The other process reads the words up to here.
    stream.shutdown(Shutdown::Write)?;
    Ok(read_words(&stream))
}

/// What the other end says before it stops talking. Words that do not
/// arrive whole count as none.
fn read_words(stream: &UnixStream) -> String {
    let mut words = String::new();
    let _ = stream.set_read_timeout(Some(WORDS_TIMEOUT));
    if stream.take(MAX_WORDS).read_to_string(&mut words).is_err() {
        words.clear();
    }
    words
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
        let listener = self.listener.try_clone()?;
        // The lock is held by the open file, whichever of its handles
        // lets go of it.
        let lock = self.lock.try_clone()?;
        let socket = self.socket.clone();
        let left = self.left.clone();
        thread::spawn(move || {
            loop {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    // Whoever called is gone already. The next one counts.
                    Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => continue,
                    Err(_) => return,
                };
                if !on_launch(read_words(&stream)) {
                    continue;
                }
                // In this order: whoever gets the lock next puts a socket
                // of its own in this place, which must not be taken away.
                left.store(true, Ordering::Relaxed);
                let _ = std::fs::remove_file(&socket);
                let _ = lock.unlock();
                let _ = stream.write_all(FREE.as_bytes());
                drop(stream);
                leave();
                return;
            }
        });
        Ok(())
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if !self.left.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&self.socket);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn first(claim: io::Result<Claim>) -> Instance {
        match claim.unwrap() {
            Claim::First(instance) => instance,
            Claim::Told => panic!("another instance is running"),
        }
    }

    #[test]
    fn second_launch_ends_the_first_and_a_stale_socket_is_replaced() {
        let dir = std::env::temp_dir().join(format!("micfloat-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        // What a crash leaves behind: a socket file nobody listens on.
        drop(UnixListener::bind(dir.join("micfloat.sock")).unwrap());

        let instance = first(claim_in(&dir, "micfloat", ""));
        let (sender, finished) = mpsc::channel();
        instance
            .on_launch(move |words| sender.send(words).unwrap())
            .unwrap();
        for words in ["", "models"] {
            assert!(matches!(
                claim_in(&dir, "micfloat", words).unwrap(),
                Claim::Told
            ));
            let heard = finished.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_eq!(heard, words);
        }
        // Nobody listens where there is no instance.
        assert!(say(&dir.join("micfloat-helper.sock"), "quit").is_err());
        // The Settings window does not get in the way of a dictation.
        let settings = first(claim_in(&dir, "micfloat-settings", ""));
        assert!(finished.try_recv().is_err());
        drop(settings);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_process_that_is_done_makes_way_for_a_later_launch() {
        let dir = std::env::temp_dir().join(format!("micfloat-test-way-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let socket = dir.join("micfloat.sock");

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
        assert_eq!(ask(&socket, FINISH).unwrap(), "");
        assert_eq!(heard.recv_timeout(second).unwrap(), FINISH);
        assert!(has_left.try_recv().is_err());

        // Done: "finish" changes nothing, and a launch takes the place.
        done.store(true, Ordering::Relaxed);
        assert_eq!(ask(&socket, FINISH).unwrap(), "");
        assert_eq!(heard.recv_timeout(second).unwrap(), FINISH);
        assert!(has_left.try_recv().is_err());
        let next = first(claim_in(&dir, "micfloat", ""));
        assert_eq!(heard.recv_timeout(second).unwrap(), "");
        has_left.recv_timeout(second).unwrap();

        // The one that left leaves the new one's socket alone when it ends.
        drop(old);
        assert!(socket.exists());
        let (sender, heard) = mpsc::channel();
        next.on_launch(move |words| sender.send(words).unwrap())
            .unwrap();
        assert!(matches!(claim_in(&dir, "micfloat", "again").unwrap(), Claim::Told));
        assert_eq!(heard.recv_timeout(second).unwrap(), "again");
        drop(next);
        assert!(!socket.exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn words_are_heard_however_late_the_other_process_listens() {
        let dir = std::env::temp_dir().join(format!("micfloat-test-late-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let socket = dir.join("micfloat.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let said = thread::spawn(move || say(&socket, FINISH));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(read_words(&listener.accept().unwrap().0), FINISH);
        said.join().unwrap().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_launch_gives_up_on_a_place_that_is_taken_but_never_answers() {
        let dir = std::env::temp_dir().join(format!("micfloat-test-deaf-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        // Somebody has the lock and no socket.
        let lock = File::create(dir.join("micfloat.lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(claim_in(&dir, "micfloat", "").is_err());
        drop(lock);
        drop(first(claim_in(&dir, "micfloat", "")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
