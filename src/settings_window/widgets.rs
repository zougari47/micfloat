//! The parts that pages are built from.

use std::cell::Cell;

use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke};
use iced::widget::{Space, button, column, container, progress_bar, row, text, text_input};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse};

use super::Message;
use super::look::{self, Look};
use super::switch::Switch;
use crate::settings::Settings;

type Part = Element<'static, Message>;

/// A drawing that is kept until what it shows changes. Without it, every
/// frame of a moving thing elsewhere in the window would have the drawing
/// painted again.
pub struct Kept<Shown> {
    drawing: canvas::Cache,
    shown: Cell<Option<Shown>>,
}

impl<Shown> Default for Kept<Shown> {
    fn default() -> Self {
        Self {
            drawing: canvas::Cache::new(),
            shown: Cell::new(None),
        }
    }
}

impl<Shown: Copy + PartialEq> Kept<Shown> {
    /// The drawing of `shown`, which `paint` makes if it is not there yet.
    pub fn draw(
        &self,
        renderer: &Renderer,
        size: Size,
        shown: Shown,
        paint: impl FnOnce(&mut Frame),
    ) -> canvas::Geometry {
        if self.shown.get() != Some(shown) {
            self.drawing.clear();
            self.shown.set(Some(shown));
        }
        self.drawing.draw(renderer, size, paint)
    }
}

/// A page is a column of cards, each with an optional heading.
pub fn page(parts: Vec<Part>) -> Part {
    column(parts).spacing(10).width(Length::Fill).into()
}

/// The small heading over a card.
pub fn heading(look: Look, words: &'static str) -> Part {
    container(text(words).size(look::SMALL).font(look.medium()).color(look.muted))
        .padding(iced::Padding {
            top: 10.0,
            left: 6.0,
            ..iced::Padding::ZERO
        })
        .into()
}

/// A line of small text outside the cards.
pub fn line(words: impl text::IntoFragment<'static>, colour: Color) -> Part {
    container(
        text(words)
            .size(look::SMALL)
            .color(colour)
            .line_height(1.45),
    )
    .padding([2, 6])
    .into()
}

/// A soft box around rows, with a thin line between them.
pub fn card(look: Look, rows: Vec<Part>) -> Part {
    let mut parts = column![].width(Length::Fill);
    for (index, part) in rows.into_iter().enumerate() {
        if index > 0 {
            let line = container(Space::new())
                .width(Length::Fill)
                .height(1)
                .style(move |_| look.thin_line());
            parts = parts.push(container(line).padding([0, 12]));
        }
        parts = parts.push(part);
    }
    container(parts)
        .padding(5)
        .width(Length::Fill)
        .style(move |_| look.card())
        .into()
}

/// A setting that is on or off. `focused` draws the keyboard's ring.
pub fn switch_row(
    look: Look,
    label: &'static str,
    help: &'static str,
    on: bool,
    focused: bool,
    change: fn(&mut Settings),
) -> Part {
    toggle_row(look, label, help, on, focused, Message::Change(change))
}

/// The same, for a switch that does more than change a setting.
pub fn toggle_row(
    look: Look,
    label: &'static str,
    help: &'static str,
    on: bool,
    focused: bool,
    message: Message,
) -> Part {
    let words = column![
        text(label).font(look.medium()),
        text(help).size(look::SMALL).color(look.muted).line_height(1.45),
    ]
    .spacing(3)
    .width(Length::Fill);
    let switch = Switch { on, focused, look }.into_element();
    button(row![words, switch].spacing(16).align_y(iced::Center))
        .width(Length::Fill)
        .padding([10, 12])
        .on_press(message)
        .style(move |_, status| look.row(status))
        .into()
}

/// A switch on one line, for a setting whose name says it all.
pub fn switch_line(
    look: Look,
    label: &'static str,
    on: bool,
    focused: bool,
    message: Message,
) -> Part {
    let switch = Switch { on, focused, look }.into_element();
    let label = text(label).width(Length::Fill);
    button(row![label, switch].spacing(16).align_y(iced::Center))
        .width(Length::Fill)
        .padding([8, 12])
        .on_press(message)
        .style(move |_, status| look.row(status))
        .into()
}

/// One of a few things of which exactly one is chosen, with a line about
/// what choosing it means. `focused` draws the keyboard's ring.
pub fn radio_row(
    look: Look,
    label: &'static str,
    help: &'static str,
    chosen: bool,
    focused: bool,
    message: Message,
) -> Part {
    let words = column![
        text(label).font(look.medium()),
        text(help).size(look::SMALL).color(look.muted).line_height(1.45),
    ]
    .spacing(3)
    .width(Length::Fill);
    let dot = container(Space::new())
        .width(RADIO_DOT)
        .height(RADIO_DOT)
        .style(move |_| look.radio_dot(chosen));
    let mark = container(dot)
        .center(RADIO)
        .style(move |_| look.radio(chosen, focused));
    button(row![mark, words].spacing(13).align_y(iced::Center))
        .width(Length::Fill)
        .padding([10, 12])
        .on_press(message)
        .style(move |_, status| look.row(status))
        .into()
}

const RADIO: f32 = 18.0;
const RADIO_DOT: f32 = 8.0;

/// A name on the left and what it is on the right.
pub fn fact_row(look: Look, label: &'static str, fact: &'static str) -> Part {
    container(
        row![
            text(label).width(Length::Fill),
            text(fact).color(look.muted)
        ]
        .spacing(16),
    )
    .padding([11, 12])
    .into()
}

/// A few sentences with a title.
pub fn note_row(look: Look, title: &'static str, words: &'static str) -> Part {
    container(
        column![
            text(title).font(look.medium()),
            text(words).size(look::SMALL).color(look.muted).line_height(1.5),
        ]
        .spacing(4),
    )
    .padding([11, 12])
    .into()
}

/// How much a button asks to be pressed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// What the user most likely wants.
    Main,
    Plain,
    /// Destroys something.
    Danger,
}

/// A button with a word on it. `focused` draws the keyboard's ring.
pub fn action(
    look: Look,
    label: &'static str,
    role: Role,
    focused: bool,
    message: Message,
) -> Part {
    button(text(label).size(13).font(look.medium()))
        .padding([6, 14])
        .on_press(message)
        .style(move |_, status| look.action(role, focused, status))
        .into()
}

/// A quiet word that opens something.
pub fn link(look: Look, label: &'static str, focused: bool, message: Message) -> Part {
    button(text(label).size(look::SMALL))
        .padding([3, 8])
        .on_press(message)
        .style(move |_, status| look.link(focused, status))
        .into()
}

/// One line of text to type in. `on_submit` is what Enter does.
pub fn field(
    look: Look,
    id: &'static str,
    placeholder: &str,
    value: &str,
    on_input: fn(String) -> Message,
    on_submit: Message,
) -> Part {
    text_input(placeholder, value)
        .id(id)
        .on_input(on_input)
        .on_submit(on_submit)
        .padding([8, 10])
        .style(move |_, status| look.field(status))
        .into()
}

/// One line for something that not everyone may read: with `hidden`, dots
/// stand for what is typed.
pub fn secret_field(
    look: Look,
    id: &'static str,
    placeholder: &str,
    value: &str,
    hidden: bool,
    on_input: fn(String) -> Message,
) -> Part {
    text_input(placeholder, value)
        .id(id)
        .secure(hidden)
        .on_input(on_input)
        .padding([8, 10])
        .style(move |_, status| look.field(status))
        .into()
}

/// A small round button with a cross, which takes something out of a list.
pub fn remove(look: Look, focused: bool, message: Message) -> Part {
    let cross = Canvas::new(Cross(look)).width(REMOVE).height(REMOVE);
    button(cross)
        .padding(0)
        .on_press(message)
        .style(move |_, status| look.icon(focused, status))
        .into()
}

const REMOVE: f32 = 28.0;

struct Cross(Look);

impl canvas::Program<Message> for Cross {
    type State = Kept<(Look, bool)>;

    fn draw(
        &self,
        kept: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        // The cross fills the button, so this is the button's hover too.
        let hovered = cursor.is_over(bounds);
        let paint = |frame: &mut Frame| self.paint(frame, hovered);
        vec![kept.draw(renderer, bounds.size(), (self.0, hovered), paint)]
    }
}

impl Cross {
    fn paint(&self, frame: &mut Frame, hovered: bool) {
        let centre = frame.center();
        let arm = 4.0;
        let cross = Path::new(|path| {
            path.move_to(Point::new(centre.x - arm, centre.y - arm));
            path.line_to(Point::new(centre.x + arm, centre.y + arm));
            path.move_to(Point::new(centre.x + arm, centre.y - arm));
            path.line_to(Point::new(centre.x - arm, centre.y + arm));
        });
        let colour = if hovered {
            self.0.error
        } else {
            self.0.muted
        };
        let stroke = Stroke::default()
            .with_width(1.5)
            .with_color(colour)
            .with_line_cap(canvas::LineCap::Round);
        frame.stroke(&cross, stroke);
    }
}

/// A magnifying glass, the sign of a search box.
pub fn magnifier(look: Look) -> Part {
    Canvas::new(Magnifier(look))
        .width(MAGNIFIER)
        .height(MAGNIFIER)
        .into()
}

const MAGNIFIER: f32 = 16.0;

struct Magnifier(Look);

impl canvas::Program<Message> for Magnifier {
    type State = Kept<Look>;

    fn draw(
        &self,
        kept: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let paint = |frame: &mut Frame| self.paint(frame);
        vec![kept.draw(renderer, bounds.size(), self.0, paint)]
    }
}

impl Magnifier {
    fn paint(&self, frame: &mut Frame) {
        let glass = Path::circle(Point::new(6.5, 6.5), 4.75);
        let handle = Path::line(Point::new(10.25, 10.25), Point::new(14.0, 14.0));
        let stroke = Stroke::default()
            .with_width(1.5)
            .with_color(self.0.muted)
            .with_line_cap(canvas::LineCap::Round);
        frame.stroke(&glass, stroke);
        frame.stroke(&handle, stroke);
    }
}

/// The keys of a shortcut, each drawn as a key of the keyboard. The shortcut
/// is written as desktops write it, such as "Meta+M".
pub fn key_caps(look: Look, shortcut: &str) -> Part {
    let mut parts = row![].spacing(5).align_y(iced::Center);
    for (index, key) in keys_of(shortcut).into_iter().enumerate() {
        if index > 0 {
            parts = parts.push(text("+").size(look::SMALL).color(look.faint));
        }
        let name = text(key.to_owned()).size(look::SMALL).font(look.medium());
        parts = parts.push(
            container(name)
                .padding([3, 9])
                .style(move |_| look.key_cap()),
        );
    }
    parts.into()
}

/// The names of the keys in a shortcut: "Meta" and "M" in "Meta+M". Where
/// the desktop gives several shortcuts, these are the keys of the first.
fn keys_of(shortcut: &str) -> Vec<&str> {
    let shortcut = shortcut.split(", ").next().unwrap_or_default();
    let mut keys = Vec::new();
    let mut start = 0;
    for (place, character) in shortcut.char_indices() {
        // A plus sign with no name before it is the plus key itself.
        if character == '+' && place > start {
            keys.push(&shortcut[start..place]);
            start = place + 1;
        }
    }
    if start < shortcut.len() {
        keys.push(&shortcut[start..]);
    }
    keys
}

/// One of a few things to choose from.
pub struct Choice {
    pub label: &'static str,
    pub chosen: bool,
    /// Draws the keyboard's ring.
    pub focused: bool,
    pub message: Message,
}

/// A few choices side by side, of which one is chosen. Narrower when there
/// is little room.
pub fn segmented(look: Look, choices: Vec<Choice>) -> Part {
    segmented_of(look, choices, SEGMENT_WIDTH)
}

/// The same, for choices with longer names: each gets `segment_width`.
pub fn segmented_of(look: Look, choices: Vec<Choice>, segment_width: f32) -> Part {
    let width = segment_width * choices.len() as f32;
    let mut parts = row![].spacing(2);
    for choice in choices {
        let Choice {
            chosen, focused, ..
        } = choice;
        let label = text(choice.label)
            .size(13)
            .font(if chosen { look.medium() } else { look.font })
            .width(Length::Fill)
            .center();
        parts = parts.push(
            button(label)
                .width(Length::Fill)
                .padding([5, 4])
                .on_press(choice.message)
                .style(move |_, status| look.segment(chosen, focused, status)),
        );
    }
    container(parts)
        .padding(3)
        .max_width(width)
        .style(move |_| look.segments())
        .into()
}

const SEGMENT_WIDTH: f32 = 78.0;

/// A small label that tells the state of something.
pub fn badge(look: Look, words: &'static str) -> Part {
    container(text(words).size(11.5).font(look.medium()))
        .padding([2, 8])
        .style(move |_| look.badge())
        .into()
}

/// A bar that fills from the left. `done` is from 0 to 1.
pub fn progress(look: Look, done: f32) -> Part {
    progress_bar(0.0..=1.0, done)
        .girth(6)
        .style(move |_| look.progress())
        .into()
}

/// The pill with its bars, small, as the sign of the app.
pub fn mark(look: Look) -> Part {
    Canvas::new(Mark(look))
        .width(MARK.width)
        .height(MARK.height)
        .into()
}

const MARK: Size = Size::new(34.0, 20.0);
const MARK_BARS: [f32; 5] = [4.0, 8.0, 11.0, 6.0, 3.0];

struct Mark(Look);

impl canvas::Program<Message> for Mark {
    type State = Kept<Look>;

    fn draw(
        &self,
        kept: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let paint = |frame: &mut Frame| self.paint(frame);
        vec![kept.draw(renderer, bounds.size(), self.0, paint)]
    }
}

impl Mark {
    fn paint(&self, frame: &mut Frame) {
        let pill = Path::rounded_rectangle(Point::ORIGIN, MARK, (MARK.height / 2.0).into());
        frame.fill(&pill, self.0.ink);
        let (width, step) = (2.0, 4.0);
        let left = (MARK.width - (4.0 * step + width)) / 2.0;
        for (index, height) in MARK_BARS.into_iter().enumerate() {
            let bar = Path::rounded_rectangle(
                Point::new(left + index as f32 * step, (MARK.height - height) / 2.0),
                Size::new(width, height),
                (width / 2.0).into(),
            );
            frame.fill(&bar, self.0.window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::keys_of;

    #[test]
    fn a_shortcut_is_cut_into_its_keys() {
        assert_eq!(keys_of("Meta+M"), ["Meta", "M"]);
        assert_eq!(keys_of("Ctrl+Alt+Space"), ["Ctrl", "Alt", "Space"]);
        assert_eq!(keys_of("F9"), ["F9"]);
        assert_eq!(keys_of("Meta+Page Up"), ["Meta", "Page Up"]);
        // The plus key, alone and in a shortcut.
        assert_eq!(keys_of("+"), ["+"]);
        assert_eq!(keys_of("Ctrl++"), ["Ctrl", "+"]);
        // Two shortcuts for the same thing.
        assert_eq!(keys_of("Meta+M, Ctrl+F9"), ["Meta", "M"]);
        assert!(keys_of("").is_empty());
    }
}
