//! The part of the registry that belongs to the user (`HKEY_CURRENT_USER`):
//! where Windows keeps the look of the desktop, and the programs that start
//! at login.

use std::io;
use std::os::windows::io::RawHandle;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ, RegCloseKey, RegDeleteKeyValueW, RegGetValueW, RegNotifyChangeKeyValue,
    RegOpenKeyExW, RegSetKeyValueW,
};

use super::wide;

/// The number with this name. Nothing if there is none.
pub fn number(key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let mut number = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the names end in a zero, and the size is that of the number.
    let answer = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut number).cast(),
            &mut size,
        )
    };
    (answer == ERROR_SUCCESS).then_some(number)
}

/// The text with this name. Nothing if there is none, or a very long one.
pub fn text(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the names end in a zero, and the size is that of the buffer.
    let answer = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if answer != ERROR_SUCCESS {
        return None;
    }
    // Windows puts a zero at the end.
    let end = text.iter().position(|unit| *unit == 0)?;
    String::from_utf16(&text[..end]).ok()
}

/// Writes a text, and makes the key if there is none.
pub fn set_text(key: &str, name: &str, text: &str) -> io::Result<()> {
    let (key, name, text) = (wide(key), wide(name), wide(text));
    // SAFETY: all three end in a zero, and the size is that of the text.
    result(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            size_of_val(text.as_slice()) as u32,
        )
    })
}

/// Takes a value away. Fine if there was none.
pub fn delete(key: &str, name: &str) -> io::Result<()> {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: the names end in a zero.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        answer => result(answer),
    }
}

fn result(answer: u32) -> io::Result<()> {
    if answer == ERROR_SUCCESS {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(answer as i32))
}

/// A key that is watched for changes.
pub struct Watched(HKEY);

impl Watched {
    pub fn open(key: &str) -> io::Result<Self> {
        let key = wide(key);
        let mut opened = null_mut();
        // SAFETY: the name ends in a zero, and the call writes to `opened`.
        result(unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_NOTIFY, &mut opened)
        })?;
        Ok(Self(opened))
    }

    /// Sets the event at the next change of a value, once. Only while the
    /// thread lives that asks for it.
    pub fn tell(&self, event: RawHandle) -> io::Result<()> {
        // SAFETY: the key is open, and Windows holds on to the event itself.
        result(unsafe {
            RegNotifyChangeKeyValue(self.0, 0, REG_NOTIFY_CHANGE_LAST_SET, event, 1)
        })
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        // SAFETY: the key was opened by `open` and is closed only here.
        unsafe { RegCloseKey(self.0) };
    }
}

/// A key for one test, which goes away with it.
#[cfg(test)]
pub struct TestKey(pub String);

#[cfg(test)]
impl TestKey {
    pub fn new(name: &str) -> Self {
        Self(format!("Software\\micfloat-test-{}-{name}", std::process::id()))
    }
}

#[cfg(test)]
impl Drop for TestKey {
    fn drop(&mut self) {
        let key = wide(&self.0);
        // SAFETY: the name ends in a zero.
        unsafe {
            windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{Wake, wait_for};
    use std::time::{Duration, Instant};

    #[test]
    fn a_text_is_written_read_and_taken_away() {
        let key = TestKey::new("text");
        assert_eq!(text(&key.0, "name"), None);
        delete(&key.0, "name").unwrap();
        for value in ["\"C:\\Mic Float\\é.exe\" helper", "", "shorter"] {
            set_text(&key.0, "name", value).unwrap();
            assert_eq!(text(&key.0, "name").as_deref(), Some(value));
        }
        // A text is not a number.
        assert_eq!(number(&key.0, "name"), None);
        delete(&key.0, "name").unwrap();
        assert_eq!(text(&key.0, "name"), None);
        delete(&key.0, "name").unwrap();
    }

    #[test]
    fn a_change_sets_the_event() {
        let key = TestKey::new("change");
        assert!(Watched::open(&key.0).is_err());
        set_text(&key.0, "name", "old").unwrap();
        let watched = Watched::open(&key.0).unwrap();
        let changed = Wake::new().unwrap();
        watched.tell(changed.descriptor()).unwrap();
        set_text(&key.0, "name", "new").unwrap();
        let start = Instant::now();
        wait_for(&[changed.descriptor()], Some(Duration::from_secs(10)));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
