use iced::widget::{button, column, container, row, text};
use iced::{Element, Length, alignment};

use super::{Context, Page};
use crate::settings::{PillColor, PillPosition, PillSize};
use crate::settings_window::look::Look;
use crate::settings_window::widgets::{self, Choice};
use crate::settings_window::{Message, PillChoice, pill_preview};

pub const PAGE: Page = Page {
    name: "Pill",
    view,
    controls,
    arrows: super::no_arrows,
    fields: &[],
    before_fields: 0,
};

type Part = Element<'static, Message>;

/// To add a colour, a size or a position: name it here, in `settings` and
/// in `pill_look`.
const COLORS: [(PillColor, &str); 7] = [
    (PillColor::Auto, "Auto"),
    (PillColor::Cream, "Cream"),
    (PillColor::Graphite, "Graphite"),
    (PillColor::Ocean, "Ocean"),
    (PillColor::Forest, "Forest"),
    (PillColor::Rose, "Rose"),
    (PillColor::Lavender, "Lavender"),
];
const SIZES: [(PillSize, &str); 3] = [
    (PillSize::Small, "Small"),
    (PillSize::Medium, "Medium"),
    (PillSize::Large, "Large"),
];
const POSITIONS: [(PillPosition, &str); 2] =
    [(PillPosition::Bottom, "Bottom"), (PillPosition::Top, "Top")];

const SWATCH_WIDTH: f32 = 60.0;

/// The colours, then the sizes, then the positions.
fn controls(_context: &Context) -> Vec<Message> {
    let colors = COLORS.iter().map(|(color, _)| PillChoice::Color(*color));
    let sizes = SIZES.iter().map(|(size, _)| PillChoice::Size(*size));
    let positions = POSITIONS
        .iter()
        .map(|(position, _)| PillChoice::Position(*position));
    colors
        .chain(sizes)
        .chain(positions)
        .map(Message::Pill)
        .collect()
}

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    let pill = context.settings.pill;
    // Counts the controls, in the order of `controls`.
    let mut control = 0;
    let mut focused = || {
        control += 1;
        context.focus == Some(control - 1)
    };

    let mut swatches = Vec::new();
    for (color, name) in COLORS {
        swatches.push(swatch(look, color, name, pill.color == color, focused()));
    }
    let colors = column![
        text("Colour"),
        row(swatches).spacing(5).wrap().vertical_spacing(2),
    ]
    .spacing(8);

    let sizes = SIZES.map(|(size, label)| Choice {
        label,
        chosen: pill.size == size,
        focused: focused(),
        message: Message::Pill(PillChoice::Size(size)),
    });
    let positions = POSITIONS.map(|(position, label)| Choice {
        label,
        chosen: pill.position == position,
        focused: focused(),
        message: Message::Pill(PillChoice::Position(position)),
    });

    widgets::page(vec![
        widgets::card(look, vec![pill_preview::preview(look, pill)]),
        widgets::card(
            look,
            vec![
                container(colors).padding([11, 12]).into(),
                choice_row("Size", widgets::segmented(look, sizes.into())),
                choice_row("Position", widgets::segmented(look, positions.into())),
            ],
        ),
        widgets::line(
            "Auto follows your desktop: cream when it is light, graphite when it is dark. \
             The next dictation shows what you chose.",
            look.faint,
        ),
    ])
}

fn swatch(look: Look, color: PillColor, name: &'static str, chosen: bool, focused: bool) -> Part {
    let name = text(name)
        .size(11.5)
        .font(if chosen { look.medium() } else { look.font });
    let sample = pill_preview::swatch(look, color, chosen, focused);
    let parts = column![sample, name]
        .spacing(3)
        .width(Length::Fill)
        .align_x(iced::Center);
    button(parts)
        .width(SWATCH_WIDTH)
        .padding([4, 0])
        .on_press(Message::Pill(PillChoice::Color(color)))
        .style(move |_, status| look.sample(chosen, status))
        .into()
}

/// A name on the left and its choices on the right.
fn choice_row(label: &'static str, choices: Part) -> Part {
    let choices = container(choices)
        .width(Length::Fill)
        .align_x(alignment::Horizontal::Right);
    container(row![text(label), choices].spacing(16).align_y(iced::Center))
        .padding([8, 12])
        .into()
}
