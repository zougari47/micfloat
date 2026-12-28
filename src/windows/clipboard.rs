//! The clipboard of the dictation. It lends the text to the app that pastes,
//! notices that the app has read it, and puts back what the user had.
//!
//! The text for a paste is only promised to Windows, which asks the window of
//! this file for it when an app reads it. That is how a read is noticed.

use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::{null, null_mut};
use std::slice;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GlobalFree, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_DSPBITMAP, CF_DSPENHMETAFILE, CF_DSPMETAFILEPICT, CF_DSPTEXT,
    CF_ENHMETAFILE, CF_GDIOBJFIRST, CF_GDIOBJLAST, CF_METAFILEPICT, CF_OEMTEXT, CF_OWNERDISPLAY,
    CF_PALETTE, CF_PRIVATEFIRST, CF_PRIVATELAST, CF_TEXT, CF_UNICODETEXT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_MESSAGE,
    IsHungAppWindow, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    RegisterClassW, WM_RENDERFORMAT, WNDCLASSW,
};

use super::{milliseconds, wide};

/// The argument that makes this program the owner of the clipboard on Linux.
/// Windows needs none.
pub const SERVER_ARGUMENT: &str = "serve-clipboard";

/// How long another program may keep the clipboard open.
const OPEN_TIMEOUT: Duration = Duration::from_secs(1);
const OPEN_STEP: Duration = Duration::from_millis(10);
/// Some apps read the clipboard more than once for one paste.
const READ_QUIET: Duration = Duration::from_millis(500);
/// Limits for saving what the user had copied.
const SAVE_BYTES: usize = 64 * 1024 * 1024;
const SAVE_TIME: Duration = Duration::from_millis(1500);

const TEXT: u32 = CF_UNICODETEXT as u32;

/// Formats with their data.
type Content = Vec<(u32, Vec<u8>)>;

thread_local! {
    /// The promised text. The window that Windows asks for it is on the same
    /// thread.
    static PROMISED: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// When the promised text was read.
    static READ: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The clipboard, for the thread that opened it.
pub(super) struct Clipboard {
    window: HWND,
    names: Names,
    saved: Content,
}

impl Clipboard {
    pub(super) fn open() -> Result<Self, String> {
        Ok(Self {
            window: window().map_err(|error| format!("no window for the clipboard: {error}"))?,
            names: Names::register(),
            saved: Content::new(),
        })
    }

    /// Leaves the text on the clipboard as if the user had copied it.
    pub(super) fn copy(&mut self, text: &str) -> Result<(), String> {
        let open = Open::by(self.window)?;
        open.fill(&[(TEXT, text_bytes(text))])
    }

    /// Saves what the user had copied and promises the text to the app that
    /// is about to paste, marked as private. No message is taken until
    /// `was_read`, so no reader before the paste is mistaken for the app.
    pub(super) fn offer_for_paste(&mut self, text: &str) -> Result<(), String> {
        let open = Open::by(self.window)?;
        self.saved = open.save(&self.names);
        PROMISED.set(text_bytes(text));
        READ.set(None);
        let zero = || 0u32.to_ne_bytes().to_vec();
        open.fill(&[
            (self.names.exclude, zero()),
            (self.names.history, zero()),
            (self.names.cloud, zero()),
        ])?;
        // SAFETY: the clipboard is open and belongs to the window. No data
        // means a promise.
        let promised = unsafe {
            SetClipboardData(TEXT, null_mut());
            IsClipboardFormatAvailable(TEXT) != 0
        };
        promised.then_some(()).ok_or_else(|| "the clipboard did not take the text".into())
    }

    /// Whether an app reads the text within `patience`.
    pub(super) fn was_read(&self, patience: Duration) -> bool {
        answer_messages(Instant::now() + patience, || READ.get().is_some());
        READ.get().is_some()
    }

    /// Puts back what the user had, unless something was copied since. Call
    /// this after a read.
    pub(super) fn put_back(&mut self) -> Result<(), String> {
        let read = READ.get().unwrap_or_else(Instant::now);
        answer_messages(read + READ_QUIET, || false);
        let open = Open::by(self.window)?;
        // SAFETY: the call takes nothing.
        if unsafe { GetClipboardOwner() } != self.window {
            return Ok(());
        }
        open.fill(&std::mem::take(&mut self.saved))
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // What is on the clipboard stays there.
        // SAFETY: this thread made the window, as the type cannot leave it.
        unsafe { DestroyWindow(self.window) };
    }
}

/// The clipboard while no other program can change it.
struct Open;

impl Open {
    fn by(window: HWND) -> Result<Self, String> {
        let deadline = Instant::now() + OPEN_TIMEOUT;
        // SAFETY: the window belongs to this thread.
        while unsafe { OpenClipboard(window) } == 0 {
            if Instant::now() >= deadline {
                return Err("another program keeps the clipboard open".into());
            }
            // That program may be waiting for the promised text.
            answer_messages(Instant::now() + OPEN_STEP, || false);
        }
        Ok(Self)
    }

    /// Replaces everything on the clipboard.
    fn fill(&self, content: &[(u32, Vec<u8>)]) -> Result<(), String> {
        let refused = |error| format!("the clipboard did not take the text: {error}");
        // SAFETY: the clipboard is open.
        if unsafe { EmptyClipboard() } == 0 {
            return Err(refused(io::Error::last_os_error()));
        }
        for (format, data) in content {
            put(*format, data).map_err(refused)?;
        }
        Ok(())
    }

    /// What is on the clipboard, as far as it is worth and safe to keep.
    fn save(&self, names: &Names) -> Content {
        // SAFETY: the calls take no pointers, and a window that is gone is
        // not hung.
        if unsafe { IsHungAppWindow(GetClipboardOwner()) } != 0 {
            // It could not hand over what it has only promised.
            return Content::new();
        }
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            // SAFETY: the clipboard is open. The call takes a number.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                break;
            }
            formats.push(format);
        }
        let kept_from_history = formats.contains(&names.history)
            && read(names.history, SAVE_BYTES).is_some_and(|data| data.iter().all(|byte| *byte == 0));
        let deadline = Instant::now() + SAVE_TIME;
        let mut space = SAVE_BYTES;
        let mut content = Content::new();
        for format in formats_to_save(&formats, names, kept_from_history) {
            if Instant::now() >= deadline {
                break;
            }
            // What does not fit is left out, the rest is still worth keeping.
            if let Some(data) = read(format, space) {
                space -= data.len();
                content.push((format, data));
            }
        }
        content
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread has opened the clipboard.
        unsafe { CloseClipboard() };
    }
}

/// The numbers of the formats that have a name.
struct Names {
    /// Asks programs that watch the clipboard, and Windows, to look away.
    exclude: u32,
    /// The same as a number: 0 keeps the content out of the history (Win+V).
    history: u32,
    /// 0 keeps the content on this computer.
    cloud: u32,
    /// An older mark for programs that watch the clipboard.
    ignore: u32,
    /// Windows' own notes about an object of another program. They mean
    /// nothing once that program no longer owns the clipboard.
    object: u32,
    private_object: u32,
}

impl Names {
    fn register() -> Self {
        let number = |name| {
            let name = wide(name);
            // SAFETY: the name ends in a zero. The same name always gets the
            // same number.
            unsafe { RegisterClipboardFormatW(name.as_ptr()) }
        };
        Self {
            exclude: number("ExcludeClipboardContentFromMonitorProcessing"),
            history: number("CanIncludeInClipboardHistory"),
            cloud: number("CanUploadToCloudClipboard"),
            ignore: number("Clipboard Viewer Ignore"),
            object: number("DataObject"),
            private_object: number("Ole Private Data"),
        }
    }
}

/// Leaves out what is not worth, not possible or not safe to keep.
/// `formats` are in the order of the clipboard, where the app's own formats
/// come before those that Windows makes out of them.
fn formats_to_save(formats: &[u32], names: &Names, kept_from_history: bool) -> Vec<u32> {
    // Password managers remove their secrets after a while. A copy of ours
    // would stay.
    let secret = |format: &u32| [names.exclude, names.ignore].contains(format);
    if kept_from_history || formats.iter().any(secret) {
        return Vec::new();
    }
    let picture = |format: &u32| [CF_DIB as u32, CF_DIBV5 as u32].contains(format);
    let first_picture = formats.iter().copied().find(picture);
    let has_text = formats.contains(&TEXT);
    let keep = |format: &u32| {
        let format = *format;
        if format == names.object || format == names.private_object {
            return false;
        }
        // One picture is enough: Windows makes the others out of it.
        if picture(&format) {
            return Some(format) == first_picture;
        }
        let Ok(known) = u16::try_from(format) else {
            return false;
        };
        match known {
            CF_TEXT | CF_OEMTEXT => !has_text,
            // These are no memory that can be copied, or only their owner
            // can read them.
            CF_BITMAP | CF_PALETTE | CF_METAFILEPICT | CF_ENHMETAFILE | CF_OWNERDISPLAY
            | CF_DSPTEXT | CF_DSPBITMAP | CF_DSPMETAFILEPICT | CF_DSPENHMETAFILE
            | CF_PRIVATEFIRST..=CF_PRIVATELAST
            | CF_GDIOBJFIRST..=CF_GDIOBJLAST => false,
            _ => true,
        }
    };
    formats.iter().copied().filter(keep).collect()
}

/// The text as Windows keeps it on the clipboard: UTF-16 with a zero at the
/// end, and lines that end in two characters.
fn text_bytes(text: &str) -> Vec<u8> {
    let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
    lines.encode_utf16().chain([0]).flat_map(u16::to_ne_bytes).collect()
}

/// Puts one format on the clipboard, which is open or waits for this format.
fn put(format: u32, data: &[u8]) -> io::Result<()> {
    // SAFETY: the memory is as long as the data, and is written to only while
    // it is locked. It belongs to Windows once the clipboard has taken it.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        let place = GlobalLock(memory);
        if !place.is_null() {
            place.cast::<u8>().copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(memory);
            if !SetClipboardData(format, memory).is_null() {
                return Ok(());
            }
        }
        let error = io::Error::last_os_error();
        GlobalFree(memory);
        Err(error)
    }
}

/// Reads one format of the clipboard, which is open. None if it is empty or
/// has more than `space` bytes.
fn read(format: u32, space: usize) -> Option<Vec<u8>> {
    // SAFETY: the memory belongs to the clipboard and stays until that is
    // closed. It is read only while it is locked, and only as far as it goes.
    unsafe {
        let memory = GetClipboardData(format);
        if memory.is_null() {
            return None;
        }
        let length = GlobalSize(memory);
        if length == 0 || length > space {
            return None;
        }
        let place = GlobalLock(memory);
        if place.is_null() {
            return None;
        }
        let data = slice::from_raw_parts(place.cast::<u8>(), length).to_vec();
        GlobalUnlock(memory);
        Some(data)
    }
}

/// Answers Windows until the deadline, or until `done`.
fn answer_messages(deadline: Instant, done: impl Fn() -> bool) {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is there to be written to, and is then as Windows
        // wrote it.
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if done() || left.is_zero() {
            return;
        }
        // SAFETY: there are no handles, only messages to wait for.
        unsafe { MsgWaitForMultipleObjects(0, null(), 0, milliseconds(Some(left)), QS_ALLINPUT) };
    }
}

/// A window that nobody sees and that only gets messages.
fn window() -> io::Result<HWND> {
    static CLASS: OnceLock<Vec<u16>> = OnceLock::new();
    // SAFETY: the call may do without a name, and then means this program.
    let program = unsafe { GetModuleHandleW(null()) };
    let class = CLASS.get_or_init(|| {
        let name = wide("MicFloat clipboard");
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        // SAFETY: the name ends in a zero, and Windows copies it. Without the
        // class there is no window, which is noticed below.
        unsafe { RegisterClassW(&class) };
        name
    });
    // SAFETY: the name ends in a zero, and the rest may be missing.
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            program,
            null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(window)
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    if message != WM_RENDERFORMAT {
        // SAFETY: these are the values that Windows gave.
        return unsafe { DefWindowProcW(window, message, first, second) };
    }
    if first == TEXT as usize {
        // The reader has the clipboard open.
        let given = PROMISED.with_borrow(|text| put(TEXT, text));
        if given.is_ok() && READ.get().is_none() {
            READ.set(Some(Instant::now()));
        }
    }
    0
}

/// The text on the clipboard, as another program would read it.
#[cfg(test)]
pub(super) fn text_on_the_clipboard() -> Option<String> {
    let _open = Open::by(null_mut()).unwrap();
    let data = read(TEXT, SAVE_BYTES)?;
    let units = data.chunks_exact(2).map(|unit| u16::from_ne_bytes([unit[0], unit[1]]));
    Some(String::from_utf16(&units.take_while(|unit| *unit != 0).collect::<Vec<_>>()).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::keyboard::alone;
    use std::thread;

    const SHORT: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(20);
    const NOTHING: [u32; 0] = [];

    fn names() -> Names {
        Names {
            exclude: 0xc001,
            history: 0xc002,
            cloud: 0xc003,
            ignore: 0xc004,
            object: 0xc005,
            private_object: 0xc006,
        }
    }

    #[test]
    fn what_windows_can_make_again_is_not_saved() {
        let save = |formats: &[u32]| formats_to_save(formats, &names(), false);
        // Text, and what Windows makes out of it.
        assert_eq!(save(&[13, 16, 1, 7]), [13, 16]);
        assert_eq!(save(&[1]), [1]);
        // A picture of a program, as a bitmap that cannot be copied.
        assert_eq!(save(&[2, 8, 17]), [8]);
        assert_eq!(save(&[17, 8, 2]), [17]);
        // Files, a format with a name, and an object.
        assert_eq!(save(&[0xc005, 15, 0xc123, 0xc006]), [15, 0xc123]);
        assert_eq!(save(&[0x80, 0x82, 0x200, 0x2ff, 0x300, 0x3ff, 3, 14]), NOTHING);
    }

    #[test]
    fn a_secret_is_not_saved() {
        assert_eq!(formats_to_save(&[13, 0xc001], &names(), false), NOTHING);
        assert_eq!(formats_to_save(&[13, 0xc004], &names(), false), NOTHING);
        assert_eq!(formats_to_save(&[13, 0xc002], &names(), true), NOTHING);
        // One that may be in the history is none.
        assert_eq!(formats_to_save(&[13, 0xc002], &names(), false), [13, 0xc002]);
    }

    #[test]
    fn lines_end_as_windows_wants_it() {
        let units = |text: &str| -> Vec<u8> {
            text.encode_utf16().flat_map(u16::to_ne_bytes).collect()
        };
        assert_eq!(text_bytes("a\nb\r\nc"), units("a\r\nb\r\nc\0"));
        assert_eq!(text_bytes("\u{e9}\u{1f600}"), units("\u{e9}\u{1f600}\0"));
    }

    #[test]
    fn a_copy_stays_when_its_window_is_gone() {
        let _alone = alone();
        let mut clipboard = Clipboard::open().unwrap();
        clipboard.copy("Gr\u{fc}\u{df}e \u{1f600}").unwrap();
        // SAFETY: the call takes a number.
        let private = unsafe { IsClipboardFormatAvailable(clipboard.names.exclude) };
        assert_eq!(private, 0);
        drop(clipboard);
        assert_eq!(text_on_the_clipboard().as_deref(), Some("Gr\u{fc}\u{df}e \u{1f600}"));
    }

    #[test]
    fn a_read_is_noticed_and_the_old_content_comes_back() {
        let _alone = alone();
        let mut clipboard = Clipboard::open().unwrap();
        clipboard.copy("old").unwrap();
        clipboard.offer_for_paste("new").unwrap();
        assert!(!clipboard.was_read(SHORT));
        let app = thread::spawn(text_on_the_clipboard);
        assert!(clipboard.was_read(LONG));
        assert_eq!(app.join().unwrap().as_deref(), Some("new"));
        clipboard.put_back().unwrap();
        assert_eq!(text_on_the_clipboard().as_deref(), Some("old"));
    }

    #[test]
    fn what_was_copied_since_stays() {
        let _alone = alone();
        let mut clipboard = Clipboard::open().unwrap();
        clipboard.copy("old").unwrap();
        clipboard.offer_for_paste("new").unwrap();
        let user = thread::spawn(|| {
            text_on_the_clipboard();
            Clipboard::open().unwrap().copy("copied by the user").unwrap();
        });
        assert!(clipboard.was_read(LONG));
        user.join().unwrap();
        clipboard.put_back().unwrap();
        assert_eq!(text_on_the_clipboard().as_deref(), Some("copied by the user"));
    }

    #[test]
    fn a_secret_does_not_come_back() {
        let _alone = alone();
        let mut clipboard = Clipboard::open().unwrap();
        let secret = [(TEXT, text_bytes("secret")), (clipboard.names.exclude, vec![0; 4])];
        Open::by(clipboard.window).unwrap().fill(&secret).unwrap();
        clipboard.offer_for_paste("new").unwrap();
        assert!(clipboard.saved.is_empty());
        let app = thread::spawn(text_on_the_clipboard);
        assert!(clipboard.was_read(LONG));
        app.join().unwrap();
        clipboard.put_back().unwrap();
        assert_eq!(text_on_the_clipboard(), None);
    }
}
