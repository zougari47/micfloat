use iced::widget::{column, container, row, text};
use iced::{Element, Length};

use super::{Context, Page};
use crate::settings::Transcription;
use crate::settings_window::Message;
use crate::settings_window::key_form::{self, Action, Note, Secret};
use crate::settings_window::look;
use crate::settings_window::widgets::{self, Role};

pub const PAGE: Page = Page {
    name: "Online",
    view,
    controls,
    arrows: super::no_arrows,
    fields: key_form::FIELDS,
    before_fields: PLACES.len(),
};

/// A place where the voice is turned into text, as the page describes it.
struct Place {
    place: Transcription,
    label: &'static str,
    help: &'static str,
}

/// To add a place: name it here and in `settings`.
const PLACES: [Place; 2] = [
    Place {
        place: Transcription::Offline,
        label: "On this computer",
        help: "Private. Your voice stays on this computer. No internet needed.",
    },
    Place {
        place: Transcription::Online,
        label: "Online with Speechmatics",
        help: "Your voice is sent to Speechmatics over the internet. Needs an API key.",
    },
];

/// A button next to the field or under it.
struct Button {
    label: &'static str,
    action: Action,
    role: Role,
}

/// The buttons next to the field, then those under it.
fn buttons(context: &Context) -> (Vec<Button>, Vec<Button>) {
    let form = context.key;
    let button = |label, action, role| Button {
        label,
        action,
        role,
    };
    if !form.has_key() {
        let get = button("Get a key", Action::GetKey, Role::Main);
        return (Vec::new(), vec![get]);
    }
    let show = if form.shown { "Hide" } else { "Show" };
    (
        vec![
            button(show, Action::ShowOrHide, Role::Plain),
            button("Clear", Action::Clear, Role::Plain),
        ],
        vec![
            button("Get a key", Action::GetKey, Role::Plain),
            button("Check key", Action::Check, Role::Plain),
        ],
    )
}

/// The two places, the field, then the buttons.
fn controls(context: &Context) -> Vec<Message> {
    let (beside, under) = buttons(context);
    let places = PLACES.iter().map(|place| Action::Choose(place.place));
    let buttons = beside.into_iter().chain(under).map(|button| button.action);
    places
        .chain([Action::Focus])
        .chain(buttons)
        .map(Message::Online)
        .collect()
}

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    let chosen = context.settings.transcription;
    // Counts the controls, in the order of `controls`.
    let mut control = 0;
    let mut focused = || {
        control += 1;
        context.focus == Some(control - 1)
    };

    let places = PLACES.iter().map(|place| {
        widgets::radio_row(
            look,
            place.label,
            place.help,
            chosen == place.place,
            focused(),
            Message::Online(Action::Choose(place.place)),
        )
    });
    let places = widgets::card(look, places.collect());

    let form = context.key;
    let field = widgets::secret_field(
        look,
        key_form::FIELD,
        "Paste your API key",
        &form.key,
        !form.shown,
        |key| Message::Online(Action::Typed(Secret(key))),
    );
    // The field is a control too.
    focused();
    let (beside, under) = buttons(context);
    let mut part = |button: Button| {
        let message = Message::Online(button.action);
        widgets::action(look, button.label, button.role, focused(), message)
    };
    let mut key = row![field].spacing(8).align_y(iced::Center);
    for button in beside {
        key = key.push(part(button));
    }
    let (words, colour) = status(context);
    let words = text(words)
        .size(look::SMALL)
        .color(colour)
        .line_height(1.45)
        .width(Length::Fill);
    let mut actions = row![container(words).padding([0, 4])]
        .spacing(8)
        .align_y(iced::Center);
    for button in under {
        actions = actions.push(part(button));
    }
    let key = container(column![key, actions].spacing(10)).padding(9);

    widgets::page(vec![
        widgets::heading(look, "Where your voice is turned into text"),
        places,
        widgets::heading(look, "Speechmatics API key"),
        widgets::card(look, vec![key.into()]),
        widgets::line(
            "The key is kept on this computer, in a file that only you can read. \
             MicFloat never goes online by itself.",
            look.faint,
        ),
    ])
}

/// What the line under the field says, and in which colour.
fn status(context: &Context) -> (&'static str, iced::Color) {
    let look = context.look;
    let form = context.key;
    match form.note {
        Some(Note::NeedsKey) => ("Online needs a key. Paste yours here first.", look.error),
        Some(Note::Checking) => ("Asking Speechmatics\u{2026}", look.muted),
        Some(Note::Works) => ("The key works.", look.ink),
        Some(Note::Refused) => ("Speechmatics refused this key.", look.error),
        Some(Note::NoConnection) => ("No connection. The key was not checked.", look.error),
        Some(Note::NotChecked) => ("Speechmatics could not check the key now.", look.error),
        Some(Note::NotSaved) => ("The key could not be saved.", look.error),
        Some(Note::BackOffline) => (
            "Key removed. Your voice stays on this computer again.",
            look.ink,
        ),
        None if form.has_key() => ("Saved.", look.faint),
        // The key file was taken away behind the back of the Settings.
        None if context.settings.transcription == Transcription::Online => {
            ("Online is chosen, but there is no key.", look.error)
        }
        None => ("No key yet. Speechmatics gives you one.", look.faint),
    }
}
