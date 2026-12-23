//! Everything that only works on Linux with Wayland.

pub mod clipboard;
pub mod clipboard_server;
pub mod color_scheme;
pub mod delivery;
pub mod instance;
pub mod key_file;
pub mod keyboard;
pub mod pill;

use std::ffi::CString;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;

/// The name the desktop knows the app by. There has to be an installed desktop
/// file with this name: see `packaging/linux`.
pub const APP_ID: &str = "com.alpha.micfloat.native";

/// Where installed data such as speech models lives.
pub fn data_dir() -> Option<PathBuf> {
    base_dir("XDG_DATA_HOME", ".local/share")
}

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
        Err(error) => eprintln!("micfloat-native: could not open {url}: {error}"),
    }
}

/// Opens the Settings window on the given page, as a program of its own that
/// stays when this one ends.
pub fn open_settings(page: &str) -> io::Result<()> {
    Command::new(std::env::current_exe()?)
        .args(["settings", page])
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

/// Where the user's settings live.
pub fn config_dir() -> Option<PathBuf> {
    base_dir("XDG_CONFIG_HOME", ".config")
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
    fn free_space_is_known_where_there_is_a_disk() {
        assert!(free_space(&std::env::temp_dir()).is_some_and(|bytes| bytes > 0));
        assert_eq!(free_space(Path::new("/there/is/no/such/place")), None);
    }
}
