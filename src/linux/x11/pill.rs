//! The pill as an X11 window, for desktops without layer-shell. The window
//! manager does not manage the window (override-redirect): it is put at an
//! exact place, lies above the other windows and never gets the keyboard.
//! `pill_motion` works out how the pill moves and `pill_look` draws it, as
//! for the layer-shell pill, so the two look and move the same.

use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use iced::futures::StreamExt;
use iced::futures::channel::mpsc::UnboundedReceiver;
use iced::futures::executor::block_on;
use iced::widget::canvas::Frame;
use iced::{Color, Font, Pixels, Point, Rectangle, Size, Vector};
use iced_core::Renderer as _;
use iced_core::renderer::Headless as _;
use iced_graphics::geometry::Renderer as _;
use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    self, AtomEnum, ClipOrdering, ColormapAlloc, ConfigureWindowAux, ConnectionExt as _,
    CreateGCAux, CreateWindowAux, EventMask, ImageFormat, ImageOrder, PropMode, StackMode,
    VisualClass, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

use super::{Display, Failure};
use crate::linux::desktop::{self, Desktop};
use crate::linux::pill::{Target, pointer_at, target_at};
use crate::linux::{Wake, color_scheme, wait_for};
use crate::meter::Level;
use crate::pill_look::{self, Look};
use crate::pill_motion::{self, Motion, Update, Voice};
use crate::settings::{self, PillColor, PillPosition, Side, Transparency};
use crate::timing;

/// How often the pill is put above the other windows again. A window
/// manager that raises a window puts it above the pill.
const RAISE_EVERY: Duration = Duration::from_millis(500);
/// A pixel that is at least this solid belongs to the outline of a pill
/// that cannot let the desktop through.
const HALF: u8 = 128;

/// Shows the pill, as `linux::pill::run` says, in an X11 window.
pub fn run(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn(),
    on_cancel: impl Fn(),
) -> Result<bool, String> {
    show(updates, level, chosen, on_finish, on_cancel)
        .map_err(|error| format!("could not show the pill: {error}"))
}

fn show(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn(),
    on_cancel: impl Fn(),
) -> Result<bool, Failure> {
    let display = Display::open()?;
    let conn = &display.connection;
    // Only a compositor can let the desktop show through a window. Without
    // one the pill is solid, and its window is cut to its outline.
    let visual = if composited(&display)? {
        clear_visual(&display)
    } else {
        None
    };
    let chosen = match visual {
        Some(_) => chosen,
        None => settings::Pill {
            transparency: Transparency::default(),
            ..chosen
        },
    };
    // Only Auto has to know what the desktop looks like.
    let dark = chosen.color == PillColor::Auto && color_scheme::is_dark();
    let look = Look::new(chosen, dark);
    let size = look.size();
    // A pill that moves smoothly gets a window with room around it.
    let smooth = chosen.smooth_animations;
    let room = if smooth { look.room() } else { 0.0 };
    let scale = scale_in(&resources(&display));
    let whole = Size::new(size.width + 2.0 * room, size.height + 2.0 * room);
    let pixels = (
        (whole.width * scale).ceil() as u32,
        (whole.height * scale).ceil() as u32,
    );
    let place = origin(
        chosen.position,
        (pixels.0 as i32, pixels.1 as i32),
        (room * scale).round() as i32,
        (pill_look::MARGIN as f32 * scale).round() as i32,
        area(&display)?,
    );
    let ground = look.palette.background.into_rgba8();
    let ground = [ground[0], ground[1], ground[2]];
    let mut window = Window::create(&display, visual, place, pixels, ground)?;
    if visual.is_some() {
        // A click on the room around the pill goes to the window below.
        window.take_clicks(xproto::Rectangle {
            x: (room * scale).floor() as i16,
            y: (room * scale).floor() as i16,
            width: (size.width * scale).ceil() as u16,
            height: (size.height * scale).ceil() as u16,
        });
    }
    let mut painter = Painter {
        renderer: iced::Renderer::new(Font::DEFAULT, Pixels(16.0)),
        look,
        size,
        room,
        scale,
        pixels,
    };

    // What the pill is told arrives on another thread, which wakes this one.
    let wake = Arc::new(Wake::new()?);
    let (tell, told) = mpsc::channel();
    {
        let wake = wake.clone();
        let mut updates = updates;
        thread::spawn(move || {
            while let Some(update) = block_on(updates.next()) {
                if tell.send(update).is_err() {
                    return;
                }
                wake.ring();
            }
        });
    }

    let mut motion = Motion::new(smooth);
    let mut cancelled = false;
    // Where the pointer is, counted from the top left corner of the pill.
    let mut pointer: Option<Point> = None;
    let to_pill = |x: i16, y: i16| {
        Point::new(
            f32::from(x) / scale - room,
            f32::from(y) / scale - room,
        )
    };
    let mut frames = 0u32;
    let mut last: Option<Instant> = None;
    // When to draw next. Nothing if only something that happens draws.
    let mut next = Some(Instant::now());
    let mut raise_at = Instant::now() + RAISE_EVERY;
    // Something that arrived while the display answered a question.
    let mut early = None;
    loop {
        let mut changed = false;
        while let Some(event) = match early.take() {
            Some(event) => Some(event),
            None => conn.poll_for_event()?,
        } {
            changed = true;
            match event {
                Event::MotionNotify(moved) => {
                    pointer = Some(to_pill(moved.event_x, moved.event_y));
                }
                Event::EnterNotify(entered) => {
                    pointer = Some(to_pill(entered.event_x, entered.event_y));
                }
                Event::LeaveNotify(_) => pointer = None,
                Event::ButtonPress(press) if press.detail == 1 => {
                    let at = to_pill(press.event_x, press.event_y);
                    match target_at(&look, &motion, size, at) {
                        Some(Target::Finish) => on_finish(),
                        Some(Target::Cancel) => {
                            cancelled = true;
                            on_cancel();
                            motion.leave();
                        }
                        None => {}
                    }
                }
                // The window was uncovered, or something that needs no answer.
                _ => {}
            }
        }
        wake.quiet();
        while let Ok(update) = told.try_recv() {
            motion.update(update);
            changed = true;
        }
        // At once for a pill that does not move, and else when it has
        // shrunk away.
        if motion.is_gone() {
            break;
        }

        let now = Instant::now();
        if changed {
            // Soon, but no more often than a pill that changes is drawn.
            let soon = last.map_or(now, |last| last + pill_motion::QUICK);
            next = Some(next.map_or(soon, |at| at.min(soon)));
        }
        if next.is_some_and(|at| now >= at) {
            let elapsed = last.map_or(Duration::ZERO, |last| now.duration_since(last));
            last = Some(now);
            motion.advance(elapsed, Voice::Mic(&level));
            if motion.is_gone() {
                break;
            }
            frames = frames.saturating_add(1);
            if frames == 1 {
                timing::mark("first frame drawing");
            }
            let image = painter.paint(&motion, pointer);
            window.put(&image)?;
            if frames == 1 {
                timing::mark("first frame presented");
            }
            next = motion.pause().map(|pause| now + pause);
        }
        if now >= raise_at {
            window.raise()?;
            raise_at = now + RAISE_EVERY;
        }
        conn.flush()?;
        early = conn.poll_for_event()?;
        if early.is_some() {
            continue;
        }
        let until = next.map_or(raise_at, |at| at.min(raise_at));
        let patience = until.saturating_duration_since(Instant::now());
        wait_for(&[display.descriptor(), wake.descriptor()], Some(patience));
    }
    window.close();
    Ok(cancelled)
}

/// Draws the pill into a picture, with iced's renderer and no iced window.
struct Painter {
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
    /// The pill as it is now: four bytes for each pixel of the window, red,
    /// green, blue and how solid it is, the colours already multiplied by
    /// that.
    fn paint(&mut self, motion: &Motion, pointer: Option<Point>) -> Vec<u8> {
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

/// The X11 window of the pill.
struct Window<'a> {
    display: &'a Display,
    id: xproto::Window,
    context: xproto::Gcontext,
    depth: u8,
    /// Whether a pixel of the window can let the desktop through.
    clear: bool,
    width: u32,
    height: u32,
    /// What lies under a pixel that is not solid, in a window that cannot
    /// let the desktop through.
    ground: [u8; 3],
    /// The outline of such a window, as the display was last told.
    outline: Option<Vec<Row>>,
    shown: bool,
}

impl<'a> Window<'a> {
    /// Makes the window, without showing it yet. `visual` is the kind of
    /// window that can let the desktop through, where there is one.
    fn create(
        display: &'a Display,
        visual: Option<xproto::Visualid>,
        place: (i32, i32),
        (width, height): (u32, u32),
        ground: [u8; 3],
    ) -> Result<Self, Failure> {
        let conn = &display.connection;
        let screen = display.screen();
        let events = EventMask::EXPOSURE
            | EventMask::BUTTON_PRESS
            | EventMask::POINTER_MOTION
            | EventMask::ENTER_WINDOW
            | EventMask::LEAVE_WINDOW;
        let mut how = CreateWindowAux::new()
            .override_redirect(1)
            .border_pixel(0)
            .event_mask(events);
        let (depth, visual_id) = match visual {
            Some(visual) => {
                let colours = conn.generate_id()?;
                conn.create_colormap(ColormapAlloc::NONE, colours, screen.root, visual)?;
                how = how.colormap(colours).background_pixel(0);
                (32, visual)
            }
            None => (screen.root_depth, screen.root_visual),
        };
        let four_bytes =
            |format: &xproto::Format| format.depth == depth && format.bits_per_pixel == 32;
        if !conn.setup().pixmap_formats.iter().any(four_bytes) {
            let problem = format!("the pill cannot draw on a screen with {depth} bits of colour");
            return Err(problem.into());
        }
        let id = conn.generate_id()?;
        conn.create_window(
            depth,
            id,
            screen.root,
            place.0 as i16,
            place.1 as i16,
            width as u16,
            height as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            visual_id,
            &how,
        )?;
        // For compositors and tools: what this window is.
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"MicFloat",
        )?;
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"micfloat\0MicFloat\0",
        )?;
        let kind = display.atom("_NET_WM_WINDOW_TYPE_NOTIFICATION")?;
        conn.change_property32(
            PropMode::REPLACE,
            id,
            display.atom("_NET_WM_WINDOW_TYPE")?,
            AtomEnum::ATOM,
            &[kind],
        )?;
        let context = conn.generate_id()?;
        conn.create_gc(context, id, &CreateGCAux::new().graphics_exposures(0))?;
        Ok(Self {
            display,
            id,
            context,
            depth,
            clear: visual.is_some(),
            width,
            height,
            ground,
            outline: None,
            shown: false,
        })
    }

    /// Only this part of the window takes clicks. Where the display cannot
    /// do that, the whole window takes them.
    fn take_clicks(&self, part: xproto::Rectangle) {
        let _ = self.display.connection.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            self.id,
            0,
            0,
            &[part],
        );
    }

    /// Shows a picture that `Painter::paint` made.
    fn put(&mut self, picture: &[u8]) -> Result<(), Failure> {
        let conn = &self.display.connection;
        let (width, height) = (self.width as usize, self.height as usize);
        if !self.clear {
            let outline = solid_rows(picture, width, height);
            if self.outline.as_ref() != Some(&outline) {
                let pieces: Vec<_> = outline.iter().map(Row::rectangle).collect();
                let _ = conn.shape_rectangles(
                    shape::SO::SET,
                    shape::SK::BOUNDING,
                    ClipOrdering::YX_BANDED,
                    self.id,
                    0,
                    0,
                    &pieces,
                );
                self.outline = Some(outline);
            }
        }
        let image = for_display(
            picture,
            (!self.clear).then_some(self.ground),
            conn.setup().image_byte_order == ImageOrder::MSB_FIRST,
        );
        if !self.shown {
            conn.map_window(self.id)?;
            self.shown = true;
        }
        // In bands of rows, if the picture is too big for one request.
        let row = width * 4;
        let rows = (conn.maximum_request_bytes().saturating_sub(64) / row).clamp(1, height.max(1));
        for (band, pixels) in image.chunks(rows * row).enumerate() {
            conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.id,
                self.context,
                self.width as u16,
                (pixels.len() / row) as u16,
                0,
                (band * rows) as i16,
                0,
                self.depth,
                pixels,
            )?;
        }
        Ok(())
    }

    fn raise(&self) -> Result<(), Failure> {
        let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        self.display.connection.configure_window(self.id, &above)?;
        Ok(())
    }

    fn close(self) {
        let conn = &self.display.connection;
        let _ = conn.destroy_window(self.id);
        let _ = conn.flush();
    }
}

/// A picture of `Painter::paint` as the display wants its pixels: blue,
/// green, red and how solid, or the other way round where the display
/// counts bytes from the other end. Over `ground`, if there is one, every
/// pixel is made solid.
fn for_display(picture: &[u8], ground: Option<[u8; 3]>, from_the_other_end: bool) -> Vec<u8> {
    let mut image = Vec::with_capacity(picture.len());
    for pixel in picture.chunks_exact(4) {
        let [mut red, mut green, mut blue, mut solid] = [pixel[0], pixel[1], pixel[2], pixel[3]];
        if let Some(ground) = ground {
            let under = |colour: u8, ground: u8| {
                let rest = u32::from(ground) * u32::from(255 - solid) / 255;
                (u32::from(colour) + rest).min(255) as u8
            };
            red = under(red, ground[0]);
            green = under(green, ground[1]);
            blue = under(blue, ground[2]);
            solid = 255;
        }
        if from_the_other_end {
            image.extend([solid, red, green, blue]);
        } else {
            image.extend([blue, green, red, solid]);
        }
    }
    image
}

/// Some rows of a picture, one below the other, that are solid from the
/// same pixel to the same pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Row {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

impl Row {
    fn rectangle(&self) -> xproto::Rectangle {
        xproto::Rectangle {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// The outline of what is in a picture: for every row, one piece from its
/// first to its last pixel that is at least half solid. Rows with the same
/// piece are one rectangle.
fn solid_rows(picture: &[u8], width: usize, height: usize) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for y in 0..height {
        let solid = |x: &usize| {
            let solid = picture.get((y * width + x) * 4 + 3);
            solid.is_some_and(|solid| *solid >= HALF)
        };
        let Some(first) = (0..width).find(solid) else {
            continue;
        };
        let last = (0..width).rev().find(solid).unwrap_or(first);
        let (x, wide) = (first as i16, (last - first + 1) as u16);
        let below = |above: &Row| above.y as usize + above.height as usize == y;
        match rows.last_mut() {
            Some(above) if above.x == x && above.width == wide && below(above) => {
                above.height += 1;
            }
            _ => rows.push(Row {
                x,
                y: y as i16,
                width: wide,
                height: 1,
            }),
        }
    }
    rows
}

/// Whether something on this display blends windows that let the desktop
/// through. On Wayland the desktop itself does that for XWayland.
fn composited(display: &Display) -> Result<bool, Failure> {
    if desktop::current() == Ok(Desktop::XWayland) {
        return Ok(true);
    }
    // A compositor owns this name while it runs.
    let name = display.atom(&format!("_NET_WM_CM_S{}", display.screen_number()))?;
    let owner = display.connection.get_selection_owner(name)?.reply()?.owner;
    Ok(owner != x11rb::NONE)
}

/// The kind of window whose pixels say how solid they are.
fn clear_visual(display: &Display) -> Option<xproto::Visualid> {
    let deep = display.screen().allowed_depths.iter().find(|depth| depth.depth == 32)?;
    let usual = |visual: &&xproto::Visualtype| {
        visual.class == VisualClass::TRUE_COLOR
            && (visual.red_mask, visual.green_mask, visual.blue_mask) == (0xff0000, 0xff00, 0xff)
    };
    deep.visuals.iter().find(usual).map(|visual| visual.visual_id)
}

/// The settings that X11 programs share, as text: empty if there are none.
fn resources(display: &Display) -> String {
    let read = || {
        let (name, text) = (AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING);
        let reply = display
            .connection
            .get_property(false, display.root(), name, text, 0, 1 << 20)
            .ok()?
            .reply()
            .ok()?;
        Some(String::from_utf8_lossy(&reply.value).into_owned())
    };
    read().unwrap_or_default()
}

/// How many pixels one measure of the pill is, from the dots per inch that
/// the desktop tells X11 programs. 96 of them are one pixel each.
fn scale_in(resources: &str) -> f32 {
    let dots = resources
        .lines()
        .find_map(|line| line.strip_prefix("Xft.dpi:"))
        .and_then(|dots| dots.trim().parse::<f32>().ok())
        .filter(|dots| dots.is_finite());
    // In quarters, as desktops offer it.
    dots.map_or(1.0, |dots| ((dots / 96.0) * 4.0).round() / 4.0)
        .clamp(1.0, 4.0)
}

/// A part of the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Area {
    fn holds(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// The part of the screen that the pill is placed in: one monitor, without
/// the panels of the desktop.
fn area(display: &Display) -> Result<Area, Failure> {
    let conn = &display.connection;
    let screen = display.screen();
    let whole = Area {
        x: 0,
        y: 0,
        width: i32::from(screen.width_in_pixels),
        height: i32::from(screen.height_in_pixels),
    };
    let monitors = || {
        // Asked first, as the protocol wants it.
        let _ = conn.randr_query_version(1, 5).ok()?.reply();
        let monitors = conn.randr_get_monitors(screen.root, true).ok()?.reply().ok()?;
        let area = |monitor: &x11rb::protocol::randr::MonitorInfo| Area {
            x: i32::from(monitor.x),
            y: i32::from(monitor.y),
            width: i32::from(monitor.width),
            height: i32::from(monitor.height),
        };
        let monitors = monitors.monitors.iter();
        Some(
            monitors
                .map(|monitor| (area(monitor), monitor.primary))
                .collect::<Vec<_>>(),
        )
    };
    let monitors = monitors().unwrap_or_default();
    // Through XWayland the display knows the pointer only while it is over
    // an X11 window, so there the main monitor is used.
    let pointer = if desktop::current() == Ok(Desktop::XWayland) {
        None
    } else {
        let pointer = conn.query_pointer(screen.root)?.reply()?;
        Some((i32::from(pointer.root_x), i32::from(pointer.root_y)))
    };
    let monitor = monitor_for(pointer, &monitors).unwrap_or(whole);
    let work = || {
        let name = display.atom("_NET_WORKAREA").ok()?;
        let reply = conn
            .get_property(false, screen.root, name, AtomEnum::CARDINAL, 0, 4)
            .ok()?
            .reply()
            .ok()?;
        let numbers: Vec<u32> = reply.value32()?.collect();
        let [x, y, width, height] = numbers[..] else {
            return None;
        };
        Some(Area {
            x: x as i32,
            y: y as i32,
            width: width as i32,
            height: height as i32,
        })
    };
    Ok(inside(monitor, work()))
}

/// The monitor with the pointer on it. Without a pointer, or with one that
/// is on none, the main monitor, and else the first.
fn monitor_for(pointer: Option<(i32, i32)>, monitors: &[(Area, bool)]) -> Option<Area> {
    let with_pointer = pointer.and_then(|at| monitors.iter().find(|(area, _)| area.holds(at)));
    with_pointer
        .or_else(|| monitors.iter().find(|(_, main)| *main))
        .or(monitors.first())
        .map(|(area, _)| *area)
}

/// The part of a monitor that is in the work area: what the panels of the
/// desktop leave free. The whole monitor if the two do not meet.
fn inside(monitor: Area, work: Option<Area>) -> Area {
    let Some(work) = work else {
        return monitor;
    };
    let (left, top) = (monitor.x.max(work.x), monitor.y.max(work.y));
    let right = (monitor.x + monitor.width).min(work.x + work.width);
    let bottom = (monitor.y + monitor.height).min(work.y + work.height);
    if right <= left || bottom <= top {
        return monitor;
    }
    Area {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Where the top left corner of the window goes, in pixels. `window` is the
/// size of the window, `room` what it has around the pill, and `gap` how
/// far the pill stays from the edges of `area`. The room is taken from the
/// gap, so the pill is in the same place with it and without, and in the
/// same place as on a desktop with layer-shell.
fn origin(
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

    #[test]
    fn the_pill_stays_on_its_monitor_and_off_the_panels() {
        // The second of two monitors, with a panel of 40 at its bottom.
        let monitor = Area {
            x: 1920,
            y: 0,
            width: 1280,
            height: 1024,
        };
        let work = Area {
            x: 0,
            y: 0,
            width: 3200,
            height: 984,
        };
        let free = inside(monitor, Some(work));
        assert_eq!(free, Area { height: 984, ..monitor });
        assert_eq!(origin(PillPosition::Bottom, (160, 44), 0, 24, free), (2480, 916));
        assert_eq!(origin(PillPosition::TopLeft, (160, 44), 0, 24, free), (1944, 24));

        assert_eq!(inside(monitor, None), monitor);
        // A work area that is somewhere else says nothing about this monitor.
        let elsewhere = Area { x: 0, y: 0, width: 1920, height: 1080 };
        assert_eq!(inside(monitor, Some(elsewhere)), monitor);
    }

    #[test]
    fn the_monitor_is_the_one_with_the_pointer_or_the_main_one() {
        let left = Area { x: 0, y: 0, width: 1920, height: 1080 };
        let right = Area { x: 1920, y: 0, width: 1280, height: 1024 };
        let monitors = [(left, false), (right, true)];
        assert_eq!(monitor_for(Some((100, 100)), &monitors), Some(left));
        assert_eq!(monitor_for(Some((1920, 0)), &monitors), Some(right));
        // On no monitor, or not known: the main one.
        assert_eq!(monitor_for(Some((5000, 5000)), &monitors), Some(right));
        assert_eq!(monitor_for(None, &monitors), Some(right));
        // No main one: the first.
        assert_eq!(monitor_for(None, &[(left, false), (right, false)]), Some(left));
        assert_eq!(monitor_for(Some((1, 1)), &[]), None);
    }

    #[test]
    fn the_scale_comes_from_the_dots_per_inch_of_the_desktop() {
        assert_eq!(scale_in(""), 1.0);
        assert_eq!(scale_in("Xft.dpi:\t96\nXcursor.size:\t24\n"), 1.0);
        assert_eq!(scale_in("Xcursor.size:\t24\nXft.dpi:\t192\n"), 2.0);
        assert_eq!(scale_in("Xft.dpi: 120"), 1.25);
        assert_eq!(scale_in("Xft.dpi:\t144.0"), 1.5);
        // Nearly one pixel each is one pixel each, and nothing is smaller.
        assert_eq!(scale_in("Xft.dpi:\t100"), 1.0);
        assert_eq!(scale_in("Xft.dpi:\t48"), 1.0);
        assert_eq!(scale_in("Xft.dpi:\t9600"), 4.0);
        for nonsense in ["Xft.dpi:\tmany", "Xft.dpi:", "Xft.dpi:\tNaN", "*Xft.dpiX: 192"] {
            assert_eq!(scale_in(nonsense), 1.0, "{nonsense:?}");
        }
    }

    /// A picture of the given size whose pixels are as solid as `solid` says.
    fn picture(width: usize, height: usize, solid: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        let mut picture = Vec::new();
        for y in 0..height {
            for x in 0..width {
                picture.extend([10, 20, 30, solid(x, y)]);
            }
        }
        picture
    }

    #[test]
    fn the_outline_follows_what_is_at_least_half_solid() {
        // A small capsule: the rows in the middle are wider.
        let solid = |x: usize, y: usize| match (x, y) {
            (2..=5, 1) | (2..=5, 4) => 255,
            (1..=6, 2..=3) => 200,
            (0, 2..=3) | (7, 2..=3) => 100,
            _ => 0,
        };
        let rows = solid_rows(&picture(8, 6, solid), 8, 6);
        let row = |x, y, width, height| Row { x, y, width, height };
        assert_eq!(rows, [row(2, 1, 4, 1), row(1, 2, 6, 2), row(2, 4, 4, 1)]);
        // Nothing solid enough: no outline, and the window is not seen.
        assert!(solid_rows(&picture(8, 6, |_, _| 127), 8, 6).is_empty());
        let full = solid_rows(&picture(8, 6, |_, _| 128), 8, 6);
        assert_eq!(full, [row(0, 0, 8, 6)]);
    }

    #[test]
    fn pixels_are_given_as_the_display_wants_them() {
        // Half solid red, the colour already multiplied by that.
        let picture = [128, 0, 0, 128];
        assert_eq!(for_display(&picture, None, false), [0, 0, 128, 128]);
        assert_eq!(for_display(&picture, None, true), [128, 128, 0, 0]);
        // Over white it is solid pink.
        let over_white = for_display(&picture, Some([255, 255, 255]), false);
        assert_eq!(over_white, [127, 127, 255, 255]);
        // A solid pixel hides the ground, a clear one shows it.
        assert_eq!(for_display(&[1, 2, 3, 255], Some([9, 9, 9]), false), [3, 2, 1, 255]);
        assert_eq!(for_display(&[0, 0, 0, 0], Some([7, 8, 9]), false), [9, 8, 7, 255]);
    }
}
