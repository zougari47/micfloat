//! Named pipes, for short words between two processes of the same user. Only
//! this user can open them, and only on this computer.
//!
//! Each side says one line. The end of the line shows that the words arrived
//! whole, as a pipe cannot be closed in one direction only.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null_mut, slice_from_raw_parts};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY,
    ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile,
    SECURITY_IDENTIFICATION, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, WaitForSingleObject,
};

use super::{event, milliseconds, wide};

/// What the name of every pipe begins with.
pub const PLACE: &str = "\\\\.\\pipe\\";
/// Longer lines count as none.
const LONGEST_LINE: usize = 64;
const TRY_AGAIN: Duration = Duration::from_millis(10);

/// One end of a pipe.
pub struct Pipe(OwnedHandle);

impl Pipe {
    /// A new place for one caller. The first one of a name has to be made as
    /// such: then it is an error if the name is taken, by whomever.
    pub fn open(name: &str, first: bool) -> io::Result<Self> {
        let only_the_user = OnlyTheUser::new()?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: only_the_user.0,
            bInheritHandle: 0,
        };
        let name = wide(name);
        let first = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        // SAFETY: the name ends in a zero, and it and the security facts live
        // through the call. The new handle belongs to the returned value.
        unsafe {
            let pipe = CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | first,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                256,
                256,
                0,
                &security,
            );
            if pipe == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(OwnedHandle::from_raw_handle(pipe)))
        }
    }

    /// Reaches the process that opened the pipe. While it is busy with
    /// others, this tries again for as long as `patience`.
    pub fn call(name: &str, patience: Duration) -> io::Result<Self> {
        let start = Instant::now();
        loop {
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                // A stranger who took the name cannot act as this user.
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(name);
            match opened {
                Ok(pipe) => return Ok(Self(pipe.into())),
                Err(error) if is_busy(&error) && start.elapsed() < patience => {
                    thread::sleep(TRY_AGAIN);
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Sleeps until somebody calls.
    pub fn wait_for_caller(&self) -> io::Result<()> {
        // SAFETY: the handle and the pointer are good for the whole call, as
        // `finish` promises.
        let called = self.finish(None, |pipe, state| unsafe { ConnectNamedPipe(pipe, state) });
        match called {
            // The caller was faster, and may even have gone again. What it
            // said can still be read.
            Err(error) if is(&error, ERROR_PIPE_CONNECTED) || is(&error, ERROR_NO_DATA) => Ok(()),
            called => called.map(drop),
        }
    }

    pub fn say(&self, line: &str, patience: Duration) -> io::Result<()> {
        let line = format!("{line}\n");
        // SAFETY: as above, and the line lives through the call.
        let written = self.finish(Some(patience), |pipe, state| unsafe {
            WriteFile(pipe, line.as_ptr(), line.len() as u32, null_mut(), state)
        })?;
        if written < line.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }

    /// The line that the other side says. An error if it does not arrive
    /// whole in time.
    pub fn hear(&self, patience: Duration) -> io::Result<String> {
        let start = Instant::now();
        let mut heard = Vec::new();
        loop {
            let mut part = [0u8; LONGEST_LINE];
            let left = patience.saturating_sub(start.elapsed());
            // SAFETY: as above, and `part` is as long as is said here.
            let length = self.finish(Some(left), |pipe, state| unsafe {
                ReadFile(pipe, part.as_mut_ptr(), part.len() as u32, null_mut(), state)
            })?;
            heard.extend_from_slice(&part[..length]);
            if let Some(line) = first_line(&heard) {
                return line.ok_or_else(|| io::ErrorKind::InvalidData.into());
            }
        }
    }

    /// Starts something on the pipe and waits until it is done, but not for
    /// longer than `patience`. Whatever happens, Windows is done with the
    /// handle and the pointer that `start` gets when this returns.
    fn finish(
        &self,
        patience: Option<Duration>,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
    ) -> io::Result<usize> {
        let done = event()?;
        let pipe = self.0.as_raw_handle();
        let mut state = OVERLAPPED {
            hEvent: done.as_raw_handle(),
            ..OVERLAPPED::default()
        };
        let state = &raw mut state;
        if start(pipe, state) == 0 {
            let error = io::Error::last_os_error();
            if !is(&error, ERROR_IO_PENDING) {
                return Err(error);
            }
            // SAFETY: the event and the state live until the end of this
            // function, which waits for Windows below.
            unsafe {
                if WaitForSingleObject(done.as_raw_handle(), milliseconds(patience))
                    != WAIT_OBJECT_0
                {
                    CancelIoEx(pipe, state);
                }
            }
        }
        let mut length = 0;
        // SAFETY: as above. This returns once Windows has let go of the state.
        if unsafe { GetOverlappedResult(pipe, state, &mut length, 1) } == 0 {
            let error = io::Error::last_os_error();
            if is(&error, ERROR_OPERATION_ABORTED) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            return Err(error);
        }
        Ok(length as usize)
    }
}

/// Whether the pipe is there, but had no time for this caller.
pub fn is_busy(error: &io::Error) -> bool {
    is(error, ERROR_PIPE_BUSY)
}

fn is(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == Some(code as i32)
}

/// Nothing while the line has not ended, and no text in it if it is too long
/// or not a text.
fn first_line(heard: &[u8]) -> Option<Option<String>> {
    match heard.iter().position(|byte| *byte == b'\n') {
        Some(end) if end < LONGEST_LINE => Some(String::from_utf8(heard[..end].to_vec()).ok()),
        None if heard.len() < LONGEST_LINE => None,
        _ => Some(None),
    }
}

/// The rule that the user of this process may do everything, and nobody
/// else may do anything.
struct OnlyTheUser(PSECURITY_DESCRIPTOR);

impl OnlyTheUser {
    fn new() -> io::Result<Self> {
        let rule = wide(format!("D:P(A;;GA;;;{})", user()?));
        let mut descriptor = null_mut();
        // SAFETY: the rule ends in a zero. Windows makes the descriptor, and
        // `drop` gives it back.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                rule.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        };
        if made == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(descriptor))
    }
}

impl Drop for OnlyTheUser {
    fn drop(&mut self) {
        // SAFETY: the descriptor came from Windows, which wants it back so.
        unsafe { LocalFree(self.0) };
    }
}

/// The user of this process, as Windows writes it: "S-1-5-21-...".
fn user() -> io::Result<String> {
    // SAFETY: every pointer is to a variable that lives through its call. The
    // buffer is aligned for what is read from it, and Windows says that it
    // filled it. The text ends in a zero and is given back once it is copied.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(token);
        // Far more than the longest name of a user needs.
        let mut facts = [0u64; 32];
        let mut length = 0;
        let known = GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            facts.as_mut_ptr().cast(),
            size_of_val(&facts) as u32,
            &mut length,
        );
        if known == 0 {
            return Err(io::Error::last_os_error());
        }
        let user = &*facts.as_ptr().cast::<TOKEN_USER>();
        let mut text = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let length = (0..).take_while(|at| *text.add(*at) != 0).count();
        let name = String::from_utf16_lossy(&*slice_from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn name(of: &str) -> String {
        format!("{PLACE}micfloat-test-{}-{of}", std::process::id())
    }

    #[test]
    fn a_line_counts_only_when_it_is_whole() {
        assert_eq!(first_line(b""), None);
        assert_eq!(first_line(b"mod"), None);
        assert_eq!(first_line(b"\n"), Some(Some(String::new())));
        assert_eq!(first_line(b"models\nmore"), Some(Some("models".into())));
        assert_eq!(first_line(b"\xff\n"), Some(None));
        assert_eq!(first_line(&[b'a'; LONGEST_LINE]), Some(None));
        let mut longest = vec![b'a'; LONGEST_LINE - 1];
        assert_eq!(first_line(&longest), None);
        longest.push(b'\n');
        assert!(first_line(&longest).unwrap().is_some());
    }

    #[test]
    fn both_sides_hear_each_other_and_the_last_words_of_one_that_left() {
        let name = name("talk");
        let place = Pipe::open(&name, true).unwrap();
        // The name is taken now.
        assert!(Pipe::open(&name, true).is_err());
        let caller = Pipe::call(&name, SECOND).unwrap();
        caller.say("models", SECOND).unwrap();
        place.wait_for_caller().unwrap();
        assert_eq!(place.hear(SECOND).unwrap(), "models");
        place.say("free", SECOND).unwrap();
        drop(place);
        assert_eq!(caller.hear(SECOND).unwrap(), "free");
        assert!(caller.hear(SECOND).is_err());
        drop(caller);
        assert!(Pipe::call(&name, SECOND).is_err());
    }

    #[test]
    fn the_words_of_a_caller_that_has_gone_can_still_be_read() {
        let name = name("gone");
        let place = Pipe::open(&name, true).unwrap();
        let caller = Pipe::call(&name, SECOND).unwrap();
        caller.say("finish", SECOND).unwrap();
        drop(caller);
        place.wait_for_caller().unwrap();
        assert_eq!(place.hear(SECOND).unwrap(), "finish");
    }

    #[test]
    fn nobody_waits_long_for_silence_or_a_busy_pipe() {
        let name = name("silence");
        let place = Pipe::open(&name, true).unwrap();
        let caller = Pipe::call(&name, SECOND).unwrap();
        let short = Duration::from_millis(50);
        assert_eq!(caller.hear(short).unwrap_err().kind(), io::ErrorKind::TimedOut);
        let busy = Pipe::call(&name, short).err().unwrap();
        assert!(is_busy(&busy), "{busy}");
        drop(place);
    }

    #[test]
    fn the_user_has_a_name() {
        assert!(user().unwrap().starts_with("S-1-"));
    }
}
