//! What the pills that are plain windows have in common: drawing the pill
//! into a picture, the place of the window, and what a click means. There is
//! no platform code here. The pills of X11, Windows and macOS use all of it,
//! and the layer-shell pill what a click means.

use iced::widget::canvas::Frame;
use iced::{Color, Font, Pixels, Point, Rectangle, Size, Vector};
use iced_core::Renderer as _;
use iced_core::renderer::Headless as _;
use iced_graphics::geometry::Renderer as _;

use crate::pill_look::{Look, Pointer};
use crate::pill_motion::Motion;
use crate::settings::{PillPosition, Side};

/// The two parts of the pill that can be clicked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Finish,
    Cancel,
}

/// Draws the pill into a picture, with iced's renderer and no iced window.
pub struct Painter {
    renderer: iced::Renderer,
    look: Look,
    /// The size of the pill, and what the window has around it on every
    /// side, both in the measures that the pill is drawn in.
    size: Size,
    room: f32,
    /// How many pixels one of those measures is.
    scale: f32,
    /// The size of the window in pixels.
    pixels: (u32, u32),
}

impl Painter {
    /// For a pill of the given look. `room` is what the window has around the
    /// pill, and `scale` how many pixels one measure of the pill is.
    pub fn new(look: Look, room: f32, scale: f32) -> Self {
        let size = look.size();
        let pixels = (
            ((size.width + 2.0 * room) * scale).ceil() as u32,
            ((size.height + 2.0 * room) * scale).ceil() as u32,
        );
        Self {
            renderer: iced::Renderer::new(Font::DEFAULT, Pixels(16.0)),
            look,
            size,
            room,
            scale,
            pixels,
        }
    }

    /// The size that the window needs, in pixels.
    pub fn pixels(&self) -> (u32, u32) {
        self.pixels
    }

    /// The pill as it is now: four bytes for each pixel of the window, red,
    /// green, blue and how solid it is, the colours already multiplied by
    /// that.
    pub fn paint(&mut self, motion: &Motion, pointer: Option<Point>) -> Vec<u8> {
        let whole = Size::new(
            self.size.width + 2.0 * self.room,
            self.size.height + 2.0 * self.room,
        );
        self.renderer.reset(Rectangle::with_size(whole));
        let mut frame = Frame::new(&self.renderer, whole);
        if self.room != 0.0 {
            frame.translate(Vector::new(self.room, self.room));
        }
        let pointer = pointer_at(&self.look, motion, self.size, pointer);
        self.look.draw_motion(&mut frame, self.size, motion, pointer);
        self.renderer.draw_geometry(frame.into_geometry());
        let pixels = Size::new(self.pixels.0, self.pixels.1);
        self.renderer
            .screenshot(pixels, self.scale, Color::TRANSPARENT)
    }
}

/// What a click does at a place of the pill, counted from its top left
/// corner. Nothing outside the pill, and nothing in a pill that is on its
/// way out.
pub fn target_at(look: &Look, motion: &Motion, pill: Size, at: Point) -> Option<Target> {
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
pub fn pointer_at(look: &Look, motion: &Motion, pill: Size, at: Option<Point>) -> Pointer {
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

/// A part of the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    // Only X11 asks this: the others tell which screen the pointer is on.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn holds(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Where the top left corner of the window goes, in pixels. `window` is the
/// size of the window, `room` what it has around the pill, and `gap` how
/// far the pill stays from the edges of `area`. The room is taken from the
/// gap, so the pill is in the same place with it and without, and in the
/// same place as on a desktop with layer-shell.
pub fn origin(
    position: PillPosition,
    window: (i32, i32),
    room: i32,
    gap: i32,
    area: Area,
) -> (i32, i32) {
    let gap = gap - room;
    let y = if position.is_top() {
        area.y + gap
    } else {
        area.y + area.height - gap - window.1
    };
    let x = match position.side() {
        Side::Left => area.x + gap,
        Side::Centre => area.x + (area.width - window.0) / 2,
        Side::Right => area.x + area.width - gap - window.0,
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        x: 0,
        y: 0,
        width: 1366,
        height: 768,
    };

    #[test]
    fn the_six_places_are_those_of_the_layer_shell_pill() {
        // The medium pill, 160 by 44, 24 from the edges.
        let at = |position| origin(position, (160, 44), 0, 24, SCREEN);
        assert_eq!(at(PillPosition::Bottom), (603, 700));
        assert_eq!(at(PillPosition::Top), (603, 24));
        assert_eq!(at(PillPosition::BottomLeft), (24, 700));
        assert_eq!(at(PillPosition::BottomRight), (1182, 700));
        assert_eq!(at(PillPosition::TopLeft), (24, 24));
        assert_eq!(at(PillPosition::TopRight), (1182, 24));
    }

    #[test]
    fn the_room_around_a_pill_that_moves_does_not_move_the_pill() {
        let places = [
            PillPosition::BottomLeft,
            PillPosition::Bottom,
            PillPosition::BottomRight,
            PillPosition::TopLeft,
            PillPosition::Top,
            PillPosition::TopRight,
        ];
        for position in places {
            let plain = origin(position, (160, 44), 0, 24, SCREEN);
            for room in [6, 8, 10] {
                let window = (160 + 2 * room, 44 + 2 * room);
                let with_room = origin(position, window, room, 24, SCREEN);
                // The pill starts `room` inside its window.
                assert_eq!((with_room.0 + room, with_room.1 + room), plain, "{position:?}");
            }
        }
    }
}
