//! The pill: a small layer-shell surface that never takes keyboard focus.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::UnboundedReceiver;
use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke, Text};
use iced::{
    Color, Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Task, Theme,
    alignment, mouse, window,
};
use iced_layershell::actions::LayerShellCustomActionWithId;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings};

use super::color_scheme;
use crate::meter::{BARS, Bars, Level, Motion};
use crate::timing;

const WIDTH: f32 = 160.0;
const HEIGHT: f32 = 44.0;
const BOTTOM_MARGIN: i32 = 24;
const FRAME: Duration = Duration::from_millis(33);

const BAR_WIDTH: f32 = 3.0;
const BAR_STEP: f32 = 7.0;
const BAR_MAX_HEIGHT: f32 = 26.0;
/// The part of the pill, on the right, that cancels when clicked.
const CANCEL_WIDTH: f32 = 26.0;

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

/// Shows the pill until it is told to close or the user cancels.
/// Returns true if the user cancelled. `on_finish` is called when the user
/// clicks the bars. Must run on the main thread.
pub fn run(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    on_finish: impl Fn() + 'static,
) -> Result<bool, iced_layershell::Error> {
    iced_layershell::disable_clipboard();

    let palette = if color_scheme::is_dark() {
        Palette::DARK
    } else {
        Palette::LIGHT
    };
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
                palette,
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
                anchor: Anchor::Bottom,
                layer: Layer::Overlay,
                // Reserve no space, but stay above panels that do.
                exclusive_zone: 0,
                size: Some((WIDTH as u32, HEIGHT as u32)),
                margin: (0, 0, BOTTOM_MARGIN, 0),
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
    palette: Palette,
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
        if position.x >= bounds.width - CANCEL_WIDTH {
            Some(Target::Cancel)
        } else {
            // The bars do nothing once the recording is over.
            matches!(self.view, View::Starting | View::Listening).then_some(Target::Finish)
        }
    }

    fn draw_bars(&self, frame: &mut Frame, bars: &Bars) {
        let middle = frame.height() / 2.0;
        let width = (BARS - 1) as f32 * BAR_STEP + BAR_WIDTH;
        let left = (frame.width() - width) / 2.0;
        // Full ink tells the user that the mic is really live.
        let colour = match self.view {
            View::Starting => self.palette.muted,
            _ => self.palette.ink,
        };
        for (i, height) in bars.heights().iter().enumerate() {
            let height = (height * BAR_MAX_HEIGHT).max(BAR_WIDTH);
            let bar = Path::rounded_rectangle(
                Point::new(left + i as f32 * BAR_STEP, middle - height / 2.0),
                Size::new(BAR_WIDTH, height),
                (BAR_WIDTH / 2.0).into(),
            );
            frame.fill(&bar, colour);
        }
    }

    fn draw_cancel(&self, frame: &mut Frame, hovered: bool) {
        let centre = Point::new(
            frame.width() - CANCEL_WIDTH / 2.0 - 4.0,
            frame.height() / 2.0,
        );
        let mut colour = self.palette.muted;
        if hovered {
            frame.fill(&Path::circle(centre, 9.0), self.palette.hover);
            colour = self.palette.error;
        }
        let arm = 3.5;
        let cross = Path::new(|path| {
            path.move_to(Point::new(centre.x - arm, centre.y - arm));
            path.line_to(Point::new(centre.x + arm, centre.y + arm));
            path.move_to(Point::new(centre.x + arm, centre.y - arm));
            path.line_to(Point::new(centre.x - arm, centre.y + arm));
        });
        let stroke = Stroke::default()
            .with_width(1.5)
            .with_color(colour)
            .with_line_cap(canvas::LineCap::Round);
        frame.stroke(&cross, stroke);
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

        let outline = 2.0;
        let shape = Path::rounded_rectangle(
            Point::new(outline / 2.0, outline / 2.0),
            Size::new(bounds.width - outline, bounds.height - outline),
            ((bounds.height - outline) / 2.0).into(),
        );
        frame.fill(&shape, self.palette.background);
        let stroke = Stroke::default()
            .with_width(outline)
            .with_color(self.palette.outline);
        frame.stroke(&shape, stroke);

        let target = self.target(bounds, cursor);
        if target == Some(Target::Finish) {
            let inset = 5.0;
            let height = bounds.height - 2.0 * inset;
            let area = Path::rounded_rectangle(
                Point::new(inset, inset),
                Size::new(bounds.width - 2.0 * inset, height),
                (height / 2.0).into(),
            );
            frame.fill(&area, self.palette.hover);
        }

        let words = match self.view {
            View::Notice(notice) => Some((notice, self.palette.ink)),
            View::Failed(reason) => Some((reason, self.palette.error)),
            _ => None,
        };
        if let Some((words, color)) = words {
            frame.fill_text(Text {
                content: words.into(),
                position: frame.center(),
                color,
                size: Pixels(13.0),
                align_x: alignment::Horizontal::Center.into(),
                align_y: alignment::Vertical::Center,
                ..Text::default()
            });
        } else {
            self.draw_bars(&mut frame, &animation.bars);
        }
        if cursor.is_over(bounds) {
            self.draw_cancel(&mut frame, target == Some(Target::Cancel));
        }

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

#[derive(Clone, Copy)]
struct Palette {
    background: Color,
    outline: Color,
    ink: Color,
    muted: Color,
    hover: Color,
    error: Color,
}

impl Palette {
    const LIGHT: Self = Self {
        background: Color::from_rgb8(0xfb, 0xf5, 0xe6),
        outline: Color::from_rgb8(0x2b, 0x27, 0x22),
        ink: Color::from_rgb8(0x2b, 0x27, 0x22),
        muted: Color::from_rgb8(0x8a, 0x82, 0x75),
        hover: Color::from_rgb8(0xea, 0xe1, 0xcc),
        error: Color::from_rgb8(0xc0, 0x2b, 0x2b),
    };

    const DARK: Self = Self {
        background: Color::from_rgb8(0x24, 0x22, 0x20),
        outline: Color::from_rgb8(0x5a, 0x54, 0x4b),
        ink: Color::from_rgb8(0xfb, 0xf5, 0xe6),
        muted: Color::from_rgb8(0x9c, 0x94, 0x86),
        hover: Color::from_rgb8(0x3a, 0x36, 0x32),
        error: Color::from_rgb8(0xff, 0x7b, 0x72),
    };
}
