//! The clipboard of the dictation. It lends the text to the app that pastes,
//! notices that the app has read it, and puts back what the user had.
//!
//! The text for a paste is only promised to macOS, which asks this program for
//! it when an app reads it. That is how a read is noticed. macOS asks through
//! the run loop of a thread, so this file runs that of its own thread while it
//! waits, and the main thread has to run its loop as well.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use objc2::mutability::InteriorMutable;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send, msg_send_id, sel};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardItemDataProvider,
    NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSString};

use super::event_loop;

/// The argument that makes this program the owner of the clipboard on Linux.
/// macOS needs none.
pub const SERVER_ARGUMENT: &str = "serve-clipboard";

/// Some apps read the clipboard more than once for one paste.
const READ_QUIET: Duration = Duration::from_millis(500);
/// How long the text stays after the keys when somebody has read it before
/// them: macOS keeps it then, and nobody hears of the app any more.
const BLIND_TIME: Duration = Duration::from_millis(1500);
/// How long one turn of the run loop is.
const STEP: Duration = Duration::from_millis(10);
/// Limits for saving what the user had copied.
const SAVE_BYTES: usize = 64 * 1024 * 1024;
const SAVE_TIME: Duration = Duration::from_millis(1500);

const TEXT: &str = "public.utf8-plain-text";
/// Marks from nspasteboard.org. They ask programs that watch the clipboard to
/// look away: the content is gone soon, and it is private.
const TRANSIENT: &str = "org.nspasteboard.TransientType";
const CONCEALED: &str = "org.nspasteboard.ConcealedType";

/// The items on the clipboard, each with its types and their data.
type Content = Vec<Vec<(String, Vec<u8>)>>;

/// A text that is handed over when somebody reads it.
struct Promise {
    text: String,
    read: Mutex<Option<Instant>>,
}

impl Promise {
    fn keep(&self) -> &str {
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        read.get_or_insert_with(Instant::now);
        &self.text
    }

    fn read(&self) -> Option<Instant> {
        *self.read.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

declare_class!(
    /// What macOS asks for the promised text.
    struct Provider;

    // SAFETY: NSObject asks nothing of its subclasses, and the class has no
    // `Drop`. It is only read from, on whichever thread macOS likes.
    unsafe impl ClassType for Provider {
        type Super = NSObject;
        type Mutability = InteriorMutable;
        const NAME: &'static str = "MicFloatPromise";
    }

    impl DeclaredClass for Provider {
        type Ivars = Arc<Promise>;
    }

    unsafe impl NSObjectProtocol for Provider {}

    unsafe impl NSPasteboardItemDataProvider for Provider {
        #[method(pasteboard:item:provideDataForType:)]
        fn provide(&self, _board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSString) {
            let text = NSString::from_str(self.ivars().keep());
            // SAFETY: the item and the type are those that macOS asks for.
            unsafe { item.setString_forType(&text, kind) };
        }
    }
);

impl Provider {
    fn new(promise: Arc<Promise>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(promise);
        // SAFETY: `init` of NSObject takes nothing and gives the object.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// The clipboard, for the thread that opened it.
pub(super) struct Clipboard {
    board: Retained<NSPasteboard>,
    saved: Content,
    /// The number of the change that put the text there.
    change: isize,
    /// The text, and who hands it over.
    promised: Option<(Arc<Promise>, Retained<Provider>)>,
}

impl Clipboard {
    pub(super) fn open() -> Self {
        // SAFETY: the call takes nothing.
        Self::on(unsafe { NSPasteboard::generalPasteboard() })
    }

    fn on(board: Retained<NSPasteboard>) -> Self {
        Self {
            board,
            saved: Content::new(),
            change: 0,
            promised: None,
        }
    }

    /// Leaves the text on the clipboard as if the user had copied it.
    pub(super) fn copy(&mut self, text: &str) -> Result<(), String> {
        self.fill(&[vec![(TEXT.to_owned(), text.as_bytes().to_vec())]])
    }

    /// Saves what the user had copied and promises the text to the app that
    /// is about to paste, marked as private and for this Mac only.
    pub(super) fn offer_for_paste(&mut self, text: &str) -> Result<(), String> {
        self.saved = self.save();
        let promise = Arc::new(Promise {
            text: text.to_owned(),
            read: Mutex::new(None),
        });
        let provider = Provider::new(promise.clone());
        // SAFETY: the provider lives until the text is off the clipboard, and
        // the item is new and goes on one clipboard only.
        let taken = unsafe {
            let item = NSPasteboardItem::new();
            let kinds = NSArray::from_vec(vec![NSString::from_str(TEXT)]);
            let promised =
                item.setDataProvider_forTypes(ProtocolObject::from_ref(&*provider), &kinds);
            for mark in [TRANSIENT, CONCEALED] {
                item.setData_forType(&NSData::with_bytes(&[]), &NSString::from_str(mark));
            }
            self.change = self.board.prepareForNewContentsWithOptions(
                NSPasteboardContentsOptions::NSPasteboardContentsCurrentHostOnly,
            );
            promised && self.write(vec![item])
        };
        self.promised = Some((promise, provider));
        taken.then_some(()).ok_or_else(|| REFUSED.into())
    }

    /// Whether an app reads the text within `patience` after the keys.
    pub(super) fn was_read(&self, keys: Instant, patience: Duration) -> bool {
        while self.free_at(keys).is_none() {
            if keys.elapsed() >= patience {
                return false;
            }
            event_loop::turn(STEP);
        }
        true
    }

    /// Puts back what the user had, unless something was copied since. Call
    /// this after a read.
    pub(super) fn put_back(&mut self, keys: Instant) -> Result<(), String> {
        let free = self.free_at(keys).unwrap_or(keys + BLIND_TIME);
        while Instant::now() < free {
            event_loop::turn(STEP);
        }
        // SAFETY: the call takes nothing.
        if unsafe { self.board.changeCount() } != self.change {
            return Ok(());
        }
        let saved = std::mem::take(&mut self.saved);
        self.fill(&saved)
    }

    fn free_at(&self, keys: Instant) -> Option<Instant> {
        free_at(self.promised.as_ref()?.0.read(), keys)
    }

    /// Replaces everything on the clipboard.
    fn fill(&self, content: &[Vec<(String, Vec<u8>)>]) -> Result<(), String> {
        // SAFETY: each item is new and goes on one clipboard only.
        let taken = unsafe {
            self.board.clearContents();
            let item = |types: &Vec<(String, Vec<u8>)>| {
                let item = NSPasteboardItem::new();
                for (kind, data) in types {
                    item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
                }
                item
            };
            content.is_empty() || self.write(content.iter().map(item).collect())
        };
        taken.then_some(()).ok_or_else(|| REFUSED.into())
    }

    /// Adds the items to an empty clipboard.
    fn write(&self, items: Vec<Retained<NSPasteboardItem>>) -> bool {
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
            items.into_iter().map(ProtocolObject::from_retained).collect();
        // SAFETY: the items are complete.
        unsafe { self.board.writeObjects(&NSArray::from_vec(items)) }
    }

    /// What is on the clipboard, as far as it is worth and safe to keep.
    fn save(&self) -> Content {
        if !self.may_read() {
            eprintln!(
                "micfloat: the old clipboard is lost: macOS does not let MicFloat read what \
                 other apps have copied"
            );
            return Content::new();
        }
        // SAFETY: the calls only read. An item that is gone gives nothing.
        unsafe {
            let Some(items) = self.board.pasteboardItems() else {
                return Content::new();
            };
            let items: Vec<_> = items
                .to_vec()
                .into_iter()
                .map(|item| {
                    let types = item.types();
                    let types: Vec<String> =
                        types.to_vec().into_iter().map(|kind| kind.to_string()).collect();
                    (item, types)
                })
                .collect();
            let types: Vec<Vec<String>> = items.iter().map(|(_, types)| types.clone()).collect();
            let deadline = Instant::now() + SAVE_TIME;
            save_within(SAVE_BYTES, &types, |item, kind| {
                if Instant::now() >= deadline {
                    return None;
                }
                let data = items[item].0.dataForType(&NSString::from_str(kind))?;
                Some(data.bytes().to_vec())
            })
        }
    }

    /// Whether macOS lets this program read the clipboard without a question.
    /// Newer versions have a setting for each app.
    fn may_read(&self) -> bool {
        const ASK: isize = 1;
        const NEVER: isize = 3;
        // SAFETY: the method takes nothing and gives a number, and is only
        // called where there is one.
        let setting: isize = unsafe {
            let known: bool = msg_send![&self.board, respondsToSelector: sel!(accessBehavior)];
            if !known {
                return true;
            }
            msg_send![&self.board, accessBehavior]
        };
        setting != ASK && setting != NEVER
    }
}

const REFUSED: &str = "the clipboard did not take the text";

/// When the clipboard is free again after a paste. Nothing if the text was not
/// read.
fn free_at(read: Option<Instant>, keys: Instant) -> Option<Instant> {
    let read = read?;
    // A read before the keys was not the app: a program that watches the
    // clipboard was faster.
    Some(if read >= keys { read + READ_QUIET } else { keys + BLIND_TIME })
}

/// Reads what is worth keeping of the items with these types. What does not
/// fit into `space` is left out, the rest is still worth keeping.
fn save_within(
    mut space: usize,
    items: &[Vec<String>],
    read: impl Fn(usize, &str) -> Option<Vec<u8>>,
) -> Content {
    let is_private = |kind: &String| kind == CONCEALED || kind == TRANSIENT;
    if items.iter().flatten().any(is_private) {
        // A password, or what is gone soon anyway: its owner takes it away
        // later, and could not do so once it was put back.
        return Content::new();
    }
    let mut content = Content::new();
    for (number, types) in items.iter().enumerate() {
        let mut item = Vec::new();
        for kind in types.iter().filter(|kind| !is_promised_file(kind)) {
            if let Some(data) = read(number, kind).filter(|data| data.len() <= space) {
                space -= data.len();
                item.push((kind.clone(), data));
            }
        }
        if !item.is_empty() {
            content.push(item);
        }
    }
    content
}

/// Files that an app would only make when they are pasted. Reading them could
/// make them, and without that app they mean nothing.
fn is_promised_file(kind: &str) -> bool {
    kind.starts_with("com.apple.pasteboard.promised-") || kind.contains("NSPromise")
}

// That another program reads the text is in `tests/macos.rs`.
#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard that only the test knows. The one of the user stays as it
    /// is.
    fn private() -> Clipboard {
        // SAFETY: the call takes nothing.
        Clipboard::on(unsafe { NSPasteboard::pasteboardWithUniqueName() })
    }

    fn text_on(clipboard: &Clipboard) -> Option<String> {
        // SAFETY: the call only reads.
        let text = unsafe { clipboard.board.stringForType(&NSString::from_str(TEXT)) };
        text.map(|text| text.to_string())
    }

    fn types_on(clipboard: &Clipboard) -> Vec<String> {
        // SAFETY: the calls only read.
        let items = unsafe { clipboard.board.pasteboardItems() }.unwrap();
        items
            .to_vec()
            .into_iter()
            .flat_map(|item| {
                // SAFETY: as above.
                let types = unsafe { item.types() };
                types.to_vec().into_iter().map(|kind| kind.to_string()).collect::<Vec<_>>()
            })
            .collect()
    }

    fn owned(items: &[&[&str]]) -> Vec<Vec<String>> {
        let owned = |types: &&[&str]| types.iter().map(|kind| kind.to_string()).collect();
        items.iter().map(owned).collect()
    }

    #[test]
    fn a_copied_text_has_no_marks() {
        let mut clipboard = private();
        clipboard.copy("Grüße \u{1f600}").unwrap();
        assert_eq!(text_on(&clipboard).as_deref(), Some("Grüße \u{1f600}"));
        assert!(!types_on(&clipboard).iter().any(|kind| kind.contains("nspasteboard")));
    }

    #[test]
    fn a_text_is_lent_and_everything_comes_back() {
        let mut clipboard = private();
        let old = vec![
            vec![(TEXT.to_owned(), b"one".to_vec()), ("public.html".into(), b"<b>one</b>".to_vec())],
            vec![(TEXT.to_owned(), b"two".to_vec())],
        ];
        clipboard.fill(&old).unwrap();
        clipboard.offer_for_paste("dictated").unwrap();
        let types = types_on(&clipboard);
        for kind in [TEXT, TRANSIENT, CONCEALED] {
            assert!(types.iter().any(|other| other == kind), "{kind} is not in {types:?}");
        }
        let keys = Instant::now();
        assert!(!clipboard.was_read(keys, Duration::from_millis(30)));
        assert_eq!(text_on(&clipboard).as_deref(), Some("dictated"));
        assert!(clipboard.was_read(keys, Duration::ZERO));
        clipboard.put_back(keys).unwrap();
        assert!(keys.elapsed() >= READ_QUIET);
        // macOS may add types of its own that say the same in another way.
        let back = clipboard.save();
        assert_eq!(back.len(), 2);
        for (old, back) in old.iter().zip(&back) {
            assert!(old.iter().all(|kind| back.contains(kind)));
        }
    }

    #[test]
    fn what_was_copied_meanwhile_stays() {
        let mut clipboard = private();
        clipboard.copy("old").unwrap();
        clipboard.offer_for_paste("dictated").unwrap();
        let keys = Instant::now();
        text_on(&clipboard);
        // SAFETY: there is a clipboard with this name.
        let other = unsafe { NSPasteboard::pasteboardWithName(&clipboard.board.name()) };
        Clipboard::on(other).copy("copied by the user").unwrap();
        clipboard.put_back(keys).unwrap();
        assert_eq!(text_on(&clipboard).as_deref(), Some("copied by the user"));
    }

    #[test]
    fn an_empty_clipboard_is_empty_again() {
        let mut clipboard = private();
        clipboard.offer_for_paste("dictated").unwrap();
        let keys = Instant::now();
        assert_eq!(text_on(&clipboard).as_deref(), Some("dictated"));
        clipboard.put_back(keys).unwrap();
        assert_eq!(text_on(&clipboard), None);
    }

    #[test]
    fn a_read_before_the_keys_is_not_the_app() {
        let keys = Instant::now();
        let later = keys + Duration::from_millis(40);
        assert_eq!(free_at(None, keys), None);
        assert_eq!(free_at(Some(later), keys), Some(later + READ_QUIET));
        assert_eq!(free_at(Some(keys), later), Some(later + BLIND_TIME));
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let items = owned(&[&["big", "small"], &["big"], &["gone", "small"]]);
        let read = |_: usize, kind: &str| match kind {
            "big" => Some(vec![0; 100]),
            "small" => Some(vec![1; 10]),
            _ => None,
        };
        let small = ("small".to_owned(), vec![1; 10]);
        assert_eq!(save_within(25, &items, read), [[small.clone()], [small]]);
    }

    #[test]
    fn private_content_and_promised_files_are_not_read() {
        let read = |_: usize, kind: &str| Some(kind.as_bytes().to_vec());
        let secret = owned(&[&[TEXT], &[TEXT, CONCEALED]]);
        assert!(save_within(SAVE_BYTES, &secret, read).is_empty());
        let promise = "com.apple.pasteboard.promised-file-content-type";
        let files = owned(&[&[promise, TEXT], &[promise]]);
        let text = (TEXT.to_owned(), TEXT.as_bytes().to_vec());
        assert_eq!(save_within(SAVE_BYTES, &files, read), [[text]]);
    }
}
