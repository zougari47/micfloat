//! The pill as it will look, drawn on the Pill page, and the round colour
//! samples. Both use the pill's own colours and drawing.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke, path};
use iced::{
    Color, Element, Event, Length, Point, Radians, Rectangle, Renderer, Size, Theme, Vector, mouse,
    window,
};

use super::look::{Look, ROW_RADIUS};
use super::widgets::Kept;
use crate::meter::{Bars, Level, Motion};
use crate::pill_look::{self, Content, Palette, Pointer};
use crate::settings::{Pill, PillColor, PillPosition};

/// Slower than the real pill: it only has to look alive.
const FRAME: Duration = Duration::from_millis(50);

/// How far the pill of the preview is from the edge of its piece of desktop.
const MARGIN: f32 = 14.0;
/// The height of that piece: the large pill and some room to move in.
const DESKTOP_HEIGHT: f32 = 100.0;

/// A piece of desktop with the pill on it: in its real size, at the top or
/// the bottom as chosen, with bars that move as if someone talked.
pub fn preview<Message: 'static>(look: Look, pill: Pill) -> Element<'static, Message> {
    let preview = Preview {
        pill: pill_look::Look::new(pill, look.dark),
        position: pill.position,
        desktop: look.desktop,
    };
    Canvas::new(preview)
        .width(Length::Fill)
        .height(DESKTOP_HEIGHT)
        .into()
}

struct Preview {
    pill: pill_look::Look,
    position: PillPosition,
    desktop: Color,
}

#[derive(Default)]
struct Animation {
    bars: Bars,
    last_frame: Option<Instant>,
    /// The window is not the one in use, so nobody is looking.
    paused: bool,
}

impl<Message> canvas::Program<Message> for Preview {
    type State = Animation;

    fn update(
        &self,
        animation: &mut Animation,
        event: &Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                if animation.paused {
                    animation.last_frame = None;
                    return None;
                }
                let elapsed = animation
                    .last_frame
                    .map_or(Duration::ZERO, |last| now.duration_since(last));
                animation.last_frame = Some(*now);
                // The made-up voice needs no mic.
                animation
                    .bars
                    .advance(elapsed, Motion::Demo, &Level::default());
                Some(canvas::Action::request_redraw_at(*now + FRAME))
            }
            Event::Window(window::Event::Unfocused) => {
                animation.paused = true;
                None
            }
            Event::Window(window::Event::Focused) => {
                animation.paused = false;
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
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        // The desktop is painted here too, with every frame. The renderer
        // paints again only where the shapes of this frame and of the one
        // before lie, so this is what wipes out a pill that was bigger or
        // somewhere else.
        let desktop = Path::rounded_rectangle(Point::ORIGIN, bounds.size(), ROW_RADIUS.into());
        frame.fill(&desktop, self.desktop);

        let pill = self.pill.size();
        let top = if self.position.is_top() {
            MARGIN
        } else {
            bounds.height - MARGIN - pill.height
        };
        // On whole pixels of the window, or the pill would look soft.
        let left = (bounds.x + (bounds.width - pill.width) / 2.0).round() - bounds.x;
        let top = (bounds.y + top).round() - bounds.y;
        frame.translate(Vector::new(left, top));
        let content = Content::Bars {
            bars: &animation.bars,
            live: true,
        };
        self.pill.draw(&mut frame, pill, content, Pointer::Away);
        vec![frame.into_geometry()]
    }
}

/// A round sample of a colour of the pill, with a few bars in it. Auto shows
/// both of its colours, half and half. It only draws: the button around it
/// takes the click.
pub fn swatch<Message: 'static>(
    look: Look,
    color: PillColor,
    chosen: bool,
    focused: bool,
) -> Element<'static, Message> {
    let swatch = Swatch {
        look,
        color,
        chosen,
        focused,
    };
    Canvas::new(swatch)
        .width(SWATCH.width)
        .height(SWATCH.height)
        .into()
}

const SWATCH: Size = Size::new(38.0, 38.0);
const DISC_RADIUS: f32 = 13.0;
const SWATCH_BARS: [f32; 4] = [5.0, 10.0, 8.0, 4.0];

#[derive(Clone, Copy, PartialEq)]
struct Swatch {
    look: Look,
    color: PillColor,
    chosen: bool,
    focused: bool,
}

impl<Message> canvas::Program<Message> for Swatch {
    /// Kept, or the moving preview would have every swatch painted again
    /// for each of its frames.
    type State = Kept<(Swatch, bool)>;

    fn draw(
        &self,
        kept: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let hovered = cursor.is_over(bounds);
        let paint = |frame: &mut Frame| self.paint(frame, hovered);
        vec![kept.draw(renderer, bounds.size(), (*self, hovered), paint)]
    }
}

impl Swatch {
    fn paint(&self, frame: &mut Frame, hovered: bool) {
        let centre = frame.center();
        // The left and the right half, which differ only for Auto.
        let pill = Pill {
            color: self.color,
            ..Pill::default()
        };
        let halves = [Palette::of(&pill, false), Palette::of(&pill, true)];

        for (palette, start) in halves.iter().zip([0.5 * PI, -0.5 * PI]) {
            let half = Path::new(|path| {
                path.arc(path::Arc {
                    center: centre,
                    radius: DISC_RADIUS,
                    start_angle: Radians(start),
                    end_angle: Radians(start + PI),
                });
                path.close();
            });
            frame.fill(&half, palette.background);
        }
        for (palette, start) in halves.iter().zip([0.5 * PI, -0.5 * PI]) {
            let edge = Path::new(|path| {
                path.arc(path::Arc {
                    center: centre,
                    radius: DISC_RADIUS,
                    start_angle: Radians(start),
                    end_angle: Radians(start + PI),
                });
            });
            let stroke = Stroke::default()
                .with_width(1.5)
                .with_color(palette.outline);
            frame.stroke(&edge, stroke);
        }

        let (width, step) = (2.0, 4.0);
        let left = centre.x - (3.0 * step + width) / 2.0;
        for (index, height) in SWATCH_BARS.into_iter().enumerate() {
            let bar = Path::rounded_rectangle(
                Point::new(left + index as f32 * step, centre.y - height / 2.0),
                Size::new(width, height),
                (width / 2.0).into(),
            );
            frame.fill(&bar, halves[index / 2].ink);
        }

        let ring = if self.focused {
            Some(self.look.focus)
        } else if self.chosen {
            Some(self.look.ink)
        } else if hovered {
            Some(self.look.switch_off)
        } else {
            None
        };
        if let Some(colour) = ring {
            let ring = Path::circle(centre, DISC_RADIUS + 4.0);
            frame.stroke(&ring, Stroke::default().with_width(2.0).with_color(colour));
        }
    }
}
