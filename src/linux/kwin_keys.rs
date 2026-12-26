//! Presses the paste keys through KWin, the window manager of KDE Plasma.
//!
//! With the desktop portal, KDE shows the message "Remote Control Started" at
//! every dictation, and has no switch for one app. KWin takes keys from a
//! program directly as well, and shows nothing.
//!
//! KWin asks nobody whether the program may do that, so `keyboard` comes here
//! only after the user has allowed it in the portal's question. KDE calls this
//! protocol a detail of its own that may change: whatever is missing here
//! leaves the work to the portal.

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::{
    self, OrgKdeKwinFakeInput,
};

use std::cell::RefCell;

/// The first version that has keys of the keyboard.
const WITH_KEYS: u32 = 4;
const NEWEST: u32 = 5;

/// KWin's ear for keys. KWin lets go of a key that is still down when the
/// connection ends.
pub struct Keys {
    queue: RefCell<EventQueue<Nothing>>,
    input: OrgKdeKwinFakeInput,
}

impl Keys {
    /// None where the desktop is not KWin, or does not let this program in.
    pub fn open() -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let (globals, mut queue) = registry_queue_init::<Nothing>(&connection).ok()?;
        let input: OrgKdeKwinFakeInput = globals
            .bind(&queue.handle(), WITH_KEYS..=NEWEST, ())
            .ok()?;
        input.authenticate("MicFloat".into(), "Pastes the text that you speak".into());
        queue.roundtrip(&mut Nothing).ok()?;
        Some(Self {
            queue: RefCell::new(queue),
            input,
        })
    }

    /// Presses or releases a key, given as its evdev code. KWin has done it
    /// when this returns.
    pub fn key(&self, code: i32, pressed: bool) -> Result<(), String> {
        self.input.keyboard_key(code as u32, u32::from(pressed));
        self.queue
            .borrow_mut()
            .roundtrip(&mut Nothing)
            .map(drop)
            .map_err(|error| format!("could not press a key: {error}"))
    }
}

/// KWin tells nothing back.
struct Nothing;

impl Dispatch<OrgKdeKwinFakeInput, ()> for Nothing {
    fn event(
        _: &mut Self,
        _: &OrgKdeKwinFakeInput,
        _: org_kde_kwin_fake_input::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
