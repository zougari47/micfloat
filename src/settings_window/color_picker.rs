//! Where the user picks a colour: an area with every shade of one hue, and
//! under it a strip with all the hues. Only the Settings window uses this.

use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke, gradient};
use iced::{Color, Element, Event, Point, Rectangle, Renderer, Size, Theme, mouse, window};

use super::look::{Look, ROW_RADIUS};
use super::widgets::Kept;
use crate::settings::Rgb;

/// A colour the way the picker shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    /// The place on the colour wheel, from 0 to 360: red, yellow, green,
    /// cyan, blue, magenta and red again.
    pub hue: f32,
    /// From grey (0) to the pure colour (1).
    pub saturation: f32,
    /// From black (0) to bright (1).
    pub value: f32,
}

impl Hsv {
    /// A grey has no hue of its own: it gets red, which does not show.
    pub fn of(rgb: Rgb) -> Self {
        let [red, green, blue] = [rgb.0, rgb.1, rgb.2].map(|part| f32::from(part) / 255.0);
        let most = red.max(green).max(blue);
        let spread = most - red.min(green).min(blue);
        let sixth = if spread == 0.0 {
            0.0
        } else if most == red {
            ((green - blue) / spread).rem_euclid(6.0)
        } else if most == green {
            (blue - red) / spread + 2.0
        } else {
            (red - green) / spread + 4.0
        };
        Self {
            // Never a full turn, which is red again.
            hue: sixth * 60.0 % 360.0,
            saturation: if most == 0.0 { 0.0 } else { spread / most },
            value: most,
        }
    }

    pub fn color(self) -> Color {
        let sixth = self.hue.rem_euclid(360.0) / 60.0;
        let strong = self.value * self.saturation;
        let middle = strong * (1.0 - (sixth % 2.0 - 1.0).abs());
        let (red, green, blue) = match sixth as u8 {
            0 => (strong, middle, 0.0),
            1 => (middle, strong, 0.0),
            2 => (0.0, strong, middle),
            3 => (0.0, middle, strong),
            4 => (middle, 0.0, strong),
            _ => (strong, 0.0, middle),
        };
        let lift = self.value - strong;
        Color::from_rgb(red + lift, green + lift, blue + lift)
    }

    pub fn rgb(self) -> Rgb {
        let color = self.color();
        let part = |part: f32| (part * 255.0).round() as u8;
        Rgb(part(color.r), part(color.g), part(color.b))
    }
}

/// What the mouse did in the picker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Picked {
    /// The button is down on this colour.
    Colour(Hsv),
    /// The button was let go, or the window does not hold the mouse.
    Done,
}

/// The size of the area with the shades. The strip of hues is as wide.
const SHADES: Size = Size::new(232.0, 124.0);
const HUES_HEIGHT: f32 = 14.0;
const RING_RADIUS: f32 = 7.0;
/// Room around both for the ring that marks the chosen place, and a
/// little more: a ring that touched the edge would leave marks behind.
const MARGIN: f32 = RING_RADIUS + 3.0;

/// Every shade of the hue of `hsv`: pale on the left, pure on the right,
/// black at the bottom. A ring marks the colour itself.
pub fn shades<Message: 'static>(
    look: Look,
    hsv: Hsv,
    on_pick: fn(Picked) -> Message,
) -> Element<'static, Message> {
    area(Part::Shades, SHADES.height, look, hsv, on_pick)
}

/// All the hues side by side, with a ring on the one of `hsv`.
pub fn hues<Message: 'static>(
    look: Look,
    hsv: Hsv,
    on_pick: fn(Picked) -> Message,
) -> Element<'static, Message> {
    area(Part::Hues, HUES_HEIGHT, look, hsv, on_pick)
}

fn area<Message: 'static>(
    part: Part,
    height: f32,
    look: Look,
    hsv: Hsv,
    on_pick: fn(Picked) -> Message,
) -> Element<'static, Message> {
    let area = Area {
        part,
        look,
        hsv,
        on_pick,
    };
    Canvas::new(area)
        .width(SHADES.width + 2.0 * MARGIN)
        .height(height + 2.0 * MARGIN)
        .into()
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Shades,
    Hues,
}

struct Area<Message> {
    part: Part,
    look: Look,
    hsv: Hsv,
    on_pick: fn(Picked) -> Message,
}

struct Drag {
    /// The colours of the area, which only another hue changes. Kept, so
    /// that moving the ring paints no more than the ring.
    kept: Kept<(f32, Look)>,
    /// The button went down here and is still down.
    dragging: bool,
}

impl Default for Drag {
    fn default() -> Self {
        Self {
            kept: Kept::default(),
            dragging: false,
        }
    }
}

impl<Message> canvas::Program<Message> for Area<Message> {
    type State = Drag;

    fn update(
        &self,
        drag: &mut Drag,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let pick = |position: Point| {
            let message = (self.on_pick)(Picked::Colour(self.colour_at(position, bounds)));
            Some(canvas::Action::publish(message).and_capture())
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let position = cursor.position_over(bounds)?;
                drag.dragging = true;
                pick(position)
            }
            // Also outside the area: the colour at its nearest edge.
            Event::Mouse(mouse::Event::CursorMoved { .. }) if drag.dragging => {
                pick(cursor.position()?)
            }
            // Let go, or as good as. A window may never hear of the button
            // going up, and the colour would follow the mouse from then on.
            // But a mouse that leaves the window or comes back to it is not
            // held by it any more, and neither is one of a window that lost
            // the keyboard.
            Event::Mouse(
                mouse::Event::ButtonReleased(mouse::Button::Left)
                | mouse::Event::CursorLeft
                | mouse::Event::CursorEntered,
            )
            | Event::Window(window::Event::Unfocused)
                if drag.dragging =>
            {
                drag.dragging = false;
                Some(canvas::Action::publish((self.on_pick)(Picked::Done)))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        drag: &Drag,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let hue = match self.part {
            Part::Shades => self.hsv.hue,
            // The strip always shows all of them.
            Part::Hues => 0.0,
        };
        let paint = |frame: &mut Frame| self.paint_colours(frame);
        let colours = drag
            .kept
            .draw(renderer, bounds.size(), (hue, self.look), paint);
        let mut ring = Frame::new(renderer, bounds.size());
        self.paint_ring(&mut ring);
        vec![colours, ring.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        drag: &Drag,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if drag.dragging || cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<Message> Area<Message> {
    /// The colour at a place of the window. Only what this part sets
    /// changes: the hue in the strip, the two others in the shades.
    fn colour_at(&self, position: Point, bounds: Rectangle) -> Hsv {
        let size = Size::new(bounds.width - 2.0 * MARGIN, bounds.height - 2.0 * MARGIN);
        let across = ((position.x - bounds.x - MARGIN) / size.width).clamp(0.0, 1.0);
        let down = ((position.y - bounds.y - MARGIN) / size.height).clamp(0.0, 1.0);
        match self.part {
            Part::Shades => Hsv {
                saturation: across,
                value: 1.0 - down,
                ..self.hsv
            },
            Part::Hues => Hsv {
                hue: across * 360.0,
                ..self.hsv
            },
        }
    }

    /// The hue of the colour, as pure and as bright as it gets.
    fn pure(&self) -> Hsv {
        Hsv {
            saturation: 1.0,
            value: 1.0,
            ..self.hsv
        }
    }

    fn paint_colours(&self, frame: &mut Frame) {
        let size = Size::new(frame.width() - 2.0 * MARGIN, frame.height() - 2.0 * MARGIN);
        let (left, top) = (MARGIN, MARGIN);
        let (right, bottom) = (left + size.width, top + size.height);
        let across = gradient::Linear::new(Point::new(left, 0.0), Point::new(right, 0.0));
        let shape = match self.part {
            Part::Shades => {
                let shape = Path::rounded_rectangle(Point::new(left, top), size, ROW_RADIUS.into());
                // From white to the pure colour, and over that from nothing
                // to black.
                let pale = across
                    .add_stop(0.0, Color::WHITE)
                    .add_stop(1.0, self.pure().color());
                frame.fill(&shape, pale);
                let dark = gradient::Linear::new(Point::new(0.0, top), Point::new(0.0, bottom))
                    .add_stop(0.0, Color::TRANSPARENT)
                    .add_stop(1.0, Color::BLACK);
                frame.fill(&shape, dark);
                shape
            }
            Part::Hues => {
                let shape = Path::rounded_rectangle(
                    Point::new(left, top),
                    size,
                    (size.height / 2.0).into(),
                );
                let mut wheel = across;
                for sixth in 0..=6u8 {
                    let hue = Hsv {
                        hue: f32::from(sixth) * 60.0,
                        saturation: 1.0,
                        value: 1.0,
                    };
                    wheel = wheel.add_stop(f32::from(sixth) / 6.0, hue.color());
                }
                frame.fill(&shape, wheel);
                shape
            }
        };
        // A thin line, for the pale end on a pale card.
        let edge = Stroke::default().with_width(1.0).with_color(self.look.line);
        frame.stroke(&shape, edge);
    }

    /// The ring on the colour itself: dark outside and white inside, to
    /// show on any colour.
    fn paint_ring(&self, frame: &mut Frame) {
        let hsv = self.hsv;
        let size = Size::new(frame.width() - 2.0 * MARGIN, frame.height() - 2.0 * MARGIN);
        let (centre, colour) = match self.part {
            Part::Shades => (
                Point::new(
                    MARGIN + hsv.saturation * size.width,
                    MARGIN + (1.0 - hsv.value) * size.height,
                ),
                hsv.color(),
            ),
            Part::Hues => (
                Point::new(
                    MARGIN + hsv.hue.clamp(0.0, 360.0) / 360.0 * size.width,
                    MARGIN + size.height / 2.0,
                ),
                self.pure().color(),
            ),
        };
        // Paints nothing, but has the renderer paint a little more than the
        // ring again, or the soft edge of a ring that moved would stay.
        frame.fill_rectangle(
            Point::new(centre.x - MARGIN, centre.y - MARGIN),
            Size::new(2.0 * MARGIN, 2.0 * MARGIN),
            Color::TRANSPARENT,
        );
        let dark = Color::from_rgb8(0x2b, 0x27, 0x22);
        frame.fill(&Path::circle(centre, RING_RADIUS + 1.0), dark);
        frame.fill(&Path::circle(centre, RING_RADIUS), Color::WHITE);
        frame.fill(&Path::circle(centre, RING_RADIUS - 2.0), colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pure_colours_are_where_the_wheel_has_them() {
        let wheel = [
            (0.0, Rgb(255, 0, 0)),
            (60.0, Rgb(255, 255, 0)),
            (120.0, Rgb(0, 255, 0)),
            (180.0, Rgb(0, 255, 255)),
            (240.0, Rgb(0, 0, 255)),
            (300.0, Rgb(255, 0, 255)),
            (360.0, Rgb(255, 0, 0)),
        ];
        for (hue, rgb) in wheel {
            let hsv = Hsv {
                hue,
                saturation: 1.0,
                value: 1.0,
            };
            assert_eq!(hsv.rgb(), rgb, "{hue}");
            let back = Hsv::of(rgb);
            assert!((back.hue - hue % 360.0).abs() < 0.01, "{hue}");
            assert_eq!((back.saturation, back.value), (1.0, 1.0));
        }
    }

    #[test]
    fn greys_have_no_colour_and_black_is_black_in_every_hue() {
        for grey in [0u8, 1, 127, 128, 254, 255] {
            let hsv = Hsv::of(Rgb(grey, grey, grey));
            assert_eq!((hsv.hue, hsv.saturation), (0.0, 0.0));
            assert_eq!(hsv.rgb(), Rgb(grey, grey, grey));
        }
        for hue in [0.0, 75.0, 200.0, 359.0] {
            let black = Hsv {
                hue,
                saturation: 1.0,
                value: 0.0,
            };
            assert_eq!(black.rgb(), Rgb(0, 0, 0));
            let white = Hsv {
                hue,
                saturation: 0.0,
                value: 1.0,
            };
            assert_eq!(white.rgb(), Rgb(255, 255, 255));
        }
    }

    #[test]
    fn a_colour_comes_back_the_same_from_the_picker() {
        let steps = [0u8, 1, 17, 43, 96, 127, 128, 200, 254, 255];
        for red in steps {
            for green in steps {
                for blue in steps {
                    let rgb = Rgb(red, green, blue);
                    let hsv = Hsv::of(rgb);
                    assert!((0.0..360.0).contains(&hsv.hue), "{rgb:?}");
                    assert!((0.0..=1.0).contains(&hsv.saturation), "{rgb:?}");
                    assert_eq!(hsv.rgb(), rgb);
                }
            }
        }
    }

    fn picked(_: Picked) {}

    #[test]
    fn a_drag_ends_with_the_button_or_when_the_window_loses_the_mouse() {
        let area = Area {
            part: Part::Shades,
            look: Look::new(false, iced::Font::DEFAULT),
            hsv: Hsv::of(Rgb(0x10, 0x80, 0x90)),
            on_pick: |picked| picked,
        };
        let bounds = Rectangle::new(Point::new(100.0, 50.0), Size::new(220.0, 120.0));
        let inside = mouse::Cursor::Available(Point::new(150.0, 100.0));
        let outside = mouse::Cursor::Available(Point::new(900.0, 0.0));
        let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let moved = Event::Mouse(mouse::Event::CursorMoved {
            position: Point::ORIGIN,
        });
        let said = |drag: &mut Drag, event: &Event, cursor| {
            canvas::Program::update(&area, drag, event, bounds, cursor)
                .and_then(|action| action.into_inner().0)
        };

        let ends = [
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            Event::Mouse(mouse::Event::CursorLeft),
            Event::Mouse(mouse::Event::CursorEntered),
            Event::Window(window::Event::Unfocused),
        ];
        for end in ends {
            let mut drag = Drag::default();
            // Nothing follows a mouse that is not held down, and a press
            // next to the area starts nothing.
            assert_eq!(said(&mut drag, &moved, inside), None);
            assert_eq!(said(&mut drag, &end, inside), None);
            assert_eq!(said(&mut drag, &press, outside), None);

            let first = said(&mut drag, &press, inside);
            assert!(matches!(first, Some(Picked::Colour(_))), "{end:?}");
            // The drag goes on outside the area, at its nearest edge.
            let corner = Hsv {
                saturation: 1.0,
                value: 1.0,
                ..area.hsv
            };
            assert_eq!(
                said(&mut drag, &moved, outside),
                Some(Picked::Colour(corner))
            );

            assert_eq!(
                said(&mut drag, &end, outside),
                Some(Picked::Done),
                "{end:?}"
            );
            assert_eq!(said(&mut drag, &moved, inside), None, "{end:?}");
            assert_eq!(said(&mut drag, &end, inside), None, "{end:?}");
        }
    }

    #[test]
    fn each_part_of_the_picker_changes_only_what_it_shows() {
        let hsv = Hsv {
            hue: 200.0,
            saturation: 0.25,
            value: 0.5,
        };
        let look = Look::new(false, iced::Font::DEFAULT);
        let bounds = Rectangle::new(
            Point::new(100.0, 50.0),
            Size::new(200.0 + 2.0 * MARGIN, 100.0 + 2.0 * MARGIN),
        );
        let at = |across: f32, down: f32| {
            Point::new(
                100.0 + MARGIN + across * 200.0,
                50.0 + MARGIN + down * 100.0,
            )
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.001;

        let shades = Area {
            part: Part::Shades,
            look,
            hsv,
            on_pick: picked,
        };
        let colour = shades.colour_at(at(0.75, 0.2), bounds);
        assert_eq!(colour.hue, 200.0);
        assert!(near(colour.saturation, 0.75) && near(colour.value, 0.8));
        // Outside the area is its nearest edge.
        let corner = shades.colour_at(Point::new(0.0, 900.0), bounds);
        assert_eq!((corner.saturation, corner.value), (0.0, 0.0));
        let corner = shades.colour_at(Point::new(900.0, 0.0), bounds);
        assert_eq!((corner.saturation, corner.value), (1.0, 1.0));

        let hues = Area {
            part: Part::Hues,
            look,
            hsv,
            on_pick: picked,
        };
        let colour = hues.colour_at(at(0.5, 0.9), bounds);
        assert!(near(colour.hue, 180.0));
        assert_eq!((colour.saturation, colour.value), (0.25, 0.5));
        assert_eq!(hues.colour_at(Point::new(0.0, 0.0), bounds).hue, 0.0);
        assert_eq!(hues.colour_at(Point::new(900.0, 0.0), bounds).hue, 360.0);
    }
}
