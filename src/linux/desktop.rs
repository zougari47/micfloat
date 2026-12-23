//! Which kind of desktop the program runs on. This is found out once, here,
//! and decides who shows the pill, who owns the clipboard, who presses the
//! paste keys and who gives the key that works in every window. Nothing
//! else in the program looks at the session.

use std::sync::OnceLock;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

use crate::timing;

/// For tests: `layer-shell`, `xwayland` or `x11` in this variable takes
/// the place of looking at the session.
const OVERRIDE: &str = "MICFLOAT_DESKTOP";
/// The part of Wayland that lets a program put a surface at an edge of the
/// screen, above the windows, without taking the keyboard.
const LAYER_SHELL: &str = "zwlr_layer_shell_v1";

/// Whether this program is built with windows for an X11 session. Its
/// normal windows come from iced, and iced's part for X11 is not built in
/// yet: it needs three small crates. Set this to true together with the
/// feature `x11` of iced in `Cargo.toml`.
const WINDOWS_ON_X11: bool = false;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Desktop {
    /// Wayland with layer-shell: KDE Plasma, Hyprland, Sway and the like.
    /// The pill is a layer-shell surface, the clipboard and the keys go
    /// through Wayland and the desktop portals.
    LayerShell,
    /// Wayland without layer-shell, where X11 programs run through
    /// XWayland: GNOME. The pill is an X11 window and the clipboard an X11
    /// selection, which the desktop passes on to its Wayland programs. The
    /// keys still go through the portals.
    XWayland,
    /// An X11 session. Everything goes through X11.
    X11,
}

impl Desktop {
    /// Whether the pill is an X11 window, and the clipboard X11 selections.
    pub fn shows_through_x11(self) -> bool {
        self != Self::LayerShell
    }

    /// Whether keys are pressed, and the key that works in every window is
    /// heard, through X11 and not through the desktop portals.
    pub fn keys_through_x11(self) -> bool {
        self == Self::X11
    }
}

/// The desktop of this process. An error says why there is none to work
/// with. A desktop that was found stays the answer; after an error the
/// next call looks again, for a desktop that was only not ready yet.
pub fn current() -> Result<Desktop, String> {
    static CURRENT: OnceLock<Desktop> = OnceLock::new();
    if let Some(desktop) = CURRENT.get() {
        return Ok(*desktop);
    }
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let forced = std::env::var(OVERRIDE).ok();
    let seen = Seen {
        forced: forced.as_deref(),
        wayland: set("WAYLAND_DISPLAY"),
        // A connection handed over by whoever started the program can be
        // used once only: looking would use it up.
        handed_over: set("WAYLAND_SOCKET"),
        x11: set("DISPLAY"),
        session_is_wayland: std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland"),
    };
    let chosen = choose(seen, look_at_wayland);
    match &chosen {
        Ok(desktop) => {
            timing::mark(&format!("desktop is {desktop:?}"));
            let _ = CURRENT.set(*desktop);
        }
        Err(error) => timing::mark(&format!("no desktop: {error}")),
    }
    chosen
}

/// Whether the Settings and other normal windows can open here. The error
/// says why not.
pub fn can_open_windows() -> Result<(), String> {
    if !WINDOWS_ON_X11 && current() == Ok(Desktop::X11) {
        return Err(
            "this build of MicFloat cannot open its windows in an X11 session yet. \
             Dictating works; the settings are in ~/.config/micfloat/settings.toml"
                .into(),
        );
    }
    Ok(())
}

/// What a process sees of the session without asking anybody.
struct Seen<'a> {
    forced: Option<&'a str>,
    /// `WAYLAND_DISPLAY` is set.
    wayland: bool,
    /// `WAYLAND_SOCKET` is set.
    handed_over: bool,
    /// `DISPLAY` is set.
    x11: bool,
    /// The login says that this is a Wayland session.
    session_is_wayland: bool,
}

/// What the Wayland desktop turned out to be.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wayland {
    WithLayerShell,
    WithoutLayerShell,
    /// Nothing answers at `WAYLAND_DISPLAY`.
    Unreachable,
}

/// Layer-shell first, as before there was a choice. `look` asks the Wayland
/// desktop, and is called only when the answer depends on it.
fn choose(seen: Seen, look: impl FnOnce() -> Wayland) -> Result<Desktop, String> {
    match seen.forced {
        None | Some("") => {}
        Some("layer-shell") => return Ok(Desktop::LayerShell),
        Some("xwayland") => return Ok(Desktop::XWayland),
        Some("x11") => return Ok(Desktop::X11),
        Some(other) => {
            return Err(format!(
                "{OVERRIDE} is {other:?}, which is not layer-shell, xwayland or x11"
            ));
        }
    }
    if seen.handed_over {
        return Ok(Desktop::LayerShell);
    }
    let wayland = if seen.wayland {
        look()
    } else {
        Wayland::Unreachable
    };
    match (wayland, seen.x11) {
        (Wayland::WithLayerShell, _) => Ok(Desktop::LayerShell),
        (Wayland::WithoutLayerShell, true) => Ok(Desktop::XWayland),
        (Wayland::WithoutLayerShell, false) => Err(
            "this Wayland desktop has no layer-shell, and no XWayland to use instead \
             (DISPLAY is not set)"
                .into(),
        ),
        // The X11 display of a Wayland desktop that does not answer, or
        // not yet, is no X11 session.
        (Wayland::Unreachable, true) if seen.wayland && seen.session_is_wayland => {
            Err("the Wayland desktop of this session does not answer".into())
        }
        (Wayland::Unreachable, true) => Ok(Desktop::X11),
        (Wayland::Unreachable, false) => Err(
            "found no desktop: neither a Wayland desktop (WAYLAND_DISPLAY) nor an \
             X11 display (DISPLAY) answers"
                .into(),
        ),
    }
}

/// Asks the Wayland desktop for the list of what it offers.
fn look_at_wayland() -> Wayland {
    let Ok(connection) = Connection::connect_to_env() else {
        return Wayland::Unreachable;
    };
    let Ok((globals, _queue)) = registry_queue_init::<Looking>(&connection) else {
        return Wayland::Unreachable;
    };
    let found = globals
        .contents()
        .with_list(|offered| offered.iter().any(|global| global.interface == LAYER_SHELL));
    if found {
        Wayland::WithLayerShell
    } else {
        Wayland::WithoutLayerShell
    }
}

struct Looking;

impl Dispatch<WlRegistry, GlobalListContents> for Looking {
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

    fn seen(wayland: bool, x11: bool) -> Seen<'static> {
        Seen {
            forced: None,
            wayland,
            handed_over: false,
            x11,
            session_is_wayland: false,
        }
    }

    fn never() -> Wayland {
        panic!("the Wayland desktop was asked")
    }

    #[test]
    fn layer_shell_comes_first_whatever_else_there_is() {
        for x11 in [false, true] {
            let chosen = choose(seen(true, x11), || Wayland::WithLayerShell);
            assert_eq!(chosen, Ok(Desktop::LayerShell));
        }
    }

    #[test]
    fn wayland_without_layer_shell_goes_through_xwayland() {
        let chosen = choose(seen(true, true), || Wayland::WithoutLayerShell);
        assert_eq!(chosen, Ok(Desktop::XWayland));
        // Without XWayland there is nothing to show the pill with.
        let chosen = choose(seen(true, false), || Wayland::WithoutLayerShell);
        assert!(chosen.unwrap_err().contains("XWayland"));
    }

    #[test]
    fn an_x11_session_is_one_without_a_wayland_desktop() {
        assert_eq!(choose(seen(false, true), never), Ok(Desktop::X11));
        // A variable left behind by a Wayland session that is gone.
        let chosen = choose(seen(true, true), || Wayland::Unreachable);
        assert_eq!(chosen, Ok(Desktop::X11));
    }

    #[test]
    fn a_wayland_session_that_does_not_answer_is_no_x11_session() {
        // Its XWayland would take the keys of X11 windows only.
        let session = |wayland| Seen {
            session_is_wayland: true,
            ..seen(wayland, true)
        };
        let chosen = choose(session(true), || Wayland::Unreachable);
        assert!(chosen.unwrap_err().contains("does not answer"));
        assert_eq!(choose(session(true), || Wayland::WithLayerShell), Ok(Desktop::LayerShell));
        assert_eq!(choose(session(true), || Wayland::WithoutLayerShell), Ok(Desktop::XWayland));
        // Without the variable there is no Wayland desktop to wait for.
        assert_eq!(choose(session(false), never), Ok(Desktop::X11));
    }

    #[test]
    fn no_desktop_at_all_is_an_error() {
        assert!(choose(seen(false, false), never).is_err());
        assert!(choose(seen(true, false), || Wayland::Unreachable).is_err());
    }

    #[test]
    fn a_handed_over_connection_is_not_used_up_by_looking() {
        let seen = Seen {
            handed_over: true,
            ..seen(false, true)
        };
        assert_eq!(choose(seen, never), Ok(Desktop::LayerShell));
    }

    #[test]
    fn the_variable_for_tests_wins_and_asks_nobody() {
        let forced = |name| Seen {
            forced: Some(name),
            ..seen(true, true)
        };
        assert_eq!(choose(forced("layer-shell"), never), Ok(Desktop::LayerShell));
        assert_eq!(choose(forced("xwayland"), never), Ok(Desktop::XWayland));
        assert_eq!(choose(forced("x11"), never), Ok(Desktop::X11));
        assert!(choose(forced("gnome"), never).unwrap_err().contains("gnome"));
        // An empty variable is no choice.
        let chosen = choose(forced(""), || Wayland::WithLayerShell);
        assert_eq!(chosen, Ok(Desktop::LayerShell));
    }

    #[test]
    fn each_desktop_knows_what_goes_through_x11() {
        assert!(!Desktop::LayerShell.shows_through_x11());
        assert!(!Desktop::LayerShell.keys_through_x11());
        assert!(Desktop::XWayland.shows_through_x11());
        assert!(!Desktop::XWayland.keys_through_x11());
        assert!(Desktop::X11.shows_through_x11());
        assert!(Desktop::X11.keys_through_x11());
    }
}
