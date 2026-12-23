//! The pill as it will look and move, drawn on the Pill page, and the round
//! colour samples. Both use the pill's own colours and drawing.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke, path};
use iced::{
    Color, Element, Event, Length, Point, Radians, Rectangle, Renderer, Size, Theme, Vector, mouse,
    window,
};

use super::color_picker::Hsv;
use super::look::{Look, ROW_RADIUS};
use super::widgets::Kept;
use crate::pill_look::{self, Palette, Pointer};
use crate::pill_motion::{QUICK, Tour};
use crate::settings::{Pill, PillColor, PillPosition, Side};

/// Slower than the real pill: it only has to look alive. While the pill
/// changes from one look to another it gets the frames of the real one.
const FRAME: Duration = Duration::from_millis(50);

/// How far the pill of the preview is from the edge of its piece of desktop.
const MARGIN: f32 = 14.0;
/// The height of that piece: the large pill and some room to move in.
const DESKTOP_HEIGHT: f32 = 100.0;

/// The lines of the page on that desktop: how thick, how far apart, and how
/// long the words and the gaps between them are, one after the other.
const LINE_HEIGHT: f32 = 5.0;
const LINE_STEP: f32 = 15.0;
const WORDS: [f32; 7] = [46.0, 28.0, 64.0, 36.0, 52.0, 22.0, 40.0];
const WORD_GAP: f32 = 9.0;

/// A piece of desktop with the pill on it: in its real size, in the place
/// that was chosen, moving as if someone talked. A pill that moves smoothly
/// goes through all it does, again and again: it comes, listens, makes the
/// text, shows that it worked and goes. A page lies on the desktop, to show
/// how much of it a transparent pill lets through.
pub fn preview<Message: 'static>(look: Look, pill: Pill) -> Element<'static, Message> {
    let preview = Preview {
        pill: pill_look::Look::new(pill, look.dark),
        smooth: pill.smooth_animations,
        position: pill.position,
        desktop: look.desktop,
        lines: look.desktop_lines,
    };
    Canvas::new(preview)
        .width(Length::Fill)
        .height(DESKTOP_HEIGHT)
        .into()
}

struct Preview {
    pill: pill_look::Look,
    smooth: bool,
    position: PillPosition,
    desktop: Color,
    lines: Color,
}

#[derive(Default)]
struct Animation {
    /// The pill over time. Nothing before the first frame.
    tour: Option<Tour>,
    last_frame: Option<Instant>,
    /// The window is not the one in use, so nobody is looking.
    paused: bool,
    /// The desktop and its page, which stay as they are while the pill
    /// moves. Kept, so that each frame paints the pill and no more.
    ground: Kept<(Color, Color)>,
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
                // Starts over when the switch for the motion is turned.
                let smooth = self.smooth;
                let tour = animation
                    .tour
                    .take_if(|tour| tour.motion().is_smooth() == smooth);
                let tour = animation.tour.insert(tour.unwrap_or_else(|| Tour::new(smooth)));
                tour.advance(elapsed);
                let pause = match tour.pause() {
                    pause if pause <= QUICK => pause,
                    pause => pause.max(FRAME),
                };
                Some(canvas::Action::request_redraw_at(*now + pause))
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
        let ground = |frame: &mut Frame| {
            let desktop = Path::rounded_rectangle(Point::ORIGIN, bounds.size(), ROW_RADIUS.into());
            frame.fill(&desktop, self.desktop);
            self.draw_page(frame, bounds);
        };
        let colours = (self.desktop, self.lines);
        let ground = animation
            .ground
            .draw(renderer, bounds.size(), colours, ground);

        let Some(tour) = &animation.tour else {
            return vec![ground];
        };
        // The renderer paints again where the shapes of this frame and of
        // the one before lie: that takes away a pill that was bigger or
        // somewhere else, and puts the desktop back there.
        let mut frame = Frame::new(renderer, bounds.size());
        let pill = self.pill.size();
        let top = if self.position.is_top() {
            MARGIN
        } else {
            bounds.height - MARGIN - pill.height
        };
        let left = match self.position.side() {
            Side::Left => MARGIN,
            Side::Centre => (bounds.width - pill.width) / 2.0,
            Side::Right => bounds.width - MARGIN - pill.width,
        };
        // On whole pixels of the window, or the pill would look soft.
        let left = (bounds.x + left).round() - bounds.x;
        let top = (bounds.y + top).round() - bounds.y;
        frame.translate(Vector::new(left, top));
        self.pill
            .draw_motion(&mut frame, pill, tour.motion(), Pointer::Away);
        vec![ground, frame.into_geometry()]
    }
}

impl Preview {
    /// Lines of words of a few lengths, as text looks from far away.
    fn draw_page(&self, frame: &mut Frame, bounds: Rectangle) {
        let (left, right) = (MARGIN + 4.0, bounds.width - MARGIN - 4.0);
        let lines = ((bounds.height - LINE_HEIGHT) / LINE_STEP) as usize;
        let top = (bounds.height - (lines - 1) as f32 * LINE_STEP - LINE_HEIGHT) / 2.0;
        // On whole pixels of the window, which keeps the words sharp.
        let left = (bounds.x + left).round() - bounds.x;
        let top = (bounds.y + top).round() - bounds.y;
        // Goes on from line to line, so that no two lines are the same.
        let mut word = 0;
        let page = Path::new(|path| {
            for line in 0..lines {
                let y = top + line as f32 * LINE_STEP;
                let mut x = left;
                // The last line stops early, as last lines do.
                let end = if line + 1 == lines {
                    left + (right - left) * 0.4
                } else {
                    right
                };
                while x + WORDS[word % WORDS.len()] <= end {
                    let width = WORDS[word % WORDS.len()];
                    path.rounded_rectangle(
                        Point::new(x, y),
                        Size::new(width, LINE_HEIGHT),
                        (LINE_HEIGHT / 2.0).into(),
                    );
                    x += width + WORD_GAP;
                    word += 1;
                }
            }
        });
        frame.fill(&page, self.lines);
    }
}

/// A round sample of a colour of the pill, with a few bars in it. Auto shows
/// both of its colours, half and half, and the user's own colour has all
/// the hues around it. It only draws: the button around it takes the click.
/// `pill` is the pill with that colour chosen.
pub fn swatch<Message: 'static>(
    look: Look,
    pill: Pill,
    chosen: bool,
    focused: bool,
) -> Element<'static, Message> {
    let swatch = Swatch {
        look,
        pill,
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

/// How many pieces the ring of hues is drawn in.
const HUES: u8 = 24;

#[derive(Clone, Copy, PartialEq)]
struct Swatch {
    look: Look,
    pill: Pill,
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
        let halves = [
            Palette::of(&self.pill, false),
            Palette::of(&self.pill, true),
        ];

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
        let edge = |start: f32, turn: f32, width: f32, colour: Color| {
            let edge = Path::new(|path| {
                path.arc(path::Arc {
                    center: centre,
                    radius: DISC_RADIUS,
                    start_angle: Radians(start),
                    end_angle: Radians(start + turn),
                });
            });
            (edge, Stroke::default().with_width(width).with_color(colour))
        };
        if self.pill.color == PillColor::Custom {
            // All the hues around it: this one can be any colour.
            let piece = 2.0 * PI / f32::from(HUES);
            for index in 0..HUES {
                let hue = Hsv {
                    hue: f32::from(index) * 360.0 / f32::from(HUES),
                    saturation: 0.75,
                    value: 0.95,
                };
                // A little past its end, so that no gap shows between two.
                let (edge, stroke) = edge(f32::from(index) * piece, piece * 1.2, 2.5, hue.color());
                frame.stroke(&edge, stroke);
            }
        } else {
            for (palette, start) in halves.iter().zip([0.5 * PI, -0.5 * PI]) {
                let (edge, stroke) = edge(start, PI, 1.5, palette.outline);
                frame.stroke(&edge, stroke);
            }
        }

        let (width, step) = (2.0, 4.0);
        let left = centre.x - (3.0 * step + width) / 2.0;
        for (index, height) in SWATCH_BARS.into_iter().enumerate() {
            let bar = Path::rounded_rectangle(
                Point::new(left + index as f32 * step, centre.y - height / 2.0),
                Size::new(width, height),
                (width / 2.0).into(),
            );
            frame.fill(&bar, halves[index / 2].bars);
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
