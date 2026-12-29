use iced::widget::{Space, button, column, container, row, slider, text};
use iced::{Element, Length, Size, alignment};

use super::{Context, Page};
use crate::pill_look;
use crate::platform::color_scheme;
use crate::settings::{
    Pill, PillAnimation, PillColor, PillPosition, PillSize, Rgb, Side, Transparency,
};
use crate::settings_window::color_picker::{self, Picked};
use crate::settings_window::look::{self, Look};
use crate::settings_window::pill_form::{self, Action, OwnColor, PillForm};
use crate::settings_window::widgets::{self, Choice};
use crate::settings_window::{Message, pill_preview};

pub const PAGE: Page = Page {
    name: "Pill",
    view,
    controls,
    arrows,
    fields: pill_form::FIELDS,
    before_fields: COLORS.len() + OWN.len(),
};

type Part = Element<'static, Message>;

/// To add a colour, a size, a position or an animation: name it here, in
/// `settings` and in `pill_look`.
const COLORS: [(PillColor, &str); 8] = [
    (PillColor::Auto, "Auto"),
    (PillColor::Cream, "Cream"),
    (PillColor::Graphite, "Graphite"),
    (PillColor::Ocean, "Ocean"),
    (PillColor::Forest, "Forest"),
    (PillColor::Rose, "Rose"),
    (PillColor::Lavender, "Lavender"),
    (PillColor::Custom, "Custom"),
];
/// The two colours of Custom.
const OWN: [(OwnColor, &str); 2] = [
    (OwnColor::Background, "Background"),
    (OwnColor::Bars, "Bars"),
];
const SIZES: [(PillSize, &str); 3] = [
    (PillSize::Small, "Small"),
    (PillSize::Medium, "Medium"),
    (PillSize::Large, "Large"),
];
/// As they lie on the screen: the top row, then the bottom row.
const POSITIONS: [(PillPosition, &str); 6] = [
    (PillPosition::TopLeft, "Top left"),
    (PillPosition::Top, "Top centre"),
    (PillPosition::TopRight, "Top right"),
    (PillPosition::BottomLeft, "Bottom left"),
    (PillPosition::Bottom, "Bottom centre"),
    (PillPosition::BottomRight, "Bottom right"),
];
const ANIMATIONS: [(PillAnimation, &str); 3] = [
    (PillAnimation::Bars, "Bars"),
    (PillAnimation::Wave, "Wave"),
    (PillAnimation::Dots, "Dots"),
];

/// Eight of them fit side by side in a window of the usual size.
const SWATCH_WIDTH: f32 = 54.0;
const SWATCH_GAP: f32 = 3.0;
const SLIDER_WIDTH: f32 = 190.0;
/// One of the six places on the drawing of the screen, and the pill in it.
const PLACE: Size = Size::new(44.0, 27.0);
const PLACE_MARK: Size = Size::new(16.0, 6.0);
/// Bars with less contrast than this to their background are hard to see.
const BARS_SEEN: f32 = 2.0;
const HARD_TO_SEE: &str = "These bars are hard to see on this background.";
const NEXT_TIME: &str = "The next dictation shows what you chose.";

/// The words under the page. Only Auto needs explaining.
fn note(color: PillColor) -> String {
    match color {
        PillColor::Auto => format!("{} {NEXT_TIME}", color_scheme::AUTO),
        _ => NEXT_TIME.into(),
    }
}

fn editing(context: &Context) -> Option<OwnColor> {
    // Only Custom has colours to pick.
    context
        .pill
        .editing
        .filter(|_| context.settings.pill.color == PillColor::Custom)
}

/// The colours. With Custom: its two colours, and the field of the picker
/// if that is open. Then the slider, the sizes, the positions, the
/// animations, the switch for the smooth motion and the way back.
fn controls(context: &Context) -> Vec<Message> {
    let mut actions: Vec<Action> = COLORS
        .iter()
        .map(|(color, _)| Action::Color(*color))
        .collect();
    if context.settings.pill.color == PillColor::Custom {
        actions.extend(OWN.iter().map(|(own, _)| Action::Edit(*own)));
        if editing(context).is_some() {
            actions.push(Action::Focus);
        }
    }
    // Enter does nothing on the slider: the arrow keys move it.
    actions.push(Action::Nothing);
    actions.extend(SIZES.iter().map(|(size, _)| Action::Size(*size)));
    actions.extend(POSITIONS.iter().map(|(place, _)| Action::Position(*place)));
    actions.extend(ANIMATIONS.iter().map(|(kind, _)| Action::Animation(*kind)));
    actions.push(Action::Smooth);
    actions.push(Action::Reset);
    actions.into_iter().map(Message::Pill).collect()
}

/// The place of the slider among the controls.
fn slider_place(context: &Context) -> usize {
    let custom = context.settings.pill.color == PillColor::Custom;
    let field = usize::from(editing(context).is_some());
    COLORS.len() + if custom { OWN.len() + field } else { 0 }
}

/// The left and the right arrow key move the slider.
fn arrows(context: &Context, control: usize, right: bool) -> Option<Message> {
    (control == slider_place(context)).then(|| Message::Pill(Action::Step(right)))
}

fn picked(picked: Picked) -> Message {
    Message::Pill(Action::Pick(picked))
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
        swatches.push(swatch(look, pill, color, name, focused()));
    }
    let swatches = row(swatches).spacing(SWATCH_GAP).wrap().vertical_spacing(2);
    let mut colors = column![text("Colour"), swatches].spacing(8);
    if pill.color == PillColor::Custom {
        let open = editing(context);
        let wells = OWN
            .map(|(own, name)| well(look, own, name, own.of(&pill), open == Some(own), focused()));
        colors = colors.push(container(row(wells).spacing(8)).padding([4, 0]));
        let (background, bars) = (pill.custom_background, pill.custom_bars);
        let hard_to_see =
            pill_look::contrast(pill_look::color(bars), pill_look::color(background)) < BARS_SEEN;
        if let Some(own) = open {
            // The field is a control too.
            focused();
            colors = colors.push(picker(look, context.pill, own, hard_to_see));
        } else if hard_to_see {
            colors = colors.push(text(HARD_TO_SEE).size(look::SMALL).color(look.error));
        }
    }
    let transparency = transparency_row(look, pill.transparency, focused());

    let sizes = SIZES.map(|(size, label)| Choice {
        label,
        chosen: pill.size == size,
        focused: focused(),
        message: Message::Pill(Action::Size(size)),
    });
    let places =
        POSITIONS.map(|(position, _)| place(look, position, pill.position == position, focused()));
    let animations = ANIMATIONS.map(|(animation, label)| Choice {
        label,
        chosen: pill.animation == animation,
        focused: focused(),
        message: Message::Pill(Action::Animation(animation)),
    });
    let smooth = widgets::switch_line(
        look,
        "Smooth animations",
        pill.smooth_animations,
        focused(),
        Message::Pill(Action::Smooth),
    );
    let reset = widgets::link(
        look,
        "Back to default",
        focused(),
        Message::Pill(Action::Reset),
    );
    let note = text(note(pill.color))
        .size(look::SMALL)
        .color(look.faint)
        .line_height(1.45)
        .width(Length::Fill);

    widgets::page(vec![
        widgets::card(look, vec![pill_preview::preview(look, pill)]),
        widgets::card(
            look,
            vec![container(colors).padding([11, 12]).into(), transparency],
        ),
        widgets::card(
            look,
            vec![
                choice_row("Size", widgets::segmented(look, sizes.into())),
                position_row(look, pill.position, places),
                choice_row("Animation", widgets::segmented(look, animations.into())),
                smooth,
            ],
        ),
        container(row![note, reset].spacing(16).align_y(iced::Center))
            .padding([2, 6])
            .into(),
    ])
}

/// A colour to choose, with its name under it.
fn swatch(look: Look, pill: Pill, color: PillColor, name: &'static str, focused: bool) -> Part {
    let chosen = pill.color == color;
    let name = text(name)
        .size(11.5)
        .font(if chosen { look.medium() } else { look.font });
    // The sample shows the pill as it would be with this colour.
    let sample = pill_preview::swatch(look, Pill { color, ..pill }, chosen, focused);
    let parts = column![sample, name]
        .spacing(3)
        .width(Length::Fill)
        .align_x(iced::Center);
    button(parts)
        .width(SWATCH_WIDTH)
        .padding([4, 0])
        .on_press(Message::Pill(Action::Color(color)))
        .style(move |_, status| look.sample(chosen, status))
        .into()
}

/// One of the two colours of Custom: a sample, its name, and the colour in
/// letters and digits. Pressed, it opens the picker for this colour.
fn well(
    look: Look,
    own: OwnColor,
    name: &'static str,
    colour: Rgb,
    open: bool,
    focused: bool,
) -> Part {
    let sample = container(Space::new())
        .width(16)
        .height(16)
        .style(move |_| look.chip(pill_look::color(colour)));
    let name = text(name)
        .size(13)
        .font(if open { look.medium() } else { look.font })
        .width(Length::Fill);
    let digits = text(colour.hex()).size(look::SMALL).color(look.muted);
    button(row![sample, name, digits].spacing(9).align_y(iced::Center))
        .width(Length::Fill)
        .padding([7, 11])
        .on_press(Message::Pill(Action::Edit(own)))
        .style(move |_, status| look.well(open, focused, status))
        .into()
}

/// Where the open colour is picked: with the mouse on the left, or typed
/// on the right. The warning takes the place of the help, so that nothing
/// on the page moves while a colour is picked.
fn picker(look: Look, form: &PillForm, own: OwnColor, hard_to_see: bool) -> Part {
    let areas = column![
        color_picker::shades(look, form.hsv, picked),
        color_picker::hues(look, form.hsv, picked),
    ];
    let field = widgets::field(
        look,
        pill_form::HEX,
        "#f4b860",
        &form.hex,
        |text| Message::Pill(Action::Typed(text)),
        Message::Pill(Action::Entered),
    );
    let (title, help) = match own {
        OwnColor::Background => (
            "Background",
            "The words, the outline and the cross follow this colour, \
             so they stay easy to read.",
        ),
        OwnColor::Bars => ("Bars", "The bars, the wave and the dots get this colour."),
    };
    let (help, colour) = if hard_to_see {
        (HARD_TO_SEE, look.error)
    } else {
        (help, look.muted)
    };
    let words = column![
        text(title).font(look.medium()),
        container(field).width(112),
        text(help).size(look::SMALL).color(colour).line_height(1.45),
    ]
    .spacing(8)
    .width(Length::Fill);
    row![areas, container(words).padding([10, 0])]
        .spacing(8)
        .into()
}

/// How much the background lets through, with a slider.
fn transparency_row(look: Look, transparency: Transparency, focused: bool) -> Part {
    let percent = transparency.percent();
    let bar = slider(0..=Transparency::MAX, percent, |percent| {
        Message::Pill(Action::Transparency(percent))
    })
    .step(pill_form::STEP)
    .width(SLIDER_WIDTH)
    .height(20)
    .style(move |_, status| look.slider(status));
    let bar = container(bar)
        .padding([1, 7])
        .style(move |_| look.ring(focused));
    let amount = text(format!("{percent}%"))
        .size(13)
        .color(look.muted)
        .width(36)
        .align_x(alignment::Horizontal::Right);
    let label = text("Transparency").width(Length::Fill);
    container(row![label, bar, amount].spacing(6).align_y(iced::Center))
        .padding([8, 12])
        .into()
}

/// One of the six places, as a part of the drawing of the screen: a small
/// pill where the real one would be.
fn place(look: Look, position: PillPosition, chosen: bool, focused: bool) -> Part {
    let mark = container(Space::new())
        .width(PLACE_MARK.width)
        .height(PLACE_MARK.height)
        .style(move |_| look.place_mark(chosen));
    let across = match position.side() {
        Side::Left => alignment::Horizontal::Left,
        Side::Centre => alignment::Horizontal::Center,
        Side::Right => alignment::Horizontal::Right,
    };
    let down = if position.is_top() {
        alignment::Vertical::Top
    } else {
        alignment::Vertical::Bottom
    };
    let mark = container(mark)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(across)
        .align_y(down);
    button(mark)
        .width(PLACE.width)
        .height(PLACE.height)
        .padding([5, 6])
        .on_press(Message::Pill(Action::Position(position)))
        .style(move |_, status| look.segment(chosen, focused, status))
        .into()
}

/// The name of the chosen place on the left, and on the right a drawing of
/// the screen with the six places to choose from.
fn position_row(look: Look, chosen: PillPosition, places: [Part; 6]) -> Part {
    let mut places = places.into_iter();
    let mut screen = column![].spacing(2);
    for _ in 0..2 {
        screen = screen.push(row(places.by_ref().take(3)).spacing(2));
    }
    let screen = container(screen).padding(3).style(move |_| look.segments());
    let name = POSITIONS
        .iter()
        .find(|(position, _)| *position == chosen)
        .map_or("", |(_, name)| name);
    let words = column![
        text("Position"),
        text(name).size(look::SMALL).color(look.muted),
    ]
    .spacing(3)
    .width(Length::Fill);
    container(row![words, screen].spacing(16).align_y(iced::Center))
        .padding([8, 12])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_explains_auto_only_while_auto_is_chosen() {
        assert!(note(PillColor::Auto).starts_with(if cfg!(windows) {
            "Auto follows Windows"
        } else if cfg!(target_os = "macos") {
            "Auto follows macOS"
        } else {
            "Auto follows your desktop"
        }));
        assert!(note(PillColor::Auto).ends_with(NEXT_TIME));
        for (color, name) in COLORS {
            if color != PillColor::Auto {
                assert_eq!(note(color), NEXT_TIME, "{name}");
            }
        }
    }
}
