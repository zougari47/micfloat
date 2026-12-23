//! Makes sure only one dictation runs, and lets a second launch end it. The
//! Settings window and the helper use the same idea, each with files of its
//! own, to stay single.
//!
//! The lock file decides who is first. The kernel releases it however the
//! process ends, so a socket left behind by a crash is simply replaced.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

pub enum Claim {
    /// This process does the work.
    First(Instance),
    /// Another process does it already and has been told about this launch.
    Told,
}

pub struct Instance {
    _lock: File,
    listener: UnixListener,
    socket: PathBuf,
}

/// How long a second launch may take to say its words.
const WORDS_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_WORDS: u64 = 64;

const DICTATION: &str = "micfloat-native";
const HELPER: &str = "micfloat-native-helper";

/// For a dictation. The other process takes a second launch as "finish".
pub fn claim() -> io::Result<Claim> {
    claim_in(&runtime_dir()?, DICTATION, "")
}

/// For the Settings window. The other process takes a second launch as "show
/// yourself", and gets `words`: the page to show, or nothing.
pub fn claim_settings(words: &str) -> io::Result<Claim> {
    claim_in(&runtime_dir()?, "micfloat-native-settings", words)
}

/// For the helper that waits for the key. The other process takes the words
/// as a command, and no words as a question whether it is there.
pub fn claim_helper() -> io::Result<Claim> {
    claim_in(&runtime_dir()?, HELPER, "")
}

/// Tells the running dictation that the user is done, as a second launch
/// does. False if no dictation listens.
pub fn finish_dictation() -> bool {
    runtime_dir().is_ok_and(|dir| say(&dir.join(format!("{DICTATION}.sock")), "").is_ok())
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

fn runtime_dir() -> io::Result<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))
}

fn claim_in(dir: &Path, name: &str, words: &str) -> io::Result<Claim> {
    let socket = dir.join(format!("{name}.sock"));
    let lock = File::create(dir.join(format!("{name}.lock")))?;
    if lock.try_lock().is_err() {
        tell(&socket, words)?;
        return Ok(Claim::Told);
    }
    if let Err(error) = std::fs::remove_file(&socket)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    Ok(Claim::First(Instance {
        _lock: lock,
        listener: UnixListener::bind(&socket)?,
        socket,
    }))
}

/// Connecting is the message. The words, if any, say more.
fn tell(socket: &Path, words: &str) -> io::Result<()> {
    // The first process may have the lock but not the socket yet.
    for _ in 0..20 {
        if say(socket, words).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    say(socket, words)
}

fn say(socket: &Path, words: &str) -> io::Result<()> {
    UnixStream::connect(socket)?.write_all(words.as_bytes())
}

impl Instance {
    /// Where later launches reach this one.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Calls `on_launch`, from another thread, for every later launch, with
    /// the words of that launch.
    pub fn on_launch(&self, on_launch: impl Fn(String) + Send + 'static) -> io::Result<()> {
        let listener = self.listener.try_clone()?;
        thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                let mut words = String::new();
                let _ = stream.set_read_timeout(Some(WORDS_TIMEOUT));
                // Words that do not arrive whole count as none.
                if stream.take(MAX_WORDS).read_to_string(&mut words).is_err() {
                    words.clear();
                }
                on_launch(words);
            }
        });
        Ok(())
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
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
        drop(UnixListener::bind(dir.join("micfloat-native.sock")).unwrap());

        let instance = first(claim_in(&dir, "micfloat-native", ""));
        let (sender, finished) = mpsc::channel();
        instance
            .on_launch(move |words| sender.send(words).unwrap())
            .unwrap();
        for words in ["", "models"] {
            assert!(matches!(
                claim_in(&dir, "micfloat-native", words).unwrap(),
                Claim::Told
            ));
            let heard = finished.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_eq!(heard, words);
        }
        // Nobody listens where there is no instance.
        assert!(say(&dir.join("micfloat-native-helper.sock"), "quit").is_err());
        // The Settings window does not get in the way of a dictation.
        let settings = first(claim_in(&dir, "micfloat-native-settings", ""));
        assert!(finished.try_recv().is_err());
        drop(settings);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
