//! Makes sure only one dictation runs, and lets a second launch end it.
//!
//! The lock file decides who is first. The kernel releases it however the
//! process ends, so a socket left behind by a crash is simply replaced.

use std::fs::File;
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

pub enum Claim {
    /// This process does the dictation.
    First(Instance),
    /// Another process is dictating and has been told to finish.
    ToldToFinish,
}

pub struct Instance {
    _lock: File,
    listener: UnixListener,
    socket: PathBuf,
}

pub fn claim() -> io::Result<Claim> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    claim_in(Path::new(&dir))
}

fn claim_in(dir: &Path) -> io::Result<Claim> {
    let socket = dir.join("micfloat-native.sock");
    let lock = File::create(dir.join("micfloat-native.lock"))?;
    if lock.try_lock().is_err() {
        tell_to_finish(&socket)?;
        return Ok(Claim::ToldToFinish);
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

/// Connecting is the whole message.
fn tell_to_finish(socket: &Path) -> io::Result<()> {
    // The first process may have the lock but not the socket yet.
    for _ in 0..20 {
        if UnixStream::connect(socket).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    UnixStream::connect(socket).map(drop)
}

impl Instance {
    /// Calls `on_finish`, from another thread, whenever a launch asks for it.
    pub fn on_finish(&self, on_finish: impl Fn() + Send + 'static) -> io::Result<()> {
        let listener = self.listener.try_clone()?;
        thread::spawn(move || {
            while listener.accept().is_ok() {
                on_finish();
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
            Claim::ToldToFinish => panic!("another instance is running"),
        }
    }

    #[test]
    fn second_launch_ends_the_first_and_a_stale_socket_is_replaced() {
        let dir = std::env::temp_dir().join(format!("micfloat-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        // What a crash leaves behind: a socket file nobody listens on.
        drop(UnixListener::bind(dir.join("micfloat-native.sock")).unwrap());

        let instance = first(claim_in(&dir));
        let (sender, finished) = mpsc::channel();
        instance
            .on_finish(move || sender.send(()).unwrap())
            .unwrap();
        assert!(matches!(claim_in(&dir).unwrap(), Claim::ToldToFinish));
        finished.recv_timeout(Duration::from_secs(1)).unwrap();

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
