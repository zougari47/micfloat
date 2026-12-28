//! The clean end of the helper: at once, from any thread, and without files
//! that stay behind.

use std::path::PathBuf;
use std::sync::OnceLock;

use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

use super::pipe;

/// The files to take away when the helper ends.
static FILES: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// From now on `leave` takes these files away.
pub fn leave_no_files(files: &[PathBuf]) {
    let _ = FILES.set(files.iter().filter(|path| !is_a_pipe(path)).cloned().collect());
}

/// A pipe is not on the disk, and goes away with its process.
fn is_a_pipe(path: &PathBuf) -> bool {
    path.to_string_lossy().starts_with(pipe::PLACE)
}

/// Ends the helper at once, from any thread, and leaves no file behind. A
/// dictation that runs goes on: it is a program of its own.
pub fn leave(code: i32) -> ! {
    for file in FILES.get().into_iter().flatten() {
        let _ = std::fs::remove_file(file);
    }
    super::quit(code)
}

/// Ends the helper in the same clean way when its terminal tells it to stop:
/// by Ctrl+C, or because it is closed.
///
/// A helper without a terminal hears nothing at logout: Windows ends it, and
/// the file with its status stays. That does no harm, as only a helper that
/// answers counts as running.
pub fn leave_on_signals() {
    // Windows calls this from a thread of its own.
    unsafe extern "system" fn on_signal(_: u32) -> i32 {
        leave(0)
    }
    // SAFETY: the handler is a function that lives as long as the program.
    unsafe { SetConsoleCtrlHandler(Some(on_signal), 1) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_is_not_a_file_to_take_away() {
        assert!(is_a_pipe(&"\\\\.\\pipe\\micfloat-helper-1".into()));
        assert!(!is_a_pipe(&"C:\\Users\\me\\micfloat-helper.status".into()));
    }
}
