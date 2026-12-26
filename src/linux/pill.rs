//! The pill: a small surface that never takes keyboard focus. How it moves
//! is worked out in `pill_motion` and drawn by `pill_look`: this only makes
//! the surface, tells them the time, and takes the clicks.
//!
//! Here the surface is a layer-shell one. On a desktop without layer-shell
//! it is an X11 window, made in `x11::pill`, which shares with this file
//! what a click means.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedReceiver;
use iced::widget::canvas::{self, Canvas, Frame};
use iced::{
    Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Task, Theme, Vector, mouse,
    window,
};
use iced_layershell::actions::{
    ActionCallback, LayerShellCustomAction, LayerShellCustomActionWithId,
};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings};

use super::{color_scheme, desktop, x11};
use crate::meter::Level;
use crate::pill_look::{self, Look, Pointer};
use crate::pill_motion::{Motion, Update, Voice};
use crate::settings::{self, PillColor, PillPosition, Side};
use crate::timing;

/// Shows the pill, looking as the user chose, until it is told to close or
/// the user cancels. Returns true if the user cancelled. `on_finish` is
/// called when the user clicks the bars, and `on_cancel` at the click that
/// cancels, which can be a moment before the pill is gone. Must run on the
/// main thread.
pub fn run(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn() + 'static,
    on_cancel: impl Fn() + 'static,
) -> Result<bool, String> {
    super::fonts::only_the_pills();
    if desktop::current()?.shows_through_x11() {
        return x11::pill::run(updates, level, chosen, on_finish, on_cancel);
    }
    on_layer_shell(updates, level, chosen, on_finish, on_cancel).map_err(|error| error.to_string())
}

/// What a click does at a place of the pill, counted from its top left
/// corner. Nothing outside the pill, and nothing in a pill that is on its
/// way out.
pub(super) fn target_at(look: &Look, motion: &Motion, pill: Size, at: Point) -> Option<Target> {
    if !Rectangle::with_size(pill).contains(at) || !motion.stays() {
        // A pill that shrinks away is done with clicks.
        None
    } else if look.is_on_cancel(at.x, pill) {
        Some(Target::Cancel)
    } else {
        // The bars do nothing once the recording is over.
        motion.takes_finish().then_some(Target::Finish)
    }
}

/// How the pill is drawn for a pointer at that place. Nothing as the place
/// means that the pointer is somewhere else.
pub(super) fn pointer_at(look: &Look, motion: &Motion, pill: Size, at: Option<Point>) -> Pointer {
    let Some(at) = at else {
        return Pointer::Away;
    };
    match target_at(look, motion, pill, at) {
        Some(Target::Finish) => Pointer::OnBars,
        Some(Target::Cancel) => Pointer::OnCancel,
        None if Rectangle::with_size(pill).contains(at) => Pointer::Over,
        None => Pointer::Away,
    }
}

/// The pill as a layer-shell surface.
fn on_layer_shell(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn() + 'static,
    on_cancel: impl Fn() + 'static,
) -> Result<bool, iced_layershell::Error> {
    iced_layershell::disable_clipboard();

    // Only Auto has to know what the desktop looks like.
    let dark = chosen.color == PillColor::Auto && color_scheme::is_dark();
    let look = Look::new(chosen, dark);
    let size = look.size();
    // A pill that moves smoothly gets a surface with room around it.
    let smooth = chosen.smooth_animations;
    let room = if smooth { look.room() } else { 0.0 };
    let (anchor, margin) = place(chosen.position, room as i32);
    let cancelled = Arc::new(Mutex::new(false));
    let updates = Mutex::new(Some(updates));
    let on_finish: Rc<dyn Fn()> = Rc::new(on_finish);
    let on_cancel: Rc<dyn Fn()> = Rc::new(on_cancel);
    let boot = {
        let cancelled = cancelled.clone();
        move || {
            let updates = updates.lock().unwrap().take();
            let pill = Pill {
                motion: RefCell::new(Motion::new(smooth)),
                level: level.clone(),
                look,
                room,
                cancelled: cancelled.clone(),
                on_finish: on_finish.clone(),
                on_cancel: on_cancel.clone(),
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
                size: Some((
                    (size.width + 2.0 * room) as u32,
                    (size.height + 2.0 * room) as u32,
                )),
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

/// The edges of the screen that hold the pill, and how far its surface
/// stays from the top, the right, the bottom and the left one. Held by one
/// edge only, the pill is in the middle of it. `room` is what the surface
/// has around the pill: it is taken from the gap, so the pill is in the
/// same place with it and without.
fn place(position: PillPosition, room: i32) -> (Anchor, (i32, i32, i32, i32)) {
    let gap = pill_look::MARGIN - room;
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
    /// The pill has shrunk away.
    Gone,
    /// Only this part of the surface takes clicks: its left, its top, its
    /// width and its height.
    TakeClicks(i32, i32, i32, i32),
}

/// The pill never moves or resizes. Its only layer-shell action tells which
/// part of the surface is the pill: a click on the room around it goes to
/// the window below.
impl TryInto<LayerShellCustomActionWithId> for Message {
    type Error = Self;

    fn try_into(self) -> Result<LayerShellCustomActionWithId, Self> {
        let Self::TakeClicks(x, y, width, height) = self else {
            return Err(self);
        };
        let pill = ActionCallback::new(move |region| region.add(x, y, width, height));
        Ok(LayerShellCustomActionWithId::new(
            None,
            LayerShellCustomAction::SetInputRegion(pill),
        ))
    }
}

struct Pill {
    /// Changed by what the pill is told, and by the time that the frames
    /// tell, which only the drawing gets to know.
    motion: RefCell<Motion>,
    level: Arc<Level>,
    look: Look,
    /// What the surface has around the pill on every side: nothing for a
    /// pill that does not move smoothly.
    room: f32,
    cancelled: Arc<Mutex<bool>>,
    on_finish: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
}

/// The two parts of the pill that can be clicked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Target {
    Finish,
    Cancel,
}

impl Pill {
    fn update(&mut self, message: Message) -> Task<Message> {
        let motion = self.motion.get_mut();
        match message {
            Message::Update(update) => motion.update(update),
            Message::Finish => (self.on_finish)(),
            Message::Cancel => {
                *self.cancelled.lock().unwrap() = true;
                (self.on_cancel)();
                motion.leave();
            }
            Message::Gone | Message::TakeClicks(..) => {}
        }
        // At once for a pill that does not move, and else when it has
        // shrunk away.
        if motion.is_gone() {
            return iced::exit();
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        Canvas::new(self)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Where the pill is on its surface.
    fn pill(&self, bounds: Rectangle) -> Rectangle {
        bounds.shrink(self.room)
    }

    fn target(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Target> {
        let pill = self.pill(bounds);
        let position = cursor.position_in(pill)?;
        target_at(&self.look, &self.motion.borrow(), pill.size(), position)
    }
}

#[derive(Default)]
struct Frames {
    last: Option<Instant>,
    count: u32,
}

impl canvas::Program<Message> for Pill {
    type State = Frames;

    fn update(
        &self,
        frames: &mut Frames,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                let elapsed = frames
                    .last
                    .map_or(Duration::ZERO, |last| now.duration_since(last));
                frames.last = Some(*now);
                let mut motion = self.motion.borrow_mut();
                motion.advance(elapsed, Voice::Mic(&self.level));

                frames.count = frames.count.saturating_add(1);
                match frames.count {
                    1 => {
                        timing::mark("first frame drawing");
                        // The next redraw waits for the compositor's frame
                        // callback, which tells that this one was presented.
                        if self.room == 0.0 {
                            return Some(canvas::Action::request_redraw());
                        }
                        // A message is followed by a redraw in the same
                        // way, and this one can only be taken now that
                        // the surface is there.
                        let pill = self.pill(Rectangle::with_size(bounds.size()));
                        let clicks = Message::TakeClicks(
                            pill.x as i32,
                            pill.y as i32,
                            pill.width as i32,
                            pill.height as i32,
                        );
                        return Some(canvas::Action::publish(clicks));
                    }
                    2 => timing::mark("first frame presented"),
                    _ => {}
                }
                if motion.is_gone() {
                    return Some(canvas::Action::publish(Message::Gone));
                }
                let pause = motion.pause()?;
                Some(canvas::Action::request_redraw_at(*now + pause))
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
        _frames: &Frames,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let pill = self.pill(bounds);
        let motion = self.motion.borrow();
        let pointer = pointer_at(&self.look, &motion, pill.size(), cursor.position_in(pill));
        if self.room != 0.0 {
            frame.translate(Vector::new(self.room, self.room));
        }
        self.look
            .draw_motion(&mut frame, pill.size(), &motion, pointer);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _frames: &Frames,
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
            place(PillPosition::Bottom, 0),
            (Anchor::Bottom, (0, 0, gap, 0))
        );
        assert_eq!(place(PillPosition::Top, 0), (Anchor::Top, (gap, 0, 0, 0)));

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
            assert_eq!(place(position, 0), (anchor, margin), "{position:?}");
        }
    }

    #[test]
    fn the_room_around_a_pill_that_moves_is_taken_from_the_gap() {
        let gap = pill_look::MARGIN;
        let places = [
            PillPosition::BottomLeft,
            PillPosition::Bottom,
            PillPosition::BottomRight,
            PillPosition::TopLeft,
            PillPosition::Top,
            PillPosition::TopRight,
        ];
        for position in places {
            let (edges, plain) = place(position, 0);
            for room in [6, 8, 10] {
                let (with_room, margin) = place(position, room);
                assert_eq!(with_room, edges, "{position:?}");
                // The surface is `room` nearer to each edge that holds it,
                // and the pill starts `room` inside the surface.
                let nearer = |with: i32, without: i32| match without {
                    0 => with == 0,
                    _ => with + room == without && without == gap,
                };
                assert!(nearer(margin.0, plain.0), "{position:?}");
                assert!(nearer(margin.1, plain.1), "{position:?}");
                assert!(nearer(margin.2, plain.2), "{position:?}");
                assert!(nearer(margin.3, plain.3), "{position:?}");
            }
        }
    }
}
