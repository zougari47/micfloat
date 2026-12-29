//! Which key writes a letter. A key is a place on the keyboard for macOS, and
//! the layout that the user has chosen says what each place writes.

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicU16, Ordering};

use objc2_core_foundation::{CFData, CFRetained, CFString, CFType};

use super::event_loop::on_main_thread;

/// The places that can write a letter or a digit.
const PLACES: std::ops::RangeInclusive<u16> = 0..=50;

/// The letters and digits on a US keyboard, for when the layout has no answer.
const US: [(char, u16); 36] = [
    ('A', 0), ('B', 11), ('C', 8), ('D', 2), ('E', 14), ('F', 3), ('G', 5), ('H', 4), ('I', 34),
    ('J', 38), ('K', 40), ('L', 37), ('M', 46), ('N', 45), ('O', 31), ('P', 35), ('Q', 12),
    ('R', 15), ('S', 1), ('T', 17), ('U', 32), ('V', 9), ('W', 13), ('X', 7), ('Y', 16), ('Z', 6),
    ('0', 29), ('1', 18), ('2', 19), ('3', 20), ('4', 21), ('5', 23), ('6', 22), ('7', 26),
    ('8', 28), ('9', 25),
];

/// The place of V, for the paste. It is asked for on the main thread and used
/// on another one.
static PASTE_KEY: AtomicU16 = AtomicU16::new(9);

const DISPLAY: u16 = 3;
const NO_DEAD_KEYS: u32 = 1;
const NO_MODIFIERS: u32 = 0;
/// `cmdKey` of Events.h, shifted as `UCKeyTranslate` wants it.
const COMMAND: u32 = 1;

// From TextInputSources.h, UnicodeUtilities.h and LowMem.h.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut CFType;
    fn TISGetInputSourceProperty(source: &CFType, name: &CFString) -> *mut c_void;
    fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        size: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
    fn LMGetKbdType() -> u8;
}

/// The queue of the main thread, in dispatch/queue.h.
#[repr(C)]
struct Queue([u8; 0]);

unsafe extern "C" {
    static _dispatch_main_q: Queue;
    fn dispatch_async_f(
        queue: *const Queue,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
}

/// The place that writes this capital letter or digit.
///
/// The layout can only be asked on the main thread: macOS ends a program that
/// asks elsewhere. There the answer is that of a US keyboard.
pub fn place_of(letter: char) -> Option<u16> {
    place(letter, &[NO_MODIFIERS])
}

/// The place of V while Command is held, as last learned.
pub fn paste_key() -> u16 {
    PASTE_KEY.load(Ordering::Relaxed)
}

/// Looks up the place of V. The main thread does it as soon as it can, and
/// nobody waits for it. Until then V is where a US keyboard has it.
pub fn learn_paste_key() {
    extern "C" fn learn(_: *mut c_void) {
        // With Command first: some layouts are another one then.
        if let Some(code) = place('V', &[COMMAND, NO_MODIFIERS]) {
            PASTE_KEY.store(code, Ordering::Relaxed);
        }
    }
    if on_main_thread() {
        learn(null_mut());
    } else {
        // SAFETY: the queue is there as long as the process, and `learn`
        // needs no context.
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, null_mut(), learn) };
    }
}

fn place(letter: char, held: &[u32]) -> Option<u16> {
    let layout = on_main_thread().then(Layout::current).flatten();
    let asked = layout.and_then(|layout| {
        held.iter().find_map(|held| find(letter, |code| layout.writes(code, *held)))
    });
    asked.or_else(|| on_a_us_keyboard(letter))
}

/// The first place that writes the letter, whether small or capital.
fn find(letter: char, writes: impl Fn(u16) -> Option<char>) -> Option<u16> {
    PLACES
        .into_iter()
        .find(|code| writes(*code).is_some_and(|written| written.eq_ignore_ascii_case(&letter)))
}

fn on_a_us_keyboard(letter: char) -> Option<u16> {
    let letter = letter.to_ascii_uppercase();
    US.iter().find(|(name, _)| *name == letter).map(|(_, code)| *code)
}

/// The layout of the user, or the one that writes Latin letters if the user's
/// own does not.
struct Layout {
    /// Keeps the data alive.
    _source: CFRetained<CFType>,
    data: *const c_void,
}

impl Layout {
    /// Only for the main thread.
    fn current() -> Option<Self> {
        // SAFETY: this is the main thread. The source is a new reference, which
        // `CFRetained` gives back. Its property is data that lives as long as
        // the source, or null.
        unsafe {
            let source = NonNull::new(TISCopyCurrentASCIICapableKeyboardLayoutInputSource())?;
            let source = CFRetained::from_raw(source);
            let data = TISGetInputSourceProperty(&source, kTISPropertyUnicodeKeyLayoutData);
            let data = data.cast::<CFData>().as_ref()?.byte_ptr();
            Some(Self { _source: source, data: data.cast() })
        }
    }

    /// What a place writes, if it is one character.
    fn writes(&self, code: u16, modifiers: u32) -> Option<char> {
        let mut dead_keys = 0;
        let mut length = 0;
        let mut text = [0u16; 4];
        // SAFETY: the layout lives as long as `self`. The rest is there to be
        // written to, and the size is that of `text`.
        let status = unsafe {
            UCKeyTranslate(
                self.data,
                code,
                DISPLAY,
                modifiers,
                LMGetKbdType().into(),
                NO_DEAD_KEYS,
                &mut dead_keys,
                text.len(),
                &mut length,
                text.as_mut_ptr(),
            )
        };
        (status == 0 && length == 1).then(|| char::from_u32(text[0].into())).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_found_where_the_layout_has_it() {
        // Places 0, 12 and 41 of a French keyboard.
        let french = |code| match code {
            0 => Some('q'),
            12 => Some('a'),
            41 => Some('m'),
            18 => Some('&'),
            _ => None,
        };
        assert_eq!(find('A', french), Some(12));
        assert_eq!(find('Q', french), Some(0));
        assert_eq!(find('M', french), Some(41));
        // It writes digits with Shift only.
        assert_eq!(find('1', french), None);
    }

    #[test]
    fn a_us_keyboard_has_every_letter_and_digit_once() {
        let mut places: Vec<u16> = ('A'..='Z')
            .chain('0'..='9')
            .map(|letter| on_a_us_keyboard(letter).unwrap())
            .collect();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), 36);
        assert!(places.iter().all(|code| PLACES.contains(code)));
        assert_eq!(on_a_us_keyboard('v'), Some(9));
        assert_eq!(on_a_us_keyboard('é'), None);
    }

    #[test]
    fn elsewhere_than_on_the_main_thread_the_answer_is_that_of_a_us_keyboard() {
        assert_eq!(place_of('M'), Some(46));
        assert_eq!(paste_key(), 9);
    }
}
