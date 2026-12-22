//! Everything that only works on Linux with Wayland.

mod color_scheme;
pub mod instance;
pub mod pill;

use std::path::PathBuf;

/// Where installed data such as speech models lives.
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
}

/// Ends the process at once. The usual exit runs the C++ destructors of the
/// speech library, which is not safe while its threads may still be working.
pub fn quit(code: i32) -> ! {
    // SAFETY: `_exit` takes any status and never returns.
    unsafe { libc::_exit(code) }
}
