use iced::widget::{column, container, row, text};
use iced::{Element, Length};

use super::{Context, Page};
use crate::settings_window::Message;
use crate::settings_window::look::{self, Look};
use crate::settings_window::widgets::{self, Role};
use crate::settings_window::word_list::{self, Action, Hint};
use crate::words::Pair;

pub const PAGE: Page = Page {
    name: "My words",
    view,
    controls,
    arrows: super::no_arrows,
    fields: word_list::FIELDS,
    before_fields: 0,
};

type Part = Element<'static, Message>;

/// The width of the Add button, and of the room under it in each row.
const BUTTON_WIDTH: f32 = 60.0;
/// The controls before those of the pairs: two fields and Add.
const BEFORE_PAIRS: usize = 3;

/// The two fields, Add, then the delete button of each pair.
fn controls(context: &Context) -> Vec<Message> {
    let fields = (0..word_list::FIELDS.len()).map(Action::Focus);
    let pairs = (0..context.settings.words.len()).map(Action::Delete);
    fields
        .chain([Action::Add])
        .chain(pairs)
        .map(Message::Words)
        .collect()
}

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    let list = context.words;
    let mut parts = vec![
        widgets::line(
            "Teach MicFloat a name or a term that it keeps writing wrong. \
             Whole words are replaced just before pasting, with every model.",
            look.muted,
        ),
        widgets::card(look, vec![fields(context)]),
    ];
    match &list.hint {
        Some(Hint::Refused(why)) => parts.push(widgets::line(*why, look.error)),
        Some(Hint::Replaced(what)) => parts.push(widgets::line(what.clone(), look.muted)),
        None => {}
    }
    let pairs = &context.settings.words;
    if pairs.is_empty() {
        parts.push(widgets::card(look, vec![example(look)]));
    } else {
        parts.push(widgets::heading(look, "Your words"));
        let rows = pairs.iter().enumerate().map(|(index, pair)| {
            let focused = context.focus == Some(BEFORE_PAIRS + index);
            pair_row(look, pair, focused, Message::Words(Action::Delete(index)))
        });
        parts.push(widgets::card(look, rows.collect()));
    }
    widgets::page(parts)
}

/// Where a new pair is typed.
fn fields(context: &Context) -> Part {
    let look = context.look;
    let list = context.words;
    let heard = widgets::field(
        look,
        word_list::FIELDS[0],
        "It writes",
        &list.heard,
        |heard| Message::Words(Action::Heard(heard)),
        // Enter goes on to the second field.
        Message::Words(Action::Focus(1)),
    );
    let write = widgets::field(
        look,
        word_list::FIELDS[1],
        "Should be",
        &list.write,
        |write| Message::Words(Action::Write(write)),
        Message::Words(Action::Add),
    );
    let add = widgets::action(
        look,
        "Add",
        Role::Main,
        context.focus == Some(BEFORE_PAIRS - 1),
        Message::Words(Action::Add),
    );
    let add = container(add).align_right(BUTTON_WIDTH);
    container(
        row![heard, arrow(look), write, add]
            .spacing(8)
            .align_y(iced::Center),
    )
    .padding(2)
    .into()
}

/// The same columns as the fields above, so that the words line up with what
/// is typed there.
fn pair_row(look: Look, pair: &Pair, focused: bool, delete: Message) -> Part {
    let heard = text(pair.heard.clone());
    let write = if pair.write.is_empty() {
        text("nothing").color(look.faint)
    } else {
        text(pair.write.clone()).font(look.medium())
    };
    let column = |words| container(words).padding([0, 10]).width(Length::Fill);
    let delete = container(widgets::remove(look, focused, delete)).align_right(BUTTON_WIDTH);
    container(
        row![column(heard), arrow(look), column(write), delete]
            .spacing(8)
            .align_y(iced::Center),
    )
    .padding([4, 2])
    .into()
}

/// What the page says while there are no pairs.
fn example(look: Look) -> Part {
    let small = |words| {
        text(words)
            .size(look::SMALL)
            .color(look.muted)
            .line_height(1.5)
    };
    let pair = row![
        widgets::badge(look, "mic float"),
        arrow(look),
        widgets::badge(look, "MicFloat"),
    ]
    .spacing(6)
    .align_y(iced::Center);
    container(
        column![
            text("No words yet").font(look.medium()),
            small("Add the first one above. For example, to get the name of this app right:"),
            container(pair).padding(iced::Padding::ZERO.top(6)),
        ]
        .spacing(4),
    )
    .padding([11, 12])
    .into()
}

/// Points from what was heard to what is written.
fn arrow(look: Look) -> Part {
    text("\u{2192}").color(look.faint).into()
}
