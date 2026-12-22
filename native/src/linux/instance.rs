//! Makes sure only one dictation runs, and lets a second launch end it. The
//! Settings window uses the same idea, with files of its own, to stay single.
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

/// For a dictation. The other process takes a second launch as "finish".
pub fn claim() -> io::Result<Claim> {
    claim_in(&runtime_dir()?, "micfloat-native")
}

/// For the Settings window. The other process takes a second launch as "show
/// yourself".
pub fn claim_settings() -> io::Result<Claim> {
    claim_in(&runtime_dir()?, "micfloat-native-settings")
}

fn runtime_dir() -> io::Result<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))
}

fn claim_in(dir: &Path, name: &str) -> io::Result<Claim> {
    let socket = dir.join(format!("{name}.sock"));
    let lock = File::create(dir.join(format!("{name}.lock")))?;
    if lock.try_lock().is_err() {
        tell(&socket)?;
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

/// Connecting is the whole message.
fn tell(socket: &Path) -> io::Result<()> {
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
    /// Calls `on_launch`, from another thread, for every later launch.
    pub fn on_launch(&self, on_launch: impl Fn() + Send + 'static) -> io::Result<()> {
        let listener = self.listener.try_clone()?;
        thread::spawn(move || {
            while listener.accept().is_ok() {
                on_launch();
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

        let instance = first(claim_in(&dir, "micfloat-native"));
        let (sender, finished) = mpsc::channel();
        instance
            .on_launch(move || sender.send(()).unwrap())
            .unwrap();
        assert!(matches!(
            claim_in(&dir, "micfloat-native").unwrap(),
            Claim::Told
        ));
        finished.recv_timeout(Duration::from_secs(1)).unwrap();
        // The Settings window does not get in the way of a dictation.
        let settings = first(claim_in(&dir, "micfloat-native-settings"));
        assert!(finished.try_recv().is_err());
        drop(settings);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
