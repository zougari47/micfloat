//! The logo of MicFloat, drawn in the colours of the window.
//!
//! The shapes come from the icon of the app, `assets/logo/micfloat.svg`, so
//! that there is one logo only. Its square is left out here.

use iced::widget::canvas::{self, Canvas, Frame, Path};
use iced::{Element, Point, Rectangle, Renderer, Theme, Vector, mouse};

use super::Message;
use super::look::Look;
use super::widgets::Kept;

const ICON: &str = include_str!("../../assets/logo/micfloat.svg");

/// The part of the drawing that the shapes fill.
const SHAPES: Rectangle = Rectangle {
    x: 8.0,
    y: 62.0,
    width: 496.0,
    height: 388.0,
};
const HEIGHT: f32 = 24.0;
const SCALE: f32 = HEIGHT / SHAPES.height;

pub fn logo(look: Look) -> Element<'static, Message> {
    Canvas::new(Logo(look))
        .width(SHAPES.width * SCALE)
        .height(HEIGHT)
        .into()
}

struct Logo(Look);

impl canvas::Program<Message> for Logo {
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

impl Logo {
    fn paint(&self, frame: &mut Frame) {
        frame.scale(SCALE);
        frame.translate(Vector::new(-SHAPES.x, -SHAPES.y));
        for (id, colour) in [("letters", self.0.ink), ("microphone", self.0.focus)] {
            let steps = shape(id).and_then(steps).unwrap_or_default();
            frame.fill(&path(&steps), colour);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

/// The `d` of the path with this id in the icon.
fn shape(id: &str) -> Option<&'static str> {
    let (_, path) = ICON.split_once(&format!("<path id=\"{id}\""))?;
    let (_, shape) = path.split_once(" d=\"")?;
    Some(shape.split_once('"')?.0)
}

/// Reads the few commands that the icon is written with. Nothing if there is
/// something else in it.
fn steps(shape: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    let mut rest = shape.trim();
    while let Some(command) = rest.chars().next() {
        rest = &rest[command.len_utf8()..];
        let end = rest.find(char::is_alphabetic).unwrap_or(rest.len());
        let numbers: Vec<f32> = rest[..end]
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        rest = &rest[end..];
        steps.push(match (command, numbers.as_slice()) {
            ('M', &[x, y]) => Step::Move(Point::new(x, y)),
            ('L', &[x, y]) => Step::Line(Point::new(x, y)),
            ('C', &[ax, ay, bx, by, x, y]) => {
                Step::Curve(Point::new(ax, ay), Point::new(bx, by), Point::new(x, y))
            }
            ('Z', &[]) => Step::Close,
            _ => return None,
        });
    }
    Some(steps)
}

fn path(steps: &[Step]) -> Path {
    Path::new(|path| {
        for step in steps {
            match *step {
                Step::Move(to) => path.move_to(to),
                Step::Line(to) => path.line_to(to),
                Step::Curve(a, b, to) => path.bezier_curve_to(a, b, to),
                Step::Close => path.close(),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_of_the_icon_can_be_read_and_fit() {
        let area = SHAPES.expand(1.0);
        for (id, closed) in [("letters", 2), ("microphone", 1)] {
            let steps = steps(shape(id).unwrap()).unwrap();
            assert!(matches!(steps[0], Step::Move(_)), "{id}");
            let ends = steps.iter().filter(|step| **step == Step::Close).count();
            assert_eq!(ends, closed, "{id}");
            for step in steps {
                if let Step::Move(to) | Step::Line(to) | Step::Curve(_, _, to) = step {
                    assert!(area.contains(to), "{id}: {to:?}");
                }
            }
        }
    }

    #[test]
    fn a_shape_with_other_commands_is_refused() {
        assert_eq!(shape("nothing"), None);
        assert_eq!(steps("M1 2A3 4"), None);
        assert_eq!(steps("M1"), None);
        assert_eq!(steps("M1 -2.5Z").unwrap().len(), 2);
    }
}
