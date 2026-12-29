//! The terminal that the program was started from, if there was one.
//!
//! A program for Windows says in its file whether it wants a terminal. With
//! "yes", one flashes up at every start from the Start menu and at login.
//! With "no", nothing that the program prints arrives anywhere. MicFloat says
//! no (`windows_subsystem` in `main.rs`) and then joins the terminal of the
//! program that started it. So `micfloat helper status` still prints. The
//! price: a terminal does not wait for such a program, and shows its prompt
//! before the text. The other way round, hiding the terminal after the start,
//! would still flash.
//!
//! Where there is no terminal, the messages go to the file of `log.rs`.

use std::fs::{File, OpenOptions};
use std::os::windows::io::IntoRawHandle;

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_TYPE_DISK, FILE_TYPE_PIPE, FILE_TYPE_UNKNOWN, GetFileType,
};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    SetStdHandle,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

use super::log;

/// Set for a program that `on_its_own` started. It must not join the terminal:
/// Windows ends every program of a terminal that is closed.
pub const ON_ITS_OWN: &str = "MICFLOAT_ON_ITS_OWN";

/// What to set it to. The program that is started gets the messages of this
/// one as a file that it knows nothing about, so it is told when that is the
/// log: it then opens the log itself, and keeps it small.
pub fn on_its_own() -> &'static str {
    if log::is_on() { WITH_THE_LOG } else { "1" }
}

const WITH_THE_LOG: &str = "log";

/// Makes what this program prints appear in the terminal that it was started
/// from, or in the log file. Call it first of all in `main`, before there is a
/// second thread.
pub fn join_terminal() {
    let on_its_own = std::env::var_os(ON_ITS_OWN);
    if on_its_own.is_some() {
        // Not for the programs that this one starts, such as a browser.
        // SAFETY: there is no other thread yet that could read the variables.
        unsafe { std::env::remove_var(ON_ITS_OWN) };
    }
    // SAFETY: the call takes no pointers. It fails without a terminal.
    if on_its_own.is_some() || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
        // SAFETY: the call takes no pointers.
        let messages = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
        if on_its_own.is_some_and(|value| value == WITH_THE_LOG) || !is_kept(messages) {
            log::start();
        }
        return;
    }
    for output in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: the call takes no pointers.
        if leads_somewhere(unsafe { GetStdHandle(output) }) {
            // Sent to a file or another program, which has to stay so.
            continue;
        }
        if let Ok(terminal) = OpenOptions::new().read(true).write(true).open("CONOUT$") {
            // SAFETY: the handle is open, and stays so until the end.
            unsafe { SetStdHandle(output, terminal.into_raw_handle()) };
        }
    }
}

/// Makes everything that is printed as a message go to this file, until the
/// end. False if Windows refuses.
pub fn send_messages_to(file: File) -> bool {
    // SAFETY: the handle is open, and stays so until the end.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) != 0 }
}

/// The time on the user's clock.
pub fn now() -> String {
    let mut now = SYSTEMTIME::default();
    // SAFETY: the call only writes to `now`.
    unsafe { GetLocalTime(&mut now) };
    let SYSTEMTIME { wYear, wMonth, wDay, wHour, wMinute, wSecond, .. } = now;
    format!("{wYear}-{wMonth:02}-{wDay:02} {wHour:02}:{wMinute:02}:{wSecond:02}")
}

fn leads_somewhere(output: HANDLE) -> bool {
    // SAFETY: any value may be asked about.
    !output.is_null()
        && output != INVALID_HANDLE_VALUE
        && unsafe { GetFileType(output) } != FILE_TYPE_UNKNOWN
}

/// Whether somebody reads what is written there: it goes to a file or another
/// program. The terminal of the program that started this one does not count,
/// as it can be closed while this one runs.
fn is_kept(output: HANDLE) -> bool {
    // SAFETY: any value may be asked about.
    leads_somewhere(output)
        && matches!(unsafe { GetFileType(output) }, FILE_TYPE_DISK | FILE_TYPE_PIPE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;

    #[test]
    fn only_an_open_file_leads_somewhere() {
        assert!(!leads_somewhere(std::ptr::null_mut()));
        assert!(!leads_somewhere(INVALID_HANDLE_VALUE));
        let program = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        assert!(leads_somewhere(program.as_raw_handle()));
    }

    #[test]
    fn a_file_keeps_messages_and_nothing_does_not() {
        assert!(!is_kept(std::ptr::null_mut()));
        let program = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        assert!(is_kept(program.as_raw_handle()));
        let nowhere = OpenOptions::new().write(true).open("NUL").unwrap();
        assert!(!is_kept(nowhere.as_raw_handle()));
    }
}
