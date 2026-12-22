//! Presses the paste shortcut through the desktop portal.
//!
//! The XDG RemoteDesktop portal is the way to press keys that KDE offers to
//! normal apps. The user allows it once. The portal then hands out a token that
//! gets the next session without asking, and each token works only once.

use std::collections::HashMap;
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
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_plasma::keystate::client::org_kde_kwin_keystate::{self, OrgKdeKwinKeystate};

use crate::timing;

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.RemoteDesktop";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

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
pub struct Keyboard {
    bus: Channel,
    session: Path<'static>,
}

impl Keyboard {
    /// Asks the portal for the keyboard. The first time, this waits until the
    /// user has answered the desktop's question.
    pub fn open() -> Result<Self, String> {
        let bus = Channel::get_private(BusType::Session).map_err(|error| error.to_string())?;
        register(&bus);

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
            eprintln!("micfloat-native: could not save the paste permission: {error}");
        }
        if prop_cast::<u32>(&started, "devices").is_none_or(|devices| devices & KEYBOARD == 0) {
            return Err("the keyboard was not allowed".into());
        }
        Ok(Self { bus, session })
    }

    /// Presses the paste shortcut. Whatever happens, no key stays pressed.
    pub fn paste(&self) -> Result<(), String> {
        let _busy = busy();
        let mut result = Ok(());
        let mut pressed = Vec::new();
        for key in PASTE_KEYS {
            // Even a failed call may have pressed the key.
            pressed.push(key);
            result = self.key(key, true);
            if result.is_err() {
                break;
            }
        }
        for key in pressed.into_iter().rev() {
            result = result.and(self.key(key, false).or_else(|_| self.key(key, false)));
        }
        result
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

/// Tells the portal which app this is. Otherwise it guesses from how the program
/// was launched, and a permission given to one way of launching it does not
/// count for the others.
///
/// This has to come before all other portal calls. It fails where the portal is
/// too old or the app's desktop file is not installed, which leaves the guess.
fn register(bus: &Channel) {
    let registered = Message::new_method_call(SERVICE, OBJECT, REGISTRY, "Register")
        .map(|call| call.append2(super::APP_ID, PropMap::new()))
        .and_then(|call| {
            bus.send_with_reply_and_block(call, CALL_TIMEOUT)
                .map_err(|error| error.to_string())
        });
    match registered {
        Ok(_) => timing::mark("app registered"),
        Err(error) => timing::mark(&format!("app not registered: {error}")),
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
    let failed = |reason: String| format!("the desktop portal refused {method}: {reason}");
    // The signal is addressed to this connection, so it needs no match rule.
    let call = arguments(portal_call(method)?, HashMap::new());
    let reply = bus
        .send_with_reply_and_block(call, CALL_TIMEOUT)
        .map_err(|error| failed(error.to_string()))?;
    let handle: Path = reply.read1().map_err(|error| failed(error.to_string()))?;
    while bus.is_connected() {
        let message = bus
            .blocking_pop_message(Duration::from_secs(60))
            .map_err(|error| failed(error.to_string()))?;
        let Some(message) = message else { continue };
        if message.member().as_deref() != Some("Response") || message.path() != Some(handle.clone())
        {
            continue;
        }
        return match message.read2::<u32, PropMap>() {
            Ok((0, results)) => Ok(results),
            Ok((1, _)) => Err(failed("not allowed by the user".into())),
            Ok((code, _)) => Err(failed(format!("code {code}"))),
            Err(error) => Err(failed(error.to_string())),
        };
    }
    Err(failed("the connection was closed".into()))
}

fn token_file() -> Option<PathBuf> {
    Some(super::state_dir()?.join("micfloat/paste-permission"))
}

fn load_token() -> Option<String> {
    fs::read_to_string(token_file()?).ok()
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
/// Only KDE tells apps about this. Elsewhere it returns true at once.
pub fn modifiers_released(limit: Duration) -> bool {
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
