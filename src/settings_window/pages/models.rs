use iced::widget::{Space, column, container, pick_list, row, text};
use iced::{Element, Length};

use super::{Context, Page};
use crate::models::{self, Model, megabytes};
use crate::settings::Transcription;
use crate::settings_window::Message;
use crate::settings_window::library::{Action, Status};
use crate::settings_window::look;
use crate::settings_window::model_list::{self, Language};
use crate::settings_window::widgets::{self, Role};

pub const PAGE: Page = Page {
    name: super::MODELS,
    view,
    controls,
    arrows,
    fields: model_list::FIELDS,
    before_fields: 0,
};

type Part = Element<'static, Message>;

const LANGUAGES_WIDTH: f32 = 190.0;
/// About eight languages. The list scrolls.
const LANGUAGES_HEIGHT: f32 = 252.0;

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

/// Whether the card of this model has the list of languages: the model is
/// the one in use, and it can be told which language to expect.
fn picks_language(context: &Context, index: usize) -> bool {
    context.library.in_use(context.settings) == Some(index)
        && !models::ALL[index].kind.languages_to_tell().is_empty()
}

/// What Tab stops at, with what Enter does there. `true` marks the list of
/// languages, which the arrow keys change.
///
/// The search box comes first. If it finds nothing, the way back to all
/// models is next. Then, for each model that is listed: the link to its
/// source, its list of languages if it has one, and its buttons.
fn stops(context: &Context) -> Vec<(Message, bool)> {
    let listing = context.list.listing(context.library);
    let mut stops = vec![(Message::Models(model_list::Action::Focus), false)];
    if listing.is_empty() {
        stops.push((Message::Models(model_list::Action::Clear), false));
    }
    for index in listing.on_computer.into_iter().chain(listing.to_download) {
        stops.push((Message::Model(index, Action::OpenSource), false));
        if picks_language(context, index) {
            stops.push((Message::Models(model_list::Action::Nothing), true));
        }
        let buttons = buttons(context, index);
        stops.extend(
            buttons
                .iter()
                .map(|button| (Message::Model(index, button.action), false)),
        );
    }
    stops
}

fn controls(context: &Context) -> Vec<Message> {
    let stops = stops(context);
    stops.into_iter().map(|(message, _)| message).collect()
}

/// The left and the right arrow key go through the languages.
fn arrows(context: &Context, control: usize, right: bool) -> Option<Message> {
    let (_, languages) = stops(context).into_iter().nth(control)?;
    languages.then(|| Message::Models(model_list::Action::Step(right)))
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
    let mut parts = vec![
        widgets::line(
            intro,
            if in_use.is_some() || online {
                look.muted
            } else {
                look.ink
            },
        ),
        search_box(context),
    ];
    // Counts the controls, in the order of `stops`. The search box is the
    // first one.
    let mut control = 1;
    let listing = context.list.listing(context.library);
    if listing.is_empty() {
        control += 1;
        parts.push(nothing_found(context, context.focus == Some(control - 1)));
    }
    // Without a model on the computer there is one list, and no headings.
    let headings = !listing.on_computer.is_empty();
    if headings {
        parts.push(widgets::heading(look, "On this computer"));
    }
    for index in listing.on_computer {
        parts.push(card(context, index, in_use == Some(index), &mut control));
    }
    if headings && !listing.to_download.is_empty() {
        parts.push(widgets::heading(look, "More models"));
    }
    for index in listing.to_download {
        parts.push(card(context, index, false, &mut control));
    }
    let disk_use = format!(
        "Models use {} of disk space. Nothing is downloaded unless you ask.",
        megabytes(context.library.disk_use())
    );
    parts.push(widgets::line(disk_use, look.faint));
    widgets::page(parts)
}

/// Where the user types to find a model.
fn search_box(context: &Context) -> Part {
    let look = context.look;
    let field = widgets::field(
        look,
        model_list::FIELDS[0],
        "Search by name or language",
        &context.list.search,
        |typed| Message::Models(model_list::Action::Typed(typed)),
        // Enter leaves the keyboard where it is.
        Message::Models(model_list::Action::Focus),
    );
    let sign = container(widgets::magnifier(look)).padding(iced::Padding::ZERO.left(9));
    let parts = row![sign, field].spacing(9).align_y(iced::Center);
    widgets::card(look, vec![container(parts).padding(2).into()])
}

/// What the page says when no model matches what is typed.
fn nothing_found(context: &Context, focused: bool) -> Part {
    let look = context.look;
    let words = format!(
        "No model matches \u{201c}{}\u{201d}. Try a language, such as French, or a name.",
        context.list.search.trim()
    );
    let words = text(words)
        .size(look::SMALL)
        .color(look.muted)
        .line_height(1.45)
        .width(Length::Fill);
    let all = widgets::link(
        look,
        "Show all models",
        focused,
        Message::Models(model_list::Action::Clear),
    );
    let parts = row![words, all].spacing(16).align_y(iced::Center);
    widgets::card(look, vec![container(parts).padding([9, 12]).into()])
}

fn card(context: &Context, index: usize, in_use: bool, control: &mut usize) -> Part {
    let look = context.look;
    let model = &models::ALL[index];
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
    let mut parts = column![about].spacing(12);
    if picks_language(context, index) {
        parts = parts.push(languages(context, model, focused()));
    }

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

/// The language that the model in use is told to expect, in a list that
/// opens. `focused` draws the keyboard's ring.
fn languages(context: &Context, model: &Model, focused: bool) -> Part {
    let look = context.look;
    let words = column![
        text("Language").size(look::SMALL).font(look.medium()),
        text("Choose yours if the model gets it wrong.")
            .size(look::SMALL)
            .color(look.muted),
    ]
    .spacing(2)
    .width(Length::Fill);
    let list = pick_list(
        Language::choices(model),
        Some(Language::chosen(model, context.settings)),
        |language| Message::Models(model_list::Action::Language(language)),
    )
    .width(LANGUAGES_WIDTH)
    .menu_height(LANGUAGES_HEIGHT)
    .padding([6, 10])
    .text_size(13)
    .style(move |_, status| look.picker(focused, status))
    .menu_style(move |_| look.picker_list());
    row![words, list].spacing(16).align_y(iced::Center).into()
}
