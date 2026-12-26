//! The on/off switch. It only draws: the row around it takes the click.

use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke};
use iced::{
    Color, Element, Event, Point, Rectangle, Renderer, Size, Theme, Vector, mouse, window,
};

use super::look::Look;

const TRACK: Size = Size::new(40.0, 24.0);
const KNOB_RADIUS: f32 = 9.0;
/// Room around the track for the focus ring.
const MARGIN: f32 = 4.0;
/// How long the knob takes from one side to the other.
const SLIDE: Duration = Duration::from_millis(140);

pub struct Switch {
    pub on: bool,
    pub focused: bool,
    pub look: Look,
}

impl Switch {
    pub fn into_element<Message: 'static>(self) -> Element<'static, Message> {
        Canvas::new(self)
            .width(TRACK.width + 2.0 * MARGIN)
            .height(TRACK.height + 2.0 * MARGIN)
            .into()
    }
}

/// Where the knob is while it moves: 0 is off, 1 is on.
#[derive(Default)]
pub struct Slide {
    at: Option<f32>,
    last_frame: Option<Instant>,
}

impl<Message> canvas::Program<Message> for Switch {
    type State = Slide;

    fn update(
        &self,
        slide: &mut Slide,
        event: &Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let target = if self.on { 1.0 } else { 0.0 };
        // A switch that was just made does not slide to where it is.
        let at = slide.at.get_or_insert(target);
        if *at == target {
            slide.last_frame = None;
            return None;
        }
        let elapsed = slide
            .last_frame
            .map_or(Duration::ZERO, |last| now.duration_since(last));
        slide.last_frame = Some(*now);
        let step = elapsed.as_secs_f32() / SLIDE.as_secs_f32();
        *at = if target > *at {
            (*at + step).min(target)
        } else {
            (*at - step).max(target)
        };
        Some(canvas::Action::request_redraw())
    }

    fn draw(
        &self,
        slide: &Slide,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let look = &self.look;
        let mut frame = Frame::new(renderer, bounds.size());
        let at = ease(slide.at.unwrap_or(if self.on { 1.0 } else { 0.0 }));
        // The renderer repaints only the exact box of each shape, and so can
        // leave the soft edge of the old track behind. A shape that nobody
        // sees, over the whole widget, makes it repaint all of it.
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::TRANSPARENT);
        // Whole pixels keep the straight edges of the track sharp.
        frame.translate(Vector::new(
            bounds.x.round() - bounds.x,
            bounds.y.round() - bounds.y,
        ));

        let track = Path::rounded_rectangle(
            Point::new(MARGIN, MARGIN),
            TRACK,
            (TRACK.height / 2.0).into(),
        );
        frame.fill(&track, mix(look.switch_off, look.switch_on, at));

        let inset = TRACK.height / 2.0;
        let centre = Point::new(
            MARGIN + inset + at * (TRACK.width - 2.0 * inset),
            MARGIN + inset,
        );
        // A hint of a shadow lifts the knob off the track.
        let shadow = Point::new(centre.x, centre.y + 1.0);
        frame.fill(
            &Path::circle(shadow, KNOB_RADIUS),
            Color::from_rgba8(0, 0, 0, 0.12),
        );
        let knob = mix(look.knob_off, look.knob_on, at);
        frame.fill(&Path::circle(centre, KNOB_RADIUS), knob);

        if self.focused {
            let gap = 2.5;
            let ring = Path::rounded_rectangle(
                Point::new(MARGIN - gap, MARGIN - gap),
                Size::new(TRACK.width + 2.0 * gap, TRACK.height + 2.0 * gap),
                (TRACK.height / 2.0 + gap).into(),
            );
            let stroke = Stroke::default().with_width(2.0).with_color(look.focus);
            frame.stroke(&ring, stroke);
        }
        vec![frame.into_geometry()]
    }
}

/// Starts and stops gently.
fn ease(at: f32) -> f32 {
    at * at * (3.0 - 2.0 * at)
}

fn mix(from: Color, to: Color, at: f32) -> Color {
    let channel = |from: f32, to: f32| from + (to - from) * at;
    Color::from_rgba(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
        channel(from.a, to.a),
    )
}
