//! The key that works in every window, through the desktop portal.
//!
//! The XDG GlobalShortcuts portal is the way to get such a key that Wayland
//! desktops offer to normal apps. The app names what the key is for and the
//! key it would like, and the desktop asks the user once. After that the
//! desktop owns the key: it remembers it for the app and lets the user
//! change it, and tells the app when it goes down and up.

use std::os::fd::RawFd;
use std::time::Duration;

use dbus::arg::{PropMap, RefArg, Variant, prop_cast};
use dbus::channel::{BusType, Channel};
use dbus::{Message, Path};

use super::portal::{self, Answer, CALL_TIMEOUT, OBJECT, SERVICE};

const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const SESSION: &str = "org.freedesktop.portal.Session";
const BUS: &str = "org.freedesktop.DBus";

/// The desktop remembers the key under this name.
const ID: &str = "dictate";
const DESCRIPTION: &str = "Dictate";
/// Meta+M, as the XDG shortcuts specification writes it.
const PREFERRED_KEY: &str = "LOGO+m";

/// The signals to ask the bus for: those of the session, in case the portal
/// sends them to everyone, and the start of a portal or of a desktop's part
/// of it.
const WANTED: [&str; 4] = [
    "type='signal',interface='org.freedesktop.portal.GlobalShortcuts'",
    "type='signal',interface='org.freedesktop.portal.Session',member='Closed'",
    "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',\
     arg0='org.freedesktop.portal.Desktop'",
    "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',\
     arg0namespace='org.freedesktop.impl.portal.desktop'",
];

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// This desktop has no such portal, and waiting will not change that.
    Unsupported(String),
    /// Trying again later can help.
    Failed(String),
}

/// What the desktop told.
#[derive(Debug, PartialEq)]
pub enum News {
    Down,
    Up,
    /// The user gave the shortcut another key. Empty if it has none now.
    Key(String),
    /// The session is gone, or will not hear of the key any more: bind again.
    Lost,
}

/// The connection to the bus is gone, which happens when the user logs out.
#[derive(Debug)]
pub struct Closed;

pub struct Shortcuts {
    bus: Channel,
    version: u32,
    session: Option<Path<'static>>,
    /// Counts the sessions, to give each a name of its own.
    sessions: u32,
}

impl Shortcuts {
    /// Connects to the bus and makes sure that the desktop has the portal.
    pub fn connect() -> Result<Self, Problem> {
        let mut bus = Channel::get_private(BusType::Session)
            .map_err(|error| Problem::Failed(error.to_string()))?;
        bus.set_watch_enabled(true);
        for rule in WANTED {
            let call = Message::new_method_call(BUS, "/org/freedesktop/DBus", BUS, "AddMatch")
                .map_err(Problem::Failed)?
                .append1(rule);
            bus.send_with_reply_and_block(call, CALL_TIMEOUT)
                .map_err(|error| Problem::Failed(error.to_string()))?;
        }
        let version = version(&bus)?;
        Ok(Self {
            bus,
            version,
            session: None,
            sessions: 0,
        })
    }

    /// Asks the desktop for the key. The first time, the desktop asks the
    /// user, and this waits for the answer: `asking` is called when that
    /// happens. Returns the key as the desktop writes it, such as "Meta+M".
    /// It is empty if the shortcut has no key, and there is none at all if
    /// the user said no.
    pub fn bind(&mut self, asking: impl FnOnce()) -> Result<Option<String>, Problem> {
        self.close();
        // The portal may have started again, so the version is asked again.
        self.version = version(&self.bus)?;
        // A portal that knows this connection already refuses, and that is fine.
        portal::register(&self.bus);

        self.sessions += 1;
        let name = format!("micfloat_shortcut_{}", self.sessions);
        let created = self.request(
            "CreateSession",
            || {},
            |call, mut options| {
                options.insert("handle_token".into(), text(&format!("{name}_create")));
                options.insert("session_handle_token".into(), text(&name));
                call.append1(options)
            },
        )?;
        let Answer::Results(created) = created else {
            return Err(Problem::Failed("the desktop gave no session".into()));
        };
        let session = prop_cast::<String>(&created, "session_handle")
            .and_then(|path| Path::new(path.clone()).ok())
            .ok_or_else(|| Problem::Failed("the desktop portal returned no session".into()))?;
        self.session = Some(session.clone());

        let mut shortcut = PropMap::new();
        shortcut.insert("description".into(), text(DESCRIPTION));
        shortcut.insert("preferred_trigger".into(), text(PREFERRED_KEY));
        let bound = self.request("BindShortcuts", asking, |call, mut options| {
            options.insert("handle_token".into(), text(&format!("{name}_bind")));
            // No window of ours is the parent of the desktop's question.
            call.append2(&session, vec![(ID, shortcut)])
                .append2("", options)
        })?;
        match bound {
            Answer::Results(results) => Ok(Some(key_in(&results).unwrap_or_default())),
            Answer::Declined => Ok(None),
        }
    }

    /// Opens the desktop's own window for changing the key.
    pub fn configure(&self) -> Result<(), String> {
        let Some(session) = &self.session else {
            return Err("there is no session".into());
        };
        if self.version < 2 {
            return Err("the desktop portal is too old to show the key's settings".into());
        }
        let call = Message::new_method_call(SERVICE, OBJECT, INTERFACE, "ConfigureShortcuts")?
            .append3(session, "", PropMap::new());
        self.bus
            .send_with_reply_and_block(call, CALL_TIMEOUT)
            .map(drop)
            .map_err(|error| error.to_string())
    }

    /// Becomes readable when there may be news.
    pub fn descriptor(&self) -> RawFd {
        self.bus.watch().fd
    }

    /// The next thing that the desktop told, if there is one already. Never
    /// waits.
    pub fn news(&mut self) -> Result<Option<News>, Closed> {
        let mut read = false;
        loop {
            if let Some(message) = self.bus.pop_message() {
                if is_disconnected(&message) {
                    return Err(Closed);
                }
                if let Some(news) = self.understand(&message) {
                    return Ok(Some(news));
                }
            } else if read {
                return if self.bus.is_connected() {
                    Ok(None)
                } else {
                    Err(Closed)
                };
            } else {
                self.bus
                    .read_write(Some(Duration::ZERO))
                    .map_err(|()| Closed)?;
                read = true;
            }
        }
    }

    fn understand(&mut self, message: &Message) -> Option<News> {
        let news = understand(message, self.session.as_ref());
        if news == Some(News::Lost) {
            // What is left of the session belongs to a portal that is gone.
            self.session = None;
        }
        news
    }

    fn request(
        &self,
        method: &str,
        slow: impl FnOnce(),
        arguments: impl FnOnce(Message, PropMap) -> Message,
    ) -> Result<Answer, Problem> {
        portal::request(&self.bus, INTERFACE, method, arguments, slow).map_err(Problem::Failed)
    }

    /// Ends the session, if there is one. The desktop keeps the key.
    fn close(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        if let Ok(call) = Message::new_method_call(SERVICE, session, SESSION, "Close") {
            let _ = self.bus.send_with_reply_and_block(call, CALL_TIMEOUT);
        }
    }
}

/// What a message from the bus tells about the key of this session.
fn understand(message: &Message, session: Option<&Path>) -> Option<News> {
    if portal::portal_replaced(message) {
        return Some(News::Lost);
    }
    let session = session?;
    let interface = message.interface()?;
    let member = message.member()?;
    match (&*interface, &*member) {
        (SESSION, "Closed") if message.path().as_ref() == Some(session) => Some(News::Lost),
        (INTERFACE, "Activated" | "Deactivated") => {
            let (of, id) = message.read2::<Path, &str>().ok()?;
            if of != *session || id != ID {
                return None;
            }
            Some(if &*member == "Activated" {
                News::Down
            } else {
                News::Up
            })
        }
        (INTERFACE, "ShortcutsChanged") => {
            let (of, shortcuts) = message.read2::<Path, Vec<(String, PropMap)>>().ok()?;
            if of != *session {
                return None;
            }
            let (_, facts) = shortcuts.iter().find(|(id, _)| id == ID)?;
            let key = prop_cast::<String>(facts, "trigger_description");
            Some(News::Key(key.cloned().unwrap_or_default()))
        }
        _ => None,
    }
}

/// The version of the portal, which tells that it is there at all.
fn version(bus: &Channel) -> Result<u32, Problem> {
    let call = Message::new_method_call(SERVICE, OBJECT, "org.freedesktop.DBus.Properties", "Get")
        .map_err(Problem::Failed)?
        .append2(INTERFACE, "version");
    let reply = bus
        .send_with_reply_and_block(call, CALL_TIMEOUT)
        .map_err(|error| {
            let words = error.to_string();
            if means_unsupported(error.name().unwrap_or_default()) {
                Problem::Unsupported(words)
            } else {
                Problem::Failed(words)
            }
        })?;
    let version: Variant<u32> = reply
        .read1()
        .map_err(|error| Problem::Failed(error.to_string()))?;
    Ok(version.0)
}

/// Whether this error of the bus says that the portal, or this part of it,
/// does not exist here. Other errors, such as no answer in time, can be gone
/// a moment later.
fn means_unsupported(error: &str) -> bool {
    const NAMES: [&str; 6] = [
        "ServiceUnknown",
        "UnknownInterface",
        "UnknownProperty",
        "UnknownMethod",
        "UnknownObject",
        "InvalidArgs",
    ];
    error
        .strip_prefix("org.freedesktop.DBus.Error.")
        .is_some_and(|name| NAMES.contains(&name))
}

/// The bus says this, to this connection only, when it is gone.
fn is_disconnected(message: &Message) -> bool {
    message.interface().as_deref() == Some("org.freedesktop.DBus.Local")
        && message.member().as_deref() == Some("Disconnected")
}

fn text(value: &str) -> Variant<Box<dyn RefArg>> {
    Variant(Box::new(value.to_owned()))
}

/// The key of our shortcut in the results of `BindShortcuts`, which hold a
/// list of shortcuts, each an id and its facts.
fn key_in(results: &PropMap) -> Option<String> {
    let shortcuts = results.get("shortcuts")?.0.as_iter()?;
    for shortcut in shortcuts {
        let mut parts = shortcut.as_iter()?;
        if parts.next()?.as_str() != Some(ID) {
            continue;
        }
        // The facts come as a name, its value, the next name, and so on.
        let mut facts = parts.next()?.as_iter()?;
        while let (Some(name), Some(value)) = (facts.next(), facts.next()) {
            if name.as_str() == Some("trigger_description") {
                return value.as_str().map(str::to_owned);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(id: &str, key: &str) -> (String, PropMap) {
        let mut facts = PropMap::new();
        facts.insert("description".into(), text("Dictate"));
        facts.insert("trigger_description".into(), text(key));
        (id.to_owned(), facts)
    }

    fn signal(interface: &str, member: &str) -> Message {
        Message::new_signal("/org/freedesktop/portal/desktop", interface, member).unwrap()
    }

    /// The results of a request, after their trip over the bus.
    fn results(shortcuts: Vec<(String, PropMap)>) -> PropMap {
        let mut results = PropMap::new();
        results.insert(
            "shortcuts".into(),
            Variant(Box::new(shortcuts) as Box<dyn RefArg>),
        );
        let message = signal("org.freedesktop.portal.Request", "Response").append2(0u32, results);
        message.read2::<u32, PropMap>().unwrap().1
    }

    #[test]
    fn the_key_is_read_from_the_results_of_binding() {
        let both = vec![shortcut("other", "Ctrl+O"), shortcut(ID, "Meta+M")];
        assert_eq!(key_in(&results(both)).as_deref(), Some("Meta+M"));
        assert_eq!(
            key_in(&results(vec![shortcut(ID, "")])).as_deref(),
            Some("")
        );
        assert_eq!(key_in(&results(vec![shortcut("other", "Ctrl+O")])), None);
        assert_eq!(key_in(&results(Vec::new())), None);
        assert_eq!(key_in(&PropMap::new()), None);
    }

    const OURS: &str = "/org/freedesktop/portal/desktop/session/1_42/micfloat_shortcut_1";
    const OTHER: &str = "/org/freedesktop/portal/desktop/session/1_43/other";

    fn path(path: &str) -> Path<'static> {
        Path::new(path).unwrap()
    }

    fn told(message: &Message) -> Option<News> {
        understand(message, Some(&path(OURS)))
    }

    fn key_signal(member: &str, session: &str, id: &str) -> Message {
        signal(INTERFACE, member)
            .append3(path(session), id, 7u64)
            .append1(PropMap::new())
    }

    #[test]
    fn the_key_of_this_session_goes_down_and_up() {
        assert_eq!(told(&key_signal("Activated", OURS, ID)), Some(News::Down));
        assert_eq!(told(&key_signal("Deactivated", OURS, ID)), Some(News::Up));
        assert_eq!(told(&key_signal("Activated", OTHER, ID)), None);
        assert_eq!(told(&key_signal("Activated", OURS, "other")), None);
        // Before there is a session, nothing is ours.
        assert_eq!(understand(&key_signal("Activated", OURS, ID), None), None);
        // The same name on another interface.
        let message = signal("org.example.Other", "Activated").append2(path(OURS), ID);
        assert_eq!(told(&message), None);
    }

    #[test]
    fn a_new_key_is_told() {
        let changed = |session, shortcuts: Vec<(String, PropMap)>| {
            signal(INTERFACE, "ShortcutsChanged").append2(path(session), shortcuts)
        };
        let new = changed(
            OURS,
            vec![shortcut("other", "Ctrl+O"), shortcut(ID, "Meta+D")],
        );
        assert_eq!(told(&new), Some(News::Key("Meta+D".into())));
        let none = changed(OURS, vec![shortcut(ID, "")]);
        assert_eq!(told(&none), Some(News::Key(String::new())));
        assert_eq!(told(&changed(OTHER, vec![shortcut(ID, "Meta+D")])), None);
        assert_eq!(
            told(&changed(OURS, vec![shortcut("other", "Ctrl+O")])),
            None
        );
    }

    #[test]
    fn a_closed_session_and_a_new_portal_mean_binding_again() {
        let closed = |session: &str| {
            Message::new_signal(session.to_owned(), SESSION, "Closed")
                .unwrap()
                .append1(PropMap::new())
        };
        assert_eq!(told(&closed(OURS)), Some(News::Lost));
        assert_eq!(told(&closed(OTHER)), None);

        let owner = |name: &str, old: &str, new: &str| {
            signal(BUS, "NameOwnerChanged").append3(name, old, new)
        };
        let kde = "org.freedesktop.impl.portal.desktop.kde";
        assert_eq!(told(&owner(SERVICE, ":1.5", ":1.9")), Some(News::Lost));
        assert_eq!(told(&owner(kde, "", ":1.9")), Some(News::Lost));
        assert_eq!(
            understand(&owner(SERVICE, "", ":1.9"), None),
            Some(News::Lost)
        );
        // It went away. There is nothing to bind to until it is back.
        assert_eq!(told(&owner(SERVICE, ":1.5", "")), None);
        assert_eq!(told(&owner("org.example.Other", "", ":1.9")), None);
    }

    #[test]
    fn only_a_missing_portal_means_unsupported() {
        for name in [
            "ServiceUnknown",
            "UnknownInterface",
            "UnknownMethod",
            "InvalidArgs",
        ] {
            assert!(means_unsupported(&format!(
                "org.freedesktop.DBus.Error.{name}"
            )));
        }
        for name in [
            "NoReply",
            "TimedOut",
            "Spawn.ChildExited",
            "Disconnected",
            "Failed",
        ] {
            assert!(!means_unsupported(&format!(
                "org.freedesktop.DBus.Error.{name}"
            )));
        }
        assert!(!means_unsupported(""));
    }
}
