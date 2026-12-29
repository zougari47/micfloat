//! The event loop of macOS, for a process that has no window.
//!
//! macOS tells of a hot key only through the event loop of the main thread. The
//! helper waits there for its descriptors, so its wait has to be one in this
//! loop. The thread sleeps in it as it does in `poll`.

use std::ffi::c_void;
use std::os::fd::RawFd;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFFileDescriptor, CFFileDescriptorContext, CFOptionFlags, CFRetained, CFRunLoop,
    CFRunLoopRunResult, CFRunLoopSource, kCFFileDescriptorReadCallBack, kCFRunLoopDefaultMode,
};

use super::opening;

/// How often to look when macOS cannot watch the descriptors.
const LOOK: Duration = Duration::from_millis(100);

/// "Wait forever", as `ReceiveNextEvent` writes it.
const FOREVER: f64 = -1.0;
const NO_ERROR: i32 = 0;
/// The time is over, and somebody ended the loop: both are what a wait is for.
const TIMED_OUT: i32 = -9875;
const QUIT: i32 = -9876;

// From CarbonEventsCore.h and CarbonEvents.h.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn ReceiveNextEvent(
        count: usize,
        kinds: *const c_void,
        seconds: f64,
        pull: u8,
        event: *mut *mut c_void,
    ) -> i32;
    fn SendEventToEventTarget(event: *mut c_void, target: *mut c_void) -> i32;
    fn GetEventDispatcherTarget() -> *mut c_void;
    fn ReleaseEvent(event: *mut c_void);
    fn GetMainEventLoop() -> *mut c_void;
    fn QuitEventLoop(event_loop: *mut c_void) -> i32;
}

/// Whether this is the thread that the process started with.
pub fn on_main_thread() -> bool {
    // SAFETY: the call takes nothing.
    unsafe { libc::pthread_main_np() == 1 }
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

/// Lets the main thread do this as soon as it runs its loop. Nobody waits for
/// it. `work` gets a null pointer.
pub fn soon(work: extern "C" fn(*mut c_void)) {
    // SAFETY: the queue is there as long as the process, and `work` needs no
    // context.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, null_mut(), work) };
}

/// Runs the event loop until `ready` says so, or for `patience`. It asks
/// `ready` again whenever one of the descriptors can be read or an event has
/// come. Only for the main thread.
pub fn wait(descriptors: &[RawFd], ready: impl Fn() -> bool, patience: Option<Duration>) {
    let end = patience.and_then(|patience| Instant::now().checked_add(patience));
    let watches: Option<Vec<Watch>> = descriptors.iter().map(|fd| Watch::new(*fd)).collect();
    while !ready() {
        let mut left = end.map(|end| end.saturating_duration_since(Instant::now()));
        if left == Some(Duration::ZERO) {
            return;
        }
        match &watches {
            Some(watches) => watches.iter().for_each(Watch::arm),
            None => left = Some(left.map_or(LOOK, |left| left.min(LOOK))),
        }
        if !next_event(left) {
            // The loop does not run. Never seen: this only keeps such a Mac
            // from getting hot.
            thread::sleep(left.map_or(LOOK, |left| left.min(LOOK)));
        }
    }
}

/// Waits for one event and gives it to those who listen for it. Returns false
/// if the loop cannot do that.
fn next_event(patience: Option<Duration>) -> bool {
    let seconds = patience.map_or(FOREVER, |patience| patience.as_secs_f64());
    autoreleasepool(|_| {
        let mut event = null_mut();
        // SAFETY: no kinds are named, which means all, and `event` is there to
        // be written to. An event that was pulled out belongs to this function,
        // which gives it back.
        unsafe {
            match ReceiveNextEvent(0, null(), seconds, 1, &mut event) {
                NO_ERROR => {
                    if !opening::hand_over(event) {
                        SendEventToEventTarget(event, GetEventDispatcherTarget());
                    }
                    ReleaseEvent(event);
                    true
                }
                TIMED_OUT | QUIT => true,
                _ => false,
            }
        }
    })
}

/// Lets this thread answer what macOS asks of it for a moment, such as for a
/// text that was promised to the clipboard. Returns early after an answer.
pub fn turn(patience: Duration) {
    let start = Instant::now();
    let result = autoreleasepool(|_| {
        // SAFETY: the name of the mode is set by the system and never changes.
        let mode = unsafe { kCFRunLoopDefaultMode };
        CFRunLoop::run_in_mode(mode, patience.as_secs_f64(), true)
    });
    if result != CFRunLoopRunResult::HandledSource {
        // With nothing to listen to, the call comes back at once.
        thread::sleep(patience.saturating_sub(start.elapsed()));
    }
}

/// Ends the wait of the event loop when a descriptor can be read.
struct Watch {
    descriptor: CFRetained<CFFileDescriptor>,
    source: CFRetained<CFRunLoopSource>,
}

impl Watch {
    fn new(fd: RawFd) -> Option<Self> {
        let context = CFFileDescriptorContext {
            version: 0,
            info: null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        // SAFETY: `can_be_read` needs nothing from the context, which macOS
        // copies. The descriptor stays open when the watch ends.
        let descriptor =
            unsafe { CFFileDescriptor::new(None, fd, false, Some(can_be_read), &context) }?;
        let source = CFFileDescriptor::new_run_loop_source(None, Some(&descriptor), 0)?;
        // SAFETY: as in `turn`.
        CFRunLoop::main()?.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
        Some(Self { descriptor, source })
    }

    /// macOS tells once. After that it has to be asked again.
    fn arm(&self) {
        self.descriptor.enable_call_backs(kCFFileDescriptorReadCallBack);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(main) = CFRunLoop::main() {
            // SAFETY: as in `turn`.
            main.remove_source(Some(&self.source), unsafe { kCFRunLoopDefaultMode });
        }
        self.descriptor.invalidate();
    }
}

unsafe extern "C-unwind" fn can_be_read(
    _descriptor: *mut CFFileDescriptor,
    _what: CFOptionFlags,
    _info: *mut c_void,
) {
    // SAFETY: both calls may come from any thread. This makes
    // `ReceiveNextEvent` return.
    unsafe { QuitEventLoop(GetMainEventLoop()) };
}
