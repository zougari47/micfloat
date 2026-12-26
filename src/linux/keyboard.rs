//! Presses the paste shortcut through the desktop portal.
//!
//! The XDG RemoteDesktop portal is the way to press keys that Wayland desktops
//! offer to normal apps. The user allows it once. The portal then hands out a
//! token that gets the next session without asking, and each token works only
//! once.
//!
//! On KDE the portal is only there to ask that question. Once the user has
//! allowed it, `kwin_keys` presses the keys, without the message that KDE
//! shows at every session of the portal.
//!
//! An X11 session has no need for it: there `x11::keys` presses the keys.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use dbus::arg::{PropMap, RefArg, Variant, prop_cast};
use dbus::channel::{BusType, Channel};
use dbus::{Message, Path};

use super::portal::{self, Answer, CALL_TIMEOUT, OBJECT, SERVICE};
use super::desktop::Desktop;
use super::{desktop, kwin_keys, x11};
use crate::timing;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_plasma::keystate::client::org_kde_kwin_keystate::{self, OrgKdeKwinKeystate};

const INTERFACE: &str = "org.freedesktop.portal.RemoteDesktop";

const KEYBOARD: u32 = 1;
const UNTIL_REVOKED: u32 = 2;

/// Shift+Insert, as evdev codes. It pastes in GTK, Qt and browser windows as
/// well as in terminals, where Ctrl+V does something else, and unlike V these
/// keys are in the same place in every keyboard layout.
const PASTE_KEYS: [i32; 2] = [42, 110];

/// Held while ending the process would do harm: a key would stay pressed, or
/// the used up token would not have been replaced yet.
static BUSY: Mutex<()> = Mutex::new(());

fn busy() -> MutexGuard<'static, ()> {
    BUSY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Call before ending the process early. Waits a moment for work that should
/// not be interrupted, and keeps new work from starting.
pub fn settle() {
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if let Ok(guard) = BUSY.try_lock() {
            std::mem::forget(guard);
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Permission to press keys. It ends when this is dropped.
pub enum Keyboard {
    Portal(Portal),
    KWin(kwin_keys::Keys),
    X11(x11::keys::Keys),
}

impl Keyboard {
    /// Asks for the keyboard. With a portal, the first time, this waits
    /// until the user has answered the desktop's question.
    pub fn open() -> Result<Self, String> {
        let desktop = desktop::current()?;
        if desktop.keys_through_x11() {
            return x11::keys::Keys::open().map(Self::X11);
        }
        // Without a remembered permission the portal asks the user first.
        if desktop == Desktop::LayerShell
            && is_allowed(load_token().as_deref())
            && let Some(keys) = kwin_keys::Keys::open()
        {
            timing::mark("keys go through KWin");
            return Ok(Self::KWin(keys));
        }
        Portal::open().map(Self::Portal)
    }

    /// Presses the paste shortcut. Whatever happens, no key stays pressed.
    pub fn paste(&self) -> Result<(), String> {
        match self {
            Self::Portal(portal) => {
                let _busy = busy();
                press_paste_keys(|key, pressed| portal.key(key, pressed))
            }
            Self::KWin(keys) => {
                let _busy = busy();
                press_paste_keys(|key, pressed| keys.key(key, pressed))
            }
            Self::X11(keys) => {
                let _busy = busy();
                keys.paste()
            }
        }
    }
}

/// Presses the paste keys and lets go of them again, in the other order.
fn press_paste_keys(key: impl Fn(i32, bool) -> Result<(), String>) -> Result<(), String> {
    let mut result = Ok(());
    let mut pressed = Vec::new();
    for code in PASTE_KEYS {
        // Even a failed call may have pressed the key.
        pressed.push(code);
        result = key(code, true);
        if result.is_err() {
            break;
        }
    }
    for code in pressed.into_iter().rev() {
        result = result.and(key(code, false).or_else(|_| key(code, false)));
    }
    result
}

/// The keyboard that the portal gave.
pub struct Portal {
    bus: Channel,
    session: Path<'static>,
}

impl Portal {
    fn open() -> Result<Self, String> {
        let bus = Channel::get_private(BusType::Session).map_err(|error| error.to_string())?;
        portal::register(&bus);

        let created = request(&bus, "CreateSession", |call, mut options| {
            options.insert("session_handle_token".into(), text("micfloat"));
            call.append1(options)
        })?;
        let session = prop_cast::<String>(&created, "session_handle")
            .and_then(|path| Path::new(path.clone()).ok())
            .ok_or("the desktop portal returned no session")?;

        let _busy = busy();
        let token = load_token();
        request(&bus, "SelectDevices", |call, mut options| {
            options.insert("types".into(), Variant(Box::new(KEYBOARD)));
            options.insert("persist_mode".into(), Variant(Box::new(UNTIL_REVOKED)));
            if let Some(token) = &token {
                options.insert("restore_token".into(), text(token));
            }
            call.append2(&session, options)
        })?;
        let started = request(&bus, "Start", |call, options| {
            call.append3(&session, "", options)
        })?;
        if let Err(error) = save_token(prop_cast::<String>(&started, "restore_token")) {
            eprintln!("micfloat: could not save the paste permission: {error}");
        }
        if prop_cast::<u32>(&started, "devices").is_none_or(|devices| devices & KEYBOARD == 0) {
            return Err("the keyboard was not allowed".into());
        }
        Ok(Self { bus, session })
    }

    fn key(&self, code: i32, pressed: bool) -> Result<(), String> {
        let call = portal_call("NotifyKeyboardKeycode")?
            .append3(&self.session, PropMap::new(), code)
            .append1(u32::from(pressed));
        self.bus
            .send_with_reply_and_block(call, CALL_TIMEOUT)
            .map(drop)
            .map_err(|error| format!("could not press a key: {error}"))
    }
}

fn portal_call(method: &str) -> Result<Message, String> {
    Message::new_method_call(SERVICE, OBJECT, INTERFACE, method)
}

fn text(value: &str) -> Variant<Box<dyn RefArg>> {
    Variant(Box::new(value.to_owned()))
}

/// Calls a portal method that answers later, with a signal, and waits for that.
fn request(
    bus: &Channel,
    method: &str,
    arguments: impl FnOnce(Message, PropMap) -> Message,
) -> Result<PropMap, String> {
    match portal::request(bus, INTERFACE, method, arguments, || {})? {
        Answer::Results(results) => Ok(results),
        Answer::Declined => Err(format!(
            "the desktop portal refused {method}: not allowed by the user"
        )),
    }
}

fn token_file() -> Option<PathBuf> {
    Some(super::state_dir()?.join("micfloat/paste-permission"))
}

fn load_token() -> Option<String> {
    fs::read_to_string(token_file()?).ok()
}

/// Whether the user has allowed the pasting, and wanted that remembered. The
/// portal gave the token then.
fn is_allowed(token: Option<&str>) -> bool {
    token.is_some_and(|token| !token.trim().is_empty())
}

/// None means that the user did not want the permission to be remembered.
fn save_token(token: Option<&String>) -> io::Result<()> {
    let path = token_file().ok_or_else(|| io::Error::other("HOME is not set"))?;
    let Some(token) = token else {
        return match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Never leave half a token behind.
    let new = path.with_extension("new");
    let _ = fs::remove_file(&new);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?
        .write_all(token.as_bytes())?;
    fs::rename(&new, &path)
}

/// Waits until the user holds no modifier key, which would turn the paste into
/// another shortcut. False if one is still held after `limit`.
///
/// Only KDE and X11 tell apps about this. Elsewhere it returns true at once.
pub fn modifiers_released(limit: Duration) -> bool {
    if desktop::current().is_ok_and(|desktop| desktop.keys_through_x11()) {
        return x11::keys::modifiers_released(limit);
    }
    let Ok(connection) = Connection::connect_to_env() else {
        return true;
    };
    let Ok((globals, mut queue)) = registry_queue_init::<Modifiers>(&connection) else {
        return true;
    };
    let Ok(keystate) = globals.bind::<OrgKdeKwinKeystate, _, _>(&queue.handle(), 5..=5, ()) else {
        return true;
    };
    let deadline = Instant::now() + limit;
    loop {
        let mut modifiers = Modifiers { held: false };
        keystate.fetchStates();
        if queue.roundtrip(&mut modifiers).is_err() || !modifiers.held {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(15));
    }
}

struct Modifiers {
    held: bool,
}

impl Dispatch<OrgKdeKwinKeystate, ()> for Modifiers {
    fn event(
        modifiers: &mut Self,
        _: &OrgKdeKwinKeystate,
        event: org_kde_kwin_keystate::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Alt, Control, Shift, Meta and AltGr.
        const KEYS: std::ops::RangeInclusive<u32> = 3..=7;
        // Latched is what a tapped modifier is with sticky keys.
        const LATCHED: u32 = 1;
        const PRESSED: u32 = 3;
        if let org_kde_kwin_keystate::Event::StateChanged { key, state } = event {
            modifiers.held |= KEYS.contains(&key) && matches!(state, LATCHED | PRESSED);
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Modifiers {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// What was pressed (true) and released, with a keyboard that fails at
    /// the calls whose numbers are in `failing`.
    fn press(failing: &[usize]) -> (Vec<(i32, bool)>, Result<(), String>) {
        let calls = RefCell::new(Vec::new());
        let result = press_paste_keys(|code, pressed| {
            let mut calls = calls.borrow_mut();
            calls.push((code, pressed));
            if failing.contains(&calls.len()) {
                return Err("no".into());
            }
            Ok(())
        });
        (calls.into_inner(), result)
    }

    #[test]
    fn shift_is_down_while_insert_is_pressed() {
        let (calls, result) = press(&[]);
        assert_eq!(calls, [(42, true), (110, true), (110, false), (42, false)]);
        assert!(result.is_ok());
    }

    #[test]
    fn no_key_stays_down_after_a_failure() {
        let (calls, result) = press(&[2]);
        assert_eq!(calls, [(42, true), (110, true), (110, false), (42, false)]);
        assert!(result.is_err());

        let (calls, result) = press(&[1]);
        assert_eq!(calls, [(42, true), (42, false)]);
        assert!(result.is_err());

        // A release that fails is tried once more.
        let (calls, result) = press(&[3]);
        assert_eq!(calls, [(42, true), (110, true), (110, false), (110, false), (42, false)]);
        assert!(result.is_ok());
    }

    #[test]
    fn only_a_remembered_permission_goes_past_the_portal() {
        assert!(!is_allowed(None));
        assert!(!is_allowed(Some("")));
        assert!(!is_allowed(Some("\n")));
        assert!(is_allowed(Some("a-token")));
    }
}
