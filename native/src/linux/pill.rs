//! The pill: a small layer-shell surface that never takes keyboard focus.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedReceiver;
use iced::widget::canvas::{self, Canvas, Frame};
use iced::{Color, Element, Event, Length, Rectangle, Renderer, Task, Theme, mouse, window};
use iced_layershell::actions::LayerShellCustomActionWithId;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings};

use super::color_scheme;
use crate::meter::{Bars, Level, Motion};
use crate::pill_look::{self, Content, Look, Pointer};
use crate::settings::{self, PillColor, PillPosition, Side};
use crate::timing;

const FRAME: Duration = Duration::from_millis(33);

/// What the pill is told to show.
#[derive(Debug, Clone)]
pub enum Update {
    Listening,
    Transcribing,
    /// A few words that are not an error.
    Notice(&'static str),
    Failed(&'static str),
    Close,
}

/// Shows the pill, looking as the user chose, until it is told to close or
/// the user cancels. Returns true if the user cancelled. `on_finish` is
/// called when the user clicks the bars. Must run on the main thread.
pub fn run(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn() + 'static,
) -> Result<bool, iced_layershell::Error> {
    iced_layershell::disable_clipboard();

    // Only Auto has to know what the desktop looks like.
    let dark = chosen.color == PillColor::Auto && color_scheme::is_dark();
    let look = Look::new(chosen, dark);
    let size = look.size();
    let (anchor, margin) = place(chosen.position);
    let cancelled = Arc::new(Mutex::new(false));
    let updates = Mutex::new(Some(updates));
    let on_finish: Rc<dyn Fn()> = Rc::new(on_finish);
    let boot = {
        let cancelled = cancelled.clone();
        move || {
            let updates = updates.lock().unwrap().take();
            let pill = Pill {
                view: View::Starting,
                level: level.clone(),
                look,
                cancelled: cancelled.clone(),
                on_finish: on_finish.clone(),
            };
            let task = updates.map_or_else(Task::none, |updates| {
                Task::stream(updates).map(Message::Update)
            });
            (pill, task)
        }
    };

    iced_layershell::application(boot, "micfloat", Pill::update, Pill::view)
        .style(|_, _| iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: Color::BLACK,
        })
        .settings(Settings {
            layer_settings: LayerShellSettings {
                anchor,
                layer: Layer::Overlay,
                // Reserve no space, but stay above panels that do.
                exclusive_zone: 0,
                size: Some((size.width as u32, size.height as u32)),
                margin,
                keyboard_interactivity: KeyboardInteractivity::None,
                ..Default::default()
            },
            antialiasing: true,
            ..Default::default()
        })
        .run()?;

    let cancelled = *cancelled.lock().unwrap();
    Ok(cancelled)
}

/// The edges of the screen that hold the pill, and how far it stays from the
/// top, the right, the bottom and the left one. Held by one edge only, the
/// pill is in the middle of it.
fn place(position: PillPosition) -> (Anchor, (i32, i32, i32, i32)) {
    let gap = pill_look::MARGIN;
    let (edge, top, bottom) = if position.is_top() {
        (Anchor::Top, gap, 0)
    } else {
        (Anchor::Bottom, 0, gap)
    };
    match position.side() {
        Side::Left => (edge | Anchor::Left, (top, 0, bottom, gap)),
        Side::Centre => (edge, (top, 0, bottom, 0)),
        Side::Right => (edge | Anchor::Right, (top, gap, bottom, 0)),
    }
}

#[derive(Debug, Clone)]
enum Message {
    Update(Update),
    Finish,
    Cancel,
}

/// The pill never moves or resizes, so no message is a layer-shell action.
impl TryInto<LayerShellCustomActionWithId> for Message {
    type Error = Self;

    fn try_into(self) -> Result<LayerShellCustomActionWithId, Self> {
        Err(self)
    }
}

enum View {
    Starting,
    Listening,
    Transcribing,
    Notice(&'static str),
    Failed(&'static str),
}

struct Pill {
    view: View,
    level: Arc<Level>,
    look: Look,
    cancelled: Arc<Mutex<bool>>,
    on_finish: Rc<dyn Fn()>,
}

/// The two parts of the pill that can be clicked.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Finish,
    Cancel,
}

impl Pill {
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Update(Update::Listening) => self.view = View::Listening,
            Message::Update(Update::Transcribing) => self.view = View::Transcribing,
            Message::Update(Update::Notice(notice)) => self.view = View::Notice(notice),
            Message::Update(Update::Failed(reason)) => self.view = View::Failed(reason),
            Message::Update(Update::Close) => return iced::exit(),
            Message::Finish => (self.on_finish)(),
            Message::Cancel => {
                *self.cancelled.lock().unwrap() = true;
                return iced::exit();
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        Canvas::new(self)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn target(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Target> {
        let position = cursor.position_in(bounds)?;
        if self.look.is_on_cancel(position.x, bounds.size()) {
            Some(Target::Cancel)
        } else {
            // The bars do nothing once the recording is over.
            matches!(self.view, View::Starting | View::Listening).then_some(Target::Finish)
        }
    }
}

#[derive(Default)]
struct Animation {
    bars: Bars,
    last_frame: Option<Instant>,
    frames: u32,
}

impl canvas::Program<Message> for Pill {
    type State = Animation;

    fn update(
        &self,
        animation: &mut Animation,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                let elapsed = animation
                    .last_frame
                    .map_or(Duration::ZERO, |last| now.duration_since(last));
                animation.last_frame = Some(*now);
                let motion = match self.view {
                    View::Listening => Motion::Voice,
                    View::Transcribing => Motion::Pulse,
                    View::Starting | View::Notice(_) | View::Failed(_) => Motion::Rest,
                };
                animation.bars.advance(elapsed, motion, &self.level);

                animation.frames = animation.frames.saturating_add(1);
                match animation.frames {
                    1 => {
                        timing::mark("first frame drawing");
                        // The next redraw waits for the compositor's frame
                        // callback, which tells that this one was presented.
                        return Some(canvas::Action::request_redraw());
                    }
                    2 => timing::mark("first frame presented"),
                    _ => {}
                }
                match self.view {
                    View::Notice(_) | View::Failed(_) => None,
                    _ => Some(canvas::Action::request_redraw_at(*now + FRAME)),
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let message = match self.target(bounds, cursor)? {
                    Target::Finish => Message::Finish,
                    Target::Cancel => Message::Cancel,
                };
                Some(canvas::Action::publish(message).and_capture())
            }
            // Shows and hides the cross while nothing is animated.
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        animation: &Animation,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let content = match self.view {
            View::Notice(notice) => Content::Notice(notice),
            View::Failed(reason) => Content::Failed(reason),
            View::Starting => Content::Bars {
                bars: &animation.bars,
                live: false,
            },
            View::Listening | View::Transcribing => Content::Bars {
                bars: &animation.bars,
                live: true,
            },
        };
        let pointer = match self.target(bounds, cursor) {
            Some(Target::Finish) => Pointer::OnBars,
            Some(Target::Cancel) => Pointer::OnCancel,
            None if cursor.is_over(bounds) => Pointer::Over,
            None => Pointer::Away,
        };
        self.look.draw(&mut frame, bounds.size(), content, pointer);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _animation: &Animation,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.target(bounds, cursor).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_places_are_held_as_before_and_the_corners_by_two_edges() {
        let gap = pill_look::MARGIN;
        // What the version with two places did.
        assert_eq!(
            place(PillPosition::Bottom),
            (Anchor::Bottom, (0, 0, gap, 0))
        );
        assert_eq!(place(PillPosition::Top), (Anchor::Top, (gap, 0, 0, 0)));

        let corners = [
            (
                PillPosition::BottomLeft,
                Anchor::Bottom | Anchor::Left,
                (0, 0, gap, gap),
            ),
            (
                PillPosition::BottomRight,
                Anchor::Bottom | Anchor::Right,
                (0, gap, gap, 0),
            ),
            (
                PillPosition::TopLeft,
                Anchor::Top | Anchor::Left,
                (gap, 0, 0, gap),
            ),
            (
                PillPosition::TopRight,
                Anchor::Top | Anchor::Right,
                (gap, gap, 0, 0),
            ),
        ];
        for (position, anchor, margin) in corners {
            assert_eq!(place(position), (anchor, margin), "{position:?}");
        }
    }
}
