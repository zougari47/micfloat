//! Presses the paste keys, and finds out whether Windows will let it.

use std::io;
use std::mem;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::key::is_down;

/// Held from the moment when the text goes on the clipboard until the user's
/// own content is back.
static BUSY: Mutex<()> = Mutex::new(());
/// Whether nothing new may start, as the process is about to end.
static SETTLED: Mutex<bool> = Mutex::new(false);

/// The longest that a paste takes once the text is on the clipboard: an app
/// that does not read it, and then another one that holds the clipboard.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(4);
const SETTLE_STEP: Duration = Duration::from_millis(5);
/// How often to look whether the user still holds a key.
const LOOK: Duration = Duration::from_millis(15);

/// What the user may still hold from the key of the dictation.
const MODIFIER_KEYS: [u16; 8] = [
    VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN,
];

/// Work that the end of the process must not interrupt.
pub(super) fn busy() -> MutexGuard<'static, ()> {
    BUSY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Call before ending the process early. Waits a moment for work that should
/// not be interrupted, and keeps new work from starting.
pub fn settle() {
    let mut settled = SETTLED.lock().unwrap_or_else(PoisonError::into_inner);
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    while !*settled {
        match BUSY.try_lock() {
            Ok(guard) => mem::forget(guard),
            Err(TryLockError::Poisoned(guard)) => mem::forget(guard),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(SETTLE_STEP);
                continue;
            }
            Err(TryLockError::WouldBlock) => {}
        }
        *settled = true;
    }
}

/// Waits until the user holds no modifier key, for at most `patience`.
pub(super) fn wait_for_modifiers(patience: Duration) {
    let deadline = Instant::now() + patience;
    while !held_modifiers().is_empty() && Instant::now() < deadline {
        thread::sleep(LOOK);
    }
}

fn held_modifiers() -> Vec<u16> {
    MODIFIER_KEYS.into_iter().filter(|code| is_down(*code)).collect()
}

/// Presses Ctrl+V. Keys that the user still holds are lifted first.
pub(super) fn paste() -> Result<(), String> {
    send_all(&paste_strokes(&held_modifiers()))
}

/// One key going down or up.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stroke {
    code: u16,
    down: bool,
}

const fn down(code: u16) -> Stroke {
    Stroke { code, down: true }
}

const fn up(code: u16) -> Stroke {
    Stroke { code, down: false }
}

/// The strokes of Ctrl+V when the user still holds the modifiers `held`.
///
/// Control goes down before the others are lifted: Alt or the Windows key
/// that comes up alone opens a menu.
fn paste_strokes(held: &[u16]) -> Vec<Stroke> {
    let in_the_way = |code: &u16| ![VK_LCONTROL, VK_RCONTROL].contains(code);
    let lifted = held.iter().copied().filter(in_the_way).map(up);
    [down(VK_LCONTROL)]
        .into_iter()
        .chain(lifted)
        .chain([down(VK_V), up(VK_V), up(VK_LCONTROL)])
        .collect()
}

/// What lifts the keys that these strokes leave down, the last one first.
fn release_strokes(sent: &[Stroke]) -> Vec<Stroke> {
    let mut left: Vec<u16> = Vec::new();
    for stroke in sent {
        left.retain(|code| *code != stroke.code);
        if stroke.down {
            left.push(stroke.code);
        }
    }
    left.into_iter().rev().map(up).collect()
}

fn send_all(strokes: &[Stroke]) -> Result<(), String> {
    let (sent, error) = send(strokes);
    if sent == strokes.len() {
        return Ok(());
    }
    // No key may stay down. Once more if this is refused as well.
    let release = release_strokes(&strokes[..sent]);
    if send(&release).0 < release.len() {
        send(&release);
    }
    Err(format!("Windows did not take the keys: {error}"))
}

/// Returns how many of the strokes Windows took, and its last error.
fn send(strokes: &[Stroke]) -> (usize, io::Error) {
    let inputs: Vec<INPUT> = strokes.iter().map(input).collect();
    let size = mem::size_of::<INPUT>() as i32;
    // SAFETY: the pointer and the number are those of the list, and the size
    // is that of its members.
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size) };
    (sent as usize, io::Error::last_os_error())
}

fn input(stroke: &Stroke) -> INPUT {
    let extended = [VK_RCONTROL, VK_RMENU, VK_LWIN, VK_RWIN].contains(&stroke.code);
    let mut flags = 0;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !stroke.down {
        flags |= KEYEVENTF_KEYUP;
    }
    // SAFETY: the call takes two numbers.
    let scan = unsafe { MapVirtualKeyW(stroke.code.into(), MAPVK_VK_TO_VSC) };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: stroke.code,
                // Some programs, such as remote desktops, look at this only.
                wScan: scan as u16,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Whether the window in front takes keys from this program. SendInput does
/// not tell when Windows throws them away.
pub(super) fn window_takes_keys() -> Result<(), String> {
    // SAFETY: the calls take no pointers but the place for the number of the
    // process. Nothing goes wrong if the window is gone by then.
    let process = unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            // Nobody will read the text, and that is noticed later.
            return Ok(());
        }
        let mut number = 0;
        GetWindowThreadProcessId(window, &mut number);
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, number)
    };
    let theirs = (!process.is_null())
        // SAFETY: the handle is new and belongs to nobody else.
        .then(|| unsafe { OwnedHandle::from_raw_handle(process) })
        .and_then(|process| integrity(process.as_raw_handle()));
    // SAFETY: the handle that this gives needs no closing.
    let ours = integrity(unsafe { GetCurrentProcess() });
    if may_press(ours, theirs) {
        Ok(())
    } else {
        Err("the window in front has more rights than MicFloat, such as those of an \
             administrator, and takes no keys from it"
            .into())
    }
}

/// Windows passes keys on to programs with the same rights or fewer. A program
/// that does not even let itself be looked at has more.
fn may_press(ours: Option<u32>, theirs: Option<u32>) -> bool {
    match (ours, theirs) {
        (Some(ours), Some(theirs)) => ours >= theirs,
        _ => false,
    }
}

/// How much Windows trusts a process: more for one that runs as administrator.
fn integrity(process: HANDLE) -> Option<u32> {
    let mut token = null_mut();
    // SAFETY: `process` is an open handle, and the new handle is written to
    // `token`, which then owns it.
    let token = unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        OwnedHandle::from_raw_handle(token)
    };
    // Numbers of 64 bits, so that the start fits the structure.
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the pointer and the size are those of the buffer. Once Windows
    // has filled it, it starts with the structure, which points to an SID in
    // the same buffer. The last part of that SID is the level.
    unsafe {
        let filled = GetTokenInformation(
            token.as_raw_handle(),
            TokenIntegrityLevel,
            buffer.as_mut_ptr().cast(),
            mem::size_of_val(&buffer) as u32,
            &mut length,
        );
        if filled == 0 {
            return None;
        }
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let parts = u32::from(*GetSidSubAuthorityCount(label.Label.Sid));
        Some(*GetSidSubAuthority(label.Label.Sid, parts.checked_sub(1)?))
    }
}

/// For tests that press real keys or use the real clipboard: there is only one
/// of each.
#[cfg(test)]
pub(super) fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Presses the keys in this order and lifts them the other way round.
#[cfg(test)]
pub(super) fn press(codes: &[u16]) -> Result<(), String> {
    send_all(&codes.iter().copied().map(down).collect::<Vec<_>>())
}

#[cfg(test)]
pub(super) fn lift(codes: &[u16]) -> Result<(), String> {
    send_all(&codes.iter().rev().copied().map(up).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_control_and_v_are_pressed() {
        let plain = [down(VK_LCONTROL), down(VK_V), up(VK_V), up(VK_LCONTROL)];
        assert_eq!(paste_strokes(&[]), plain);
        // Control is wanted, whoever holds it.
        assert_eq!(paste_strokes(&[VK_LCONTROL]), plain);
    }

    #[test]
    fn keys_in_the_way_are_lifted_while_control_is_down() {
        let strokes = paste_strokes(&[VK_LCONTROL, VK_LMENU, VK_RWIN]);
        assert_eq!(
            strokes,
            [
                down(VK_LCONTROL),
                up(VK_LMENU),
                up(VK_RWIN),
                down(VK_V),
                up(VK_V),
                up(VK_LCONTROL)
            ]
        );
    }

    #[test]
    fn no_key_stays_down_wherever_the_strokes_end() {
        let strokes = paste_strokes(&[VK_LMENU]);
        let left = |sent: usize| release_strokes(&strokes[..sent]);
        assert_eq!(left(0), []);
        assert_eq!(left(2), [up(VK_LCONTROL)]);
        assert_eq!(left(3), [up(VK_V), up(VK_LCONTROL)]);
        assert_eq!(left(4), [up(VK_LCONTROL)]);
        assert_eq!(left(strokes.len()), []);
    }

    #[test]
    fn keys_go_to_windows_with_the_same_rights_or_fewer() {
        let (low, medium, high) = (Some(0x1000), Some(0x2000), Some(0x3000));
        assert!(may_press(medium, medium));
        assert!(may_press(medium, low));
        assert!(may_press(high, medium));
        assert!(!may_press(medium, high));
        assert!(!may_press(medium, None));
        assert!(!may_press(None, medium));
    }

    #[test]
    fn windows_knows_the_rights_of_this_process() {
        // SAFETY: the handle that this gives needs no closing.
        let level = integrity(unsafe { GetCurrentProcess() });
        // From "low" to "system".
        assert!(level.is_some_and(|level| (0x1000..=0x4000).contains(&level)), "{level:?}");
    }

    #[test]
    fn lifted_keys_have_the_right_side() {
        let flags = |stroke| {
            // SAFETY: `input` always fills the part for keys.
            unsafe { input(&stroke).Anonymous.ki.dwFlags }
        };
        assert_eq!(flags(down(VK_LMENU)), 0);
        assert_eq!(flags(up(VK_LMENU)), KEYEVENTF_KEYUP);
        assert_eq!(flags(up(VK_RMENU)), KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY);
    }
}
