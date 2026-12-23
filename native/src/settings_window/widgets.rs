//! The parts that pages are built from.

use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke};
use iced::widget::{Space, button, column, container, progress_bar, row, text, text_input};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse};

use super::Message;
use super::look::{self, Look};
use super::switch::Switch;
use crate::settings::Settings;

type Part = Element<'static, Message>;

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
        .on_press(Message::Change(change))
        .style(move |_, status| look.row(status))
        .into()
}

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
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let centre = frame.center();
        let arm = 4.0;
        let cross = Path::new(|path| {
            path.move_to(Point::new(centre.x - arm, centre.y - arm));
            path.line_to(Point::new(centre.x + arm, centre.y + arm));
            path.move_to(Point::new(centre.x + arm, centre.y - arm));
            path.line_to(Point::new(centre.x - arm, centre.y + arm));
        });
        // The cross fills the button, so this is the button's hover too.
        let colour = if cursor.is_over(bounds) {
            self.0.error
        } else {
            self.0.muted
        };
        let stroke = Stroke::default()
            .with_width(1.5)
            .with_color(colour)
            .with_line_cap(canvas::LineCap::Round);
        frame.stroke(&cross, stroke);
        vec![frame.into_geometry()]
    }
}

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
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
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
        vec![frame.into_geometry()]
    }
}
