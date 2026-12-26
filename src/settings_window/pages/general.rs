use iced::widget::{column, container, row, text};
use iced::{Color, Element, Length, alignment};

use super::{Context, Page};
use crate::helper::status::Status;
use crate::linux::desktop::{self, Desktop};
use crate::linux::{self, key};
use crate::settings::{Settings, ShortcutMode};
use crate::settings_window::widgets::{self, Choice, Role};
use crate::settings_window::{Message, ShortcutAction, look};

pub const PAGE: Page = Page {
    name: "General",
    view,
    controls,
    arrows: super::no_arrows,
    fields: &[],
    before_fields: 0,
};

type Part = Element<'static, Message>;

/// What the key does, as the page describes it.
struct Mode {
    mode: ShortcutMode,
    label: &'static str,
    help: &'static str,
}

/// To add a mode: name it here and in `settings`, and say in
/// `helper::presses` what it does.
const MODES: [Mode; 3] = [
    Mode {
        mode: ShortcutMode::HoldOrTap,
        label: "Hold or tap",
        help: "Hold it while you speak, or tap to start and tap again to finish.",
    },
    Mode {
        mode: ShortcutMode::Hold,
        label: "Hold",
        help: "Speak while you hold the key. Letting go finishes.",
    },
    Mode {
        mode: ShortcutMode::Tap,
        label: "Tap",
        help: "Tap the key to start, and tap again to finish.",
    },
];

/// Wide enough for the longest name of a mode.
const MODE_WIDTH: f32 = 92.0;

/// For desktops and users without the helper.
const WITHOUT_HELPER: &str = "You can still dictate with a key of your choice: in the system\u{2019}s \
     shortcut settings, give MicFloat\u{2019}s \u{201c}Start dictation\u{201d} a key. Press it \
     to start and again when you are done.";

/// The same for a desktop whose shortcut settings do not list what a
/// program offers, such as GNOME: there a key runs a command.
fn without_helper() -> String {
    if desktop::current() == Ok(Desktop::LayerShell) {
        return WITHOUT_HELPER.into();
    }
    let program = linux::program().map_or_else(
        |_| "micfloat".to_owned(),
        |program| program.display().to_string(),
    );
    format!(
        "You can still dictate with a key of your choice: in the keyboard settings of your \
         desktop, add a custom shortcut that runs the command {program}. Press it to start \
         and again when you are done."
    )
}

/// Where the key is changed in a session whose desktop does not keep it.
const KEY_IN_SETTINGS: &str = "The key is Super+M, or the one that the line \
     key = \u{201c}Ctrl+Alt+D\u{201d} names under [shortcut] in \
     ~/.config/micfloat/settings.toml. Switch the shortcut off and on after you change it.";

fn toggle_paste(settings: &mut Settings) {
    settings.paste_automatically = !settings.paste_automatically;
}

/// Whether the helper gave up because this desktop has no global keys.
fn unsupported(context: &Context) -> bool {
    context.helper.is_some_and(|helper| helper.unsupported())
}

/// The two switches. With the shortcut on: the button next to the key, if
/// there is one now, and the modes where the desktop has global keys.
fn controls(context: &Context) -> Vec<Message> {
    let mut controls = vec![
        Message::Change(toggle_paste),
        Message::Shortcut(ShortcutAction::Toggle),
    ];
    if context.settings.shortcut.enabled {
        if button(context).is_some() {
            controls.push(Message::Shortcut(ShortcutAction::Key));
        }
        if !unsupported(context) {
            let modes = MODES.iter().map(|mode| ShortcutAction::Mode(mode.mode));
            controls.extend(modes.map(Message::Shortcut));
        }
    }
    controls
}

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    let shortcut = &context.settings.shortcut;
    // Counts the controls, in the order of `controls`.
    let mut control = 0;
    let mut focused = || {
        control += 1;
        context.focus == Some(control - 1)
    };

    let mut parts = vec![
        widgets::heading(look, "Dictation"),
        widgets::card(
            look,
            vec![widgets::switch_row(
                look,
                "Paste automatically",
                "Puts the text straight into the app you are using. \
                 When off, the text is only copied.",
                context.settings.paste_automatically,
                focused(),
                toggle_paste,
            )],
        ),
        widgets::heading(look, "Keyboard shortcut"),
    ];
    let switch = widgets::toggle_row(
        look,
        "Use a keyboard shortcut",
        "A small helper waits for your key in the background and starts with your computer.",
        shortcut.enabled,
        focused(),
        Message::Shortcut(ShortcutAction::Toggle),
    );
    if !shortcut.enabled {
        parts.push(widgets::card(look, vec![switch]));
        parts.push(widgets::line(without_helper(), look.faint));
        return widgets::page(parts);
    }
    let button = button(context).map(|label| (label, focused()));
    let key = key_row(context, button);
    if unsupported(context) {
        parts.push(widgets::card(look, vec![switch, key]));
        parts.push(widgets::line(without_helper(), look.faint));
        return widgets::page(parts);
    }
    let modes = MODES.iter().map(|mode| Choice {
        label: mode.label,
        chosen: shortcut.mode == mode.mode,
        focused: focused(),
        message: Message::Shortcut(ShortcutAction::Mode(mode.mode)),
    });
    let modes = widgets::segmented_of(look, modes.collect(), MODE_WIDTH);
    let modes = mode_row(context, modes);
    parts.push(widgets::card(look, vec![switch, key, modes]));
    if button.is_some_and(|(label, _)| label == CHANGE) {
        parts.push(widgets::line(
            "Your desktop keeps the key. Change opens its shortcut settings.",
            look.faint,
        ));
    } else if !key::desktop_keeps_it() {
        parts.push(widgets::line(KEY_IN_SETTINGS, look.faint));
    }
    widgets::page(parts)
}

/// The modes side by side, and what the chosen one does.
fn mode_row(context: &Context, modes: Part) -> Part {
    let look = context.look;
    let chosen = context.settings.shortcut.mode;
    let help = MODES
        .iter()
        .find(|mode| mode.mode == chosen)
        .map_or("", |mode| mode.help);
    let modes = container(modes)
        .width(Length::Fill)
        .align_x(alignment::Horizontal::Right);
    let choice = row![text("When you press it").font(look.medium()), modes]
        .spacing(16)
        .align_y(iced::Center);
    let help = text(help)
        .size(look::SMALL)
        .color(look.muted)
        .line_height(1.45);
    container(column![choice, help].spacing(5))
        .padding([10, 12])
        .into()
}

/// The key as the desktop has it, what the helper is doing, and the button
/// for what can be done about it: its name, and whether the keyboard is on
/// it.
fn key_row(context: &Context, button: Option<(&'static str, bool)>) -> Part {
    let look = context.look;
    let (words, colour) = status(context);
    let words = column![
        text("Key").font(look.medium()),
        text(words)
            .size(look::SMALL)
            .color(colour)
            .line_height(1.45),
    ]
    .spacing(3)
    .width(Length::Fill);
    let mut parts = row![words].spacing(12).align_y(iced::Center);
    if let Some(key) = context.helper.and_then(|helper| helper.key()) {
        parts = parts.push(widgets::key_caps(look, key));
    }
    if let Some((label, focused)) = button {
        let message = Message::Shortcut(ShortcutAction::Key);
        parts = parts.push(widgets::action(look, label, Role::Plain, focused, message));
    }
    container(parts).padding([10, 12]).into()
}

const CHANGE: &str = "Change\u{2026}";

/// What the button next to the key says: it changes the key of a helper
/// that waits for one, and starts a helper that does not run. There is no
/// button while the helper is busy.
fn button(context: &Context) -> Option<&'static str> {
    let helper = context.helper?;
    if helper.unsupported() {
        return Some("Try again");
    }
    if !helper.running {
        return Some("Start");
    }
    // Only a desktop that keeps the key has a window for changing it.
    (key::desktop_keeps_it() && matches!(helper.status, Some(Status::Ready(_)))).then_some(CHANGE)
}

/// What the line under "Key" says, and in which colour.
fn status(context: &Context) -> (&'static str, Color) {
    let look = context.look;
    let Some(helper) = context.helper else {
        return ("Starting\u{2026}", look.muted);
    };
    if helper.unsupported() {
        let words = "This desktop cannot give MicFloat a key that works in every window.";
        return (words, look.error);
    }
    if !helper.running {
        return ("The helper is not running.", look.error);
    }
    match &helper.status {
        None | Some(Status::Starting | Status::Unsupported) => {
            ("Waiting for your desktop\u{2026}", look.muted)
        }
        Some(Status::Asking) => (
            "Your desktop is asking you to confirm the key. Look for its window.",
            look.ink,
        ),
        Some(Status::Ready(key)) if key.is_empty() && !key::desktop_keeps_it() => (
            "The key could not be taken: another program has it, or its name is not a key.",
            look.error,
        ),
        Some(Status::Ready(key)) if key.is_empty() => {
            ("No key is set. Choose one with Change.", look.error)
        }
        Some(Status::Ready(_)) => ("Ready. The key works in every window.", look.muted),
    }
}
