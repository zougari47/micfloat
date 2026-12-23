use iced::widget::{Space, column, container, row, text};
use iced::{Element, Length};

use super::{Context, Page};
use crate::models::{self, Model, megabytes};
use crate::settings::Transcription;
use crate::settings_window::Message;
use crate::settings_window::library::{Action, Status};
use crate::settings_window::look;
use crate::settings_window::widgets::{self, Role};

pub const PAGE: Page = Page {
    name: "Models",
    view,
    controls,
    arrows: super::no_arrows,
    fields: &[],
    before_fields: 0,
};

type Part = Element<'static, Message>;

/// A button of a model's card.
struct Button {
    label: &'static str,
    action: Action,
    role: Role,
}

/// The buttons under a model, from left to right.
fn buttons(context: &Context, index: usize) -> Vec<Button> {
    let button = |label, action, role| Button {
        label,
        action,
        role,
    };
    if context.library.is_asking(index) {
        return vec![
            button("Keep", Action::Keep, Role::Plain),
            button("Delete", Action::Delete, Role::Danger),
        ];
    }
    let delete = button("Delete", Action::AskToDelete, Role::Plain);
    match context.library.status(index) {
        Status::Installed if context.library.in_use(context.settings) == Some(index) => {
            vec![delete]
        }
        Status::Installed => vec![delete, button("Use", Action::Use, Role::Main)],
        Status::Downloading { .. } => vec![button("Cancel", Action::Cancel, Role::Plain)],
        Status::Missing {
            downloaded,
            problem,
        } => {
            let label = match (problem, downloaded) {
                (Some(_), _) => "Try again",
                (None, 0) => "Download",
                (None, _) => "Continue",
            };
            let download = button(label, Action::Download, Role::Main);
            if *downloaded > 0 {
                vec![delete, download]
            } else {
                vec![download]
            }
        }
    }
}

/// For each model the link to its source, then its buttons.
fn controls(context: &Context) -> Vec<Message> {
    let mut controls = Vec::new();
    for index in 0..models::ALL.len() {
        controls.push(Message::Model(index, Action::OpenSource));
        let buttons = buttons(context, index);
        controls.extend(
            buttons
                .iter()
                .map(|button| Message::Model(index, button.action)),
        );
    }
    controls
}

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    let in_use = context.library.in_use(context.settings);
    let online = context.settings.transcription == Transcription::Online;
    let intro = if online {
        "A model turns your voice into text on this computer. \
         You chose Online, so no model is used now."
    } else if in_use.is_some() {
        "A model turns your voice into text. It runs on this computer."
    } else {
        "A model turns your voice into text. Download one to start dictating."
    };
    let mut parts = vec![widgets::line(
        intro,
        if in_use.is_some() || online {
            look.muted
        } else {
            look.ink
        },
    )];
    // Counts the controls, in the order of `controls`.
    let mut control = 0;
    for (index, model) in models::ALL.iter().enumerate() {
        parts.push(card(
            context,
            index,
            model,
            in_use == Some(index),
            &mut control,
        ));
    }
    let disk_use = format!(
        "Models use {} of disk space. Nothing is downloaded unless you ask.",
        megabytes(context.library.disk_use())
    );
    parts.push(widgets::line(disk_use, look.faint));
    widgets::page(parts)
}

fn card(context: &Context, index: usize, model: &Model, in_use: bool, control: &mut usize) -> Part {
    let look = context.look;
    let mut focused = || {
        *control += 1;
        context.focus == Some(*control - 1)
    };
    let small = |words: String| text(words).size(look::SMALL).line_height(1.45);

    let mut title = row![text(model.name).size(15).font(look.medium())]
        .spacing(10)
        .align_y(iced::Center);
    if in_use {
        // With Online chosen it waits for the user to come back.
        let online = context.settings.transcription == Transcription::Online;
        let words = if online { "Chosen" } else { "In use" };
        title = title.push(widgets::badge(look, words));
    }
    let facts = format!(
        "{} \u{b7} {} \u{b7} {} \u{b7} {}",
        model.languages_shown(),
        megabytes(model.size()),
        model.author,
        model.licence
    );
    let source = widgets::link(
        look,
        "Source",
        focused(),
        Message::Model(index, Action::OpenSource),
    );
    let about = column![
        row![title, Space::new().width(Length::Fill), source].align_y(iced::Center),
        small(facts).color(look.muted),
        small(model.description.into()).color(look.muted),
    ]
    .spacing(3);

    // What is said next to the buttons.
    let status = context.library.status(index);
    let total = megabytes(model.size());
    let (note, colour) = match status {
        _ if context.library.is_asking(index) => {
            ("Delete this model from the disk?".to_owned(), look.ink)
        }
        Status::Downloading { done } => (format!("{} of {total}", megabytes(*done)), look.muted),
        Status::Missing {
            problem: Some(problem),
            ..
        } => (problem.clone(), look.error),
        Status::Missing { downloaded, .. } if *downloaded > 0 => (
            format!("{} of {total} downloaded", megabytes(*downloaded)),
            look.muted,
        ),
        Status::Missing { .. } => ("Not downloaded".to_owned(), look.faint),
        Status::Installed => ("Downloaded".to_owned(), look.faint),
    };
    let mut actions = row![small(note).color(colour).width(Length::Fill)]
        .spacing(8)
        .align_y(iced::Center);
    for button in buttons(context, index) {
        let message = Message::Model(index, button.action);
        actions = actions.push(widgets::action(
            look,
            button.label,
            button.role,
            focused(),
            message,
        ));
    }

    let mut parts = column![about].spacing(12);
    if let Status::Downloading { done } = status {
        parts = parts.push(widgets::progress(look, *done as f32 / model.size() as f32));
    }
    container(parts.push(actions))
        .padding(iced::Padding {
            top: 14.0,
            right: 16.0,
            bottom: 14.0,
            left: 17.0,
        })
        .width(Length::Fill)
        .style(move |_| look.card())
        .into()
}
