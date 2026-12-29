//! The pill as a window of macOS: a panel with no frame, which lies above the
//! other windows, also above a full screen, and never gets the keyboard. A
//! click where nothing is drawn goes to the window below. `pill_motion` works
//! out how the pill moves and `pill_look` draws it, as on the other systems.
//!
//! AppKit only works on the main thread, which has to run its event loop as
//! long as there is a pill. The text for a paste needs that too: macOS asks the
//! main thread for it. So the only place where this file sleeps is the loop.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use iced::Point;
use iced::futures::StreamExt;
use iced::futures::channel::mpsc::UnboundedReceiver;
use iced::futures::executor::block_on;
use objc2::mutability::MainThreadOnly;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{ClassType, DeclaredClass, class, declare_class, msg_send, msg_send_id, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSPanel, NSResponder, NSScreen,
    NSStatusWindowLevel, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{
    MainThreadMarker, NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString,
};

use super::{color_scheme, event_loop, fonts};
use crate::meter::Level;
use crate::pill_look::{self, Look};
use crate::pill_motion::{self, Motion, Update, Voice};
use crate::pill_window::{Area, Painter, Target, origin, target_at};
use crate::settings::{self, PillColor};
use crate::timing;

/// Shows the pill, looking as the user chose, until it is told to close or
/// the user cancels. Returns true if the user cancelled. `on_finish` is
/// called when the user clicks the bars, and `on_cancel` at the click that
/// cancels, which can be a moment before the pill is gone.
pub fn run(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn() + 'static,
    on_cancel: impl Fn() + 'static,
) -> Result<bool, String> {
    fonts::only_the_pills();
    autoreleasepool(|_| show(updates, level, chosen, on_finish, on_cancel))
        .map_err(|error| format!("could not show the pill: {error}"))
}

fn show(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn(),
    on_cancel: impl Fn(),
) -> Result<bool, String> {
    let main_thread = MainThreadMarker::new().ok_or("this is not the main thread")?;
    let app = NSApplication::sharedApplication(main_thread);
    // No icon in the Dock and no menu bar. The app of the user stays the one
    // that is in front.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    // SAFETY: called once, before the first event is asked for.
    unsafe { app.finishLaunching() };

    // Only Auto has to know what the desktop looks like.
    let dark = chosen.color == PillColor::Auto && color_scheme::is_dark();
    let look = Look::new(chosen, dark);
    let size = look.size();
    // A pill that moves smoothly gets a window with room around it.
    let smooth = chosen.smooth_animations;
    let room = if smooth { look.room() } else { 0.0 };
    let screen = Screen::of_the_user(main_thread).ok_or("there is no screen")?;
    let scale = screen.scale as f32;
    let mut painter = Painter::new(look, room, scale);
    let pixels = painter.pixels();
    let place = origin(
        chosen.position,
        (pixels.0 as i32, pixels.1 as i32),
        (room * scale).round() as i32,
        (pill_look::MARGIN as f32 * scale).round() as i32,
        screen.free_part(),
    );
    let window = Window::create(main_thread, screen.frame_of(place, pixels), pixels, screen.scale)?;

    // What the pill is told arrives on another thread, which wakes this one.
    let (tell, told) = mpsc::channel();
    {
        let mut updates = updates;
        thread::spawn(move || {
            while let Some(update) = block_on(updates.next()) {
                if tell.send(update).is_err() {
                    return;
                }
                event_loop::soon(wake);
            }
        });
    }

    let mut motion = Motion::new(smooth);
    let mut cancelled = false;
    // Where the pointer is, counted from the top left corner of the pill.
    let mut pointer: Option<Point> = None;
    let mut frames = 0u32;
    let mut refused = false;
    let mut last: Option<Instant> = None;
    // When to draw next. Nothing if only something that happens draws.
    let mut next = Some(Instant::now());
    loop {
        let mut changed = false;
        for event in window.news() {
            match event {
                Happened::Moved(at) => {
                    let at = Some(on_the_pill(at, window.height, room));
                    changed |= pointer != at;
                    pointer = at;
                }
                Happened::Left => {
                    changed = true;
                    pointer = None;
                }
                Happened::Pressed(at) => {
                    changed = true;
                    let at = on_the_pill(at, window.height, room);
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
            }
        }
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
            match window.put(&painter.paint(&motion, pointer)) {
                Ok(()) => {}
                Err(error) if frames == 1 => return Err(error),
                // The dictation goes on, and the next frame may work.
                Err(error) if !refused => {
                    refused = true;
                    eprintln!("micfloat: the pill could not be drawn: {error}");
                }
                Err(_) => {}
            }
            if frames == 1 {
                window.raise();
                timing::mark("first frame presented");
            }
            next = motion.pause().map(|pause| now + pause);
        }
        wait(&app, next.map(|at| at.saturating_duration_since(Instant::now())));
    }
    Ok(cancelled)
}

/// Sleeps until macOS has an event or the time is over, and gives the event to
/// the window that it is for. Everything else that the main thread has to
/// answer is answered in here too.
fn wait(app: &NSApplication, patience: Option<Duration>) {
    autoreleasepool(|_| {
        // SAFETY: the name of the mode is set by the system and never changes,
        // and an event goes where macOS wants it to go.
        unsafe {
            let end = patience.map_or_else(
                || NSDate::distantFuture(),
                |patience| NSDate::dateWithTimeIntervalSinceNow(patience.as_secs_f64()),
            );
            let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&end),
                NSDefaultRunLoopMode,
                true,
            );
            if let Some(event) = event {
                app.sendEvent(&event);
            }
        }
    });
}

/// Ends the sleep of `wait`: an event of our own, which means nothing else.
extern "C" fn wake(_: *mut c_void) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    autoreleasepool(|_| {
        // SAFETY: an event of this type may say anything, also nothing.
        let event = unsafe {
            NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                NSEventType::ApplicationDefined,
                NSPoint::new(0.0, 0.0),
                NSEventModifierFlags::empty(),
                0.0,
                0,
                None,
                0,
                0,
                0,
            )
        };
        if let Some(event) = event {
            NSApplication::sharedApplication(main_thread).postEvent_atStart(&event, false);
        }
    });
}

/// What macOS says of a screen, in points. The points of all screens are
/// counted together, and upwards: the lower edge of a window is its place.
#[derive(Debug, Clone, Copy)]
struct Screen {
    whole: NSRect,
    /// Without the menu bar and the Dock.
    visible: NSRect,
    /// What the camera takes from the upper edge. The menu bar covers it, but
    /// a full screen has no menu bar.
    camera: f64,
    /// How many pixels a point is wide.
    scale: f64,
}

impl Screen {
    /// The screen with the window that has the keyboard: the user works there.
    fn of_the_user(main_thread: MainThreadMarker) -> Option<Self> {
        let screen = NSScreen::mainScreen(main_thread)
            .or_else(|| NSScreen::screens(main_thread).first_retained())?;
        // Older than macOS 12, and there is no Mac with a camera there.
        let camera = if screen.respondsToSelector(sel!(safeAreaInsets)) {
            // SAFETY: the screen knows the question.
            unsafe { screen.safeAreaInsets() }.top
        } else {
            0.0
        };
        Some(Self {
            whole: screen.frame(),
            visible: screen.visibleFrame(),
            camera,
            scale: screen.backingScaleFactor(),
        })
    }

    /// Where the pill may be: in pixels, counted downwards from the top left
    /// corner of this screen.
    fn free_part(&self) -> Area {
        let pixels = |points: f64| (points * self.scale).round() as i32;
        let above = (top(self.whole) - top(self.visible)).max(self.camera);
        let below = top(self.whole) - self.visible.origin.y;
        Area {
            x: pixels(self.visible.origin.x - self.whole.origin.x),
            y: pixels(above),
            width: pixels(self.visible.size.width),
            height: pixels(below - above),
        }
    }

    /// The same place as macOS counts it. It is a whole point, as a window
    /// between two pixels would not be sharp.
    fn frame_of(&self, place: (i32, i32), pixels: (u32, u32)) -> NSRect {
        let size = in_points(pixels, self.scale);
        let left = self.whole.origin.x + f64::from(place.0) / self.scale;
        let above = f64::from(place.1) / self.scale;
        let y = top(self.whole) - above - size.height;
        NSRect::new(NSPoint::new(left.round(), y.round()), size)
    }
}

/// The upper edge.
fn top(rect: NSRect) -> f64 {
    rect.origin.y + rect.size.height
}

fn in_points(pixels: (u32, u32), scale: f64) -> NSSize {
    NSSize::new(f64::from(pixels.0) / scale, f64::from(pixels.1) / scale)
}

/// Where a place in the window is on the pill, counted from its top left
/// corner. A measure of the pill is a point.
fn on_the_pill(at: NSPoint, height: f64, room: f32) -> Point {
    Point::new(at.x as f32 - room, (height - at.y) as f32 - room)
}

/// What the user did with the window, at a place in it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Happened {
    Moved(NSPoint),
    Left,
    Pressed(NSPoint),
}

declare_class!(
    /// The window. It says no when macOS offers it the keyboard.
    struct Panel;

    // SAFETY: a panel may have subclasses, and this one has no `Drop`.
    unsafe impl ClassType for Panel {
        #[inherits(NSWindow, NSResponder, NSObject)]
        type Super = NSPanel;
        type Mutability = MainThreadOnly;
        const NAME: &'static str = "MicFloatPill";
    }

    impl DeclaredClass for Panel {}

    unsafe impl Panel {
        #[method(canBecomeKeyWindow)]
        fn can_become_key_window(&self) -> bool {
            false
        }

        #[method(canBecomeMainWindow)]
        fn can_become_main_window(&self) -> bool {
            false
        }
    }
);

declare_class!(
    /// What is in the window. It notes what the pointer does.
    struct Content;

    // SAFETY: a view may have subclasses, and this one has no `Drop`.
    unsafe impl ClassType for Content {
        #[inherits(NSResponder, NSObject)]
        type Super = NSView;
        type Mutability = MainThreadOnly;
        const NAME: &'static str = "MicFloatPillContent";
    }

    impl DeclaredClass for Content {
        type Ivars = RefCell<Vec<Happened>>;
    }

    unsafe impl Content {
        /// The window is never the active one, and a click counts anyway.
        #[method(acceptsFirstMouse:)]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[method(mouseDown:)]
        fn mouse_down(&self, event: &NSEvent) {
            self.note(Happened::Pressed(place_of(event)));
        }

        #[method(mouseMoved:)]
        fn mouse_moved(&self, event: &NSEvent) {
            self.note(Happened::Moved(place_of(event)));
        }

        #[method(mouseEntered:)]
        fn mouse_entered(&self, event: &NSEvent) {
            self.note(Happened::Moved(place_of(event)));
        }

        #[method(mouseExited:)]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.note(Happened::Left);
        }
    }
);

impl Content {
    fn note(&self, what: Happened) {
        self.ivars().borrow_mut().push(what);
    }
}

/// The view fills the window, so its places are those of the window.
fn place_of(event: &NSEvent) -> NSPoint {
    // SAFETY: the events of the pointer have a place.
    unsafe { event.locationInWindow() }
}

struct Window {
    panel: Retained<Panel>,
    content: Retained<Content>,
    /// Holds the picture. The screen shows it with no more work for us.
    layer: Retained<AnyObject>,
    colors: CFRetained<CGColorSpace>,
    pixels: (u32, u32),
    /// In points.
    height: f64,
}

impl Window {
    /// Makes the window, which is not seen yet.
    fn create(
        main_thread: MainThreadMarker,
        frame: NSRect,
        pixels: (u32, u32),
        scale: f64,
    ) -> Result<Self, String> {
        // SAFETY: a constant of the system, which is there from the start.
        let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
            .ok_or("macOS does not know the colours")?;
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let panel = main_thread.alloc::<Panel>().set_ivars(());
        // SAFETY: the starts of the two classes, with what they ask for.
        let panel: Retained<Panel> = unsafe {
            msg_send_id![
                super(panel),
                initWithContentRect: frame,
                styleMask: style,
                backing: NSBackingStoreType::NSBackingStoreBuffered,
                defer: false
            ]
        };
        let inside = NSRect::new(NSPoint::new(0.0, 0.0), frame.size);
        let content = main_thread.alloc::<Content>().set_ivars(RefCell::default());
        let content: Retained<Content> =
            unsafe { msg_send_id![super(content), initWithFrame: inside] };

        // SAFETY: plain settings of a window that this function has made. The
        // panel keeps the view, and the view keeps the layer and the area.
        let layer = unsafe {
            // Else macOS gives the window back at its close, and so do we.
            panel.setReleasedWhenClosed(false);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(false);
            panel.setTitle(&NSString::from_str("MicFloat"));
            panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
            panel.setBecomesKeyOnlyIfNeeded(true);
            // The app of the pill is never the active one, so a panel would
            // stay hidden.
            panel.setHidesOnDeactivate(false);
            panel.setCanHide(false);
            // Above the menu bar, which nothing else covers.
            panel.setLevel(NSStatusWindowLevel);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );

            // First the layer and then the wish for one: so the layer is ours,
            // and macOS never draws into it.
            let layer: Retained<AnyObject> = msg_send_id![class!(CALayer), layer];
            let _: () = msg_send![&layer, setContentsScale: scale];
            let _: () = msg_send![&content, setLayer: &*layer];
            content.setWantsLayer(true);

            let watched: Retained<NSTrackingArea> =
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    inside,
                    NSTrackingAreaOptions::NSTrackingMouseEnteredAndExited
                        | NSTrackingAreaOptions::NSTrackingMouseMoved
                        | NSTrackingAreaOptions::NSTrackingActiveAlways
                        | NSTrackingAreaOptions::NSTrackingInVisibleRect,
                    Some(&content),
                    None,
                );
            content.addTrackingArea(&watched);
            layer
        };
        panel.setContentView(Some(&content));
        Ok(Self { panel, content, layer, colors, pixels, height: frame.size.height })
    }

    /// Everything that happened since the last call.
    fn news(&self) -> Vec<Happened> {
        self.content.ivars().take()
    }

    /// Shows this picture: four bytes for each pixel, as `Painter` makes them.
    fn put(&self, picture: &[u8]) -> Result<(), String> {
        let image = image(picture, self.pixels, &self.colors)
            .ok_or("macOS made no picture of it")?;
        let image: *const CGImage = &*image;
        // SAFETY: a layer takes an image of Core Graphics as an object, and
        // keeps it. Without the first two calls the old picture would fade
        // into the new one.
        unsafe {
            let transaction = class!(CATransaction);
            let _: () = msg_send![transaction, begin];
            let _: () = msg_send![transaction, setDisableActions: true];
            let _: () = msg_send![&self.layer, setContents: image.cast::<AnyObject>()];
            let _: () = msg_send![transaction, commit];
            let _: () = msg_send![transaction, flush];
        }
        Ok(())
    }

    /// Puts the window above the others and leaves the keyboard where it is.
    fn raise(&self) {
        // SAFETY: the call takes nothing.
        unsafe { self.panel.orderFrontRegardless() };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.panel.orderOut(None);
        // The process can live on for a moment without its event loop.
        // SAFETY: the call takes nothing.
        let _: () = unsafe { msg_send![class!(CATransaction), flush] };
    }
}

fn image(
    picture: &[u8],
    (width, height): (u32, u32),
    colors: &CGColorSpace,
) -> Option<CFRetained<CGImage>> {
    let (width, height) = (width as usize, height as usize);
    if picture.len() != width * height * 4 {
        return None;
    }
    let bytes = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(picture)))?;
    // SAFETY: the bytes are as many as the measures say, and the image keeps
    // them. Without a list there is nothing to decode.
    unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            width * 4,
            Some(colors),
            CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0),
            Some(&bytes),
            null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PillPosition;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    /// A MacBook: a menu bar of 38 points over the camera, and a Dock of 70.
    fn macbook() -> Screen {
        Screen {
            whole: rect(0.0, 0.0, 1512.0, 982.0),
            visible: rect(0.0, 70.0, 1512.0, 874.0),
            camera: 32.0,
            scale: 2.0,
        }
    }

    /// Where the medium pill is on this screen, without room around it.
    fn pill_at(screen: Screen, position: PillPosition) -> NSRect {
        let scale = screen.scale as i32;
        let window = (160 * scale, 44 * scale);
        let place = origin(position, window, 0, 24 * scale, screen.free_part());
        screen.frame_of(place, (window.0 as u32, window.1 as u32))
    }

    #[test]
    fn the_pill_keeps_clear_of_the_menu_bar_and_the_dock() {
        let screen = macbook();
        assert_eq!(screen.free_part(), Area { x: 0, y: 76, width: 3024, height: 1748 });
        // 24 above the Dock, and 24 below the menu bar.
        assert_eq!(pill_at(screen, PillPosition::Bottom), rect(676.0, 94.0, 160.0, 44.0));
        assert_eq!(pill_at(screen, PillPosition::Top), rect(676.0, 876.0, 160.0, 44.0));
        assert_eq!(pill_at(screen, PillPosition::TopRight), rect(1328.0, 876.0, 160.0, 44.0));
    }

    #[test]
    fn a_dock_at_the_side_moves_the_pill() {
        let screen = Screen { visible: rect(80.0, 0.0, 1432.0, 944.0), ..macbook() };
        assert_eq!(pill_at(screen, PillPosition::BottomLeft), rect(104.0, 24.0, 160.0, 44.0));
    }

    #[test]
    fn the_camera_stays_free_in_a_full_screen() {
        let screen = Screen { visible: rect(0.0, 0.0, 1512.0, 982.0), ..macbook() };
        assert_eq!(top(pill_at(screen, PillPosition::Top)), 982.0 - 32.0 - 24.0);
        assert_eq!(pill_at(screen, PillPosition::Bottom).origin.y, 24.0);
    }

    #[test]
    fn a_second_screen_has_places_and_a_scale_of_its_own() {
        // To the left of the first one, and lower.
        let screen = Screen {
            whole: rect(-1920.0, -200.0, 1920.0, 1080.0),
            visible: rect(-1920.0, -200.0, 1920.0, 1055.0),
            camera: 0.0,
            scale: 1.0,
        };
        assert_eq!(screen.free_part(), Area { x: 0, y: 25, width: 1920, height: 1055 });
        assert_eq!(pill_at(screen, PillPosition::TopLeft), rect(-1896.0, 787.0, 160.0, 44.0));
        assert_eq!(pill_at(screen, PillPosition::BottomRight), rect(-184.0, -176.0, 160.0, 44.0));
    }

    #[test]
    fn a_window_starts_at_a_whole_point_and_keeps_its_size() {
        let frame = macbook().frame_of((101, 33), (321, 89));
        assert_eq!(frame.origin.x.fract(), 0.0);
        assert_eq!(frame.origin.y.fract(), 0.0);
        assert_eq!(frame.size, NSSize::new(160.5, 44.5));
    }

    #[test]
    fn a_click_is_counted_from_the_top_of_the_pill() {
        // A pill of 44 points with 8 around it.
        let at = |x, y| on_the_pill(NSPoint::new(x, y), 60.0, 8.0);
        assert_eq!(at(8.0, 52.0), Point::new(0.0, 0.0));
        assert_eq!(at(20.0, 8.0), Point::new(12.0, 44.0));
        assert_eq!(at(0.0, 60.0), Point::new(-8.0, -8.0));
    }

    #[test]
    fn a_picture_has_to_have_every_pixel() {
        // SAFETY: a constant of the system.
        let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).unwrap();
        assert!(image(&[0; 24], (3, 2), &colors).is_some());
        assert!(image(&[0; 23], (3, 2), &colors).is_none());
    }
}
