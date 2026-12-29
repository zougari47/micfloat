//! The clean end of the helper: at once, from any thread, and without files
//! that stay behind. `src/macos/` uses this file as well.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The files to take away when the helper ends.
static FILES: OnceLock<Vec<CString>> = OnceLock::new();

/// From now on `leave` takes these files away.
pub fn leave_no_files(files: &[PathBuf]) {
    let name = |path: &PathBuf| CString::new(path.as_os_str().as_bytes()).ok();
    let _ = FILES.set(files.iter().filter_map(name).collect());
}

/// Ends the helper at once, from any thread, and leaves no file behind. A
/// dictation that runs goes on: it is a program of its own.
pub fn leave(code: i32) -> ! {
    for file in FILES.get().into_iter().flatten() {
        // SAFETY: the name is a C string that lives as long as the program.
        unsafe { libc::unlink(file.as_ptr()) };
    }
    super::quit(code)
}

/// Ends the helper in the same clean way when it is told to stop: by the
/// desktop at logout, by `kill`, or by Ctrl+C in a terminal.
pub fn leave_on_signals() {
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
