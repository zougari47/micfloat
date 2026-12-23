//! What every use of the XDG desktop portal needs: telling it which app this
//! is, and waiting for its answers.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use dbus::arg::PropMap;
use dbus::channel::Channel;
use dbus::{Message, Path};

use crate::timing;

pub const SERVICE: &str = "org.freedesktop.portal.Desktop";
pub const OBJECT: &str = "/org/freedesktop/portal/desktop";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// An answer that takes longer than this waits for the user.
const SOON: Duration = Duration::from_millis(400);

/// Tells the portal which app this is. Otherwise it guesses from how the program
/// was launched, and a permission given to one way of launching it does not
/// count for the others.
///
/// This has to come before all other portal calls. It fails where the portal is
/// too old or the app's desktop file is not installed, which leaves the guess.
pub fn register(bus: &Channel) {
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

/// How the portal answered a request.
pub enum Answer {
    Results(PropMap),
    /// The user said no.
    Declined,
}

/// Calls a portal method that answers later, with a signal, and waits for
/// that, however long the user takes. `slow` is called once if the answer
/// does not come soon, which means that the desktop is asking the user.
pub fn request(
    bus: &Channel,
    interface: &str,
    method: &str,
    arguments: impl FnOnce(Message, PropMap) -> Message,
    slow: impl FnOnce(),
) -> Result<Answer, String> {
    let failed = |reason: String| format!("the desktop portal refused {method}: {reason}");
    // The signal is addressed to this connection, so it needs no match rule.
    let call = arguments(
        Message::new_method_call(SERVICE, OBJECT, interface, method)?,
        HashMap::new(),
    );
    let reply = bus
        .send_with_reply_and_block(call, CALL_TIMEOUT)
        .map_err(|error| failed(error.to_string()))?;
    let handle: Path = reply.read1().map_err(|error| failed(error.to_string()))?;
    let soon = Instant::now() + SOON;
    let mut slow = Some(slow);
    while bus.is_connected() {
        let left = soon.saturating_duration_since(Instant::now());
        let patience = match &slow {
            Some(_) if !left.is_zero() => left,
            _ => Duration::from_secs(60),
        };
        let message = bus
            .blocking_pop_message(patience)
            .map_err(|error| failed(error.to_string()))?;
        if Instant::now() >= soon
            && let Some(slow) = slow.take()
        {
            slow();
        }
        let Some(message) = message else { continue };
        // Seen only by a caller that asked the bus for these signals.
        if portal_replaced(&message) {
            return Err(failed("the desktop portal started again".into()));
        }
        if message.member().as_deref() != Some("Response") || message.path() != Some(handle.clone())
        {
            continue;
        }
        return match message.read2::<u32, PropMap>() {
            Ok((0, results)) => Ok(Answer::Results(results)),
            Ok((1, _)) => Ok(Answer::Declined),
            Ok((code, _)) => Err(failed(format!("code {code}"))),
            Err(error) => Err(failed(error.to_string())),
        };
    }
    Err(failed("the connection was closed".into()))
}

/// Whether the bus tells that the portal, or the part of the desktop that
/// does its work, has just started.
pub fn portal_replaced(message: &Message) -> bool {
    if message.member().as_deref() != Some("NameOwnerChanged") {
        return false;
    }
    let (Some(name), _, Some(new)) = message.get3::<&str, &str, &str>() else {
        return false;
    };
    !new.is_empty() && (name == SERVICE || name.starts_with(BACKENDS))
}

/// The names of the programs that do the portal's work begin with this.
pub const BACKENDS: &str = "org.freedesktop.impl.portal.desktop";
