//! Everything that only works on Linux with Wayland.

pub mod clipboard;
pub mod clipboard_server;
pub mod color_scheme;
pub mod delivery;
pub mod instance;
pub mod keyboard;
pub mod pill;

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::path::PathBuf;

/// The name the desktop knows the app by. There has to be an installed desktop
/// file with this name: see `packaging/linux`.
pub const APP_ID: &str = "com.alpha.micfloat.native";

/// Where installed data such as speech models lives.
pub fn data_dir() -> Option<PathBuf> {
    base_dir("XDG_DATA_HOME", ".local/share")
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
