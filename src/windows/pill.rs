//! The pill as a window of Windows. It is a layered window: every pixel says
//! itself how solid it is, and a click where nothing is drawn goes to the
//! window below. It lies above the other windows and never gets the keyboard.
//! `pill_motion` works out how the pill moves and `pill_look` draws it, as on
//! Linux, so the two look and move the same.

use std::cell::RefCell;
use std::io;
use std::mem;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use iced::Point;
use iced::futures::StreamExt;
use iced::futures::channel::mpsc::UnboundedReceiver;
use iced::futures::executor::block_on;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WAIT_FAILED, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW,
    HBITMAP, HDC, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow, SelectObject,
};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetMessageW, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MA_NOACTIVATE, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW,
    QS_ALLINPUT, RegisterClassW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WM_DESTROY, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_NULL, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::{REFUSED, Wake, color_scheme, fonts, milliseconds, wide};
use crate::meter::Level;
use crate::pill_look::{self, Look};
use crate::pill_motion::{self, Motion, Update, Voice};
use crate::pill_window::{Area, Painter, Target, origin, target_at};
use crate::settings::{self, PillColor};
use crate::timing;

/// The name of the kind of window that the pill is.
const CLASS: &str = "MicFloat pill";
/// How often the pill is put above the other windows again. Another window
/// that wants to be above all can cover it.
const RAISE_EVERY: Duration = Duration::from_millis(500);
/// The dots per inch of a screen that shows everything at 100%.
const PLAIN_DPI: f32 = 96.0;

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
    let _clock = FineClock::start();
    show(updates, level, chosen, on_finish, on_cancel)
        .map_err(|error| format!("could not show the pill: {error}"))
}

fn show(
    updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    chosen: settings::Pill,
    on_finish: impl Fn(),
    on_cancel: impl Fn(),
) -> io::Result<bool> {
    no_busy_pointer();
    // Only Auto has to know what the desktop looks like.
    let dark = chosen.color == PillColor::Auto && color_scheme::is_dark();
    let look = Look::new(chosen, dark);
    let size = look.size();
    // A pill that moves smoothly gets a window with room around it.
    let smooth = chosen.smooth_animations;
    let room = if smooth { look.room() } else { 0.0 };
    let (area, scale) = screen()?;
    let mut painter = Painter::new(look, room, scale);
    let pixels = painter.pixels();
    let place = origin(
        chosen.position,
        (pixels.0 as i32, pixels.1 as i32),
        (room * scale).round() as i32,
        (pill_look::MARGIN as f32 * scale).round() as i32,
        area,
    );
    let mut window = Window::create(place, pixels)?;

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
    let to_pill = |(x, y): (i16, i16)| {
        Point::new(
            f32::from(x) / scale - room,
            f32::from(y) / scale - room,
        )
    };
    let mut frames = 0u32;
    let mut refused = false;
    let mut last: Option<Instant> = None;
    // When to draw next. Nothing if only something that happens draws.
    let mut next = Some(Instant::now());
    let mut raise_at = Instant::now() + RAISE_EVERY;
    'pill: loop {
        let mut changed = false;
        for event in window.news() {
            match event {
                Happened::Moved(at) => {
                    let at = Some(to_pill(at));
                    // Windows also tells of a pointer that stands still.
                    changed |= pointer != at;
                    pointer = at;
                }
                Happened::Left => {
                    changed = true;
                    pointer = None;
                }
                Happened::Pressed(at) => {
                    changed = true;
                    match target_at(&look, &motion, size, to_pill(at)) {
                        Some(Target::Finish) => on_finish(),
                        Some(Target::Cancel) => {
                            cancelled = true;
                            on_cancel();
                            motion.leave();
                        }
                        None => {}
                    }
                }
                // Somebody closed the window from outside.
                Happened::Closed => break 'pill,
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
        if now >= raise_at {
            window.raise();
            raise_at = now + RAISE_EVERY;
        }
        let until = next.map_or(raise_at, |at| at.min(raise_at));
        wait(&wake, until.saturating_duration_since(Instant::now()));
    }
    Ok(cancelled)
}

/// Sleeps until the wake rings, Windows has a message, or the time is over.
fn wait(wake: &Wake, patience: Duration) {
    if patience.is_zero() {
        return;
    }
    // SAFETY: the pointer is that of one handle, which lives as long as the
    // call.
    let answer = unsafe {
        MsgWaitForMultipleObjectsEx(
            1,
            &wake.descriptor(),
            milliseconds(Some(patience)),
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };
    if answer == WAIT_FAILED {
        // The loop of the pill must not become a busy one.
        thread::sleep(patience.min(REFUSED));
    }
}

/// While this lives, Windows wakes a thread on time to the millisecond. Its
/// usual steps of 16 milliseconds would make the pill move at half the speed.
struct FineClock;

impl FineClock {
    fn start() -> Self {
        // SAFETY: the call takes a number.
        unsafe { timeBeginPeriod(1) };
        Self
    }
}

impl Drop for FineClock {
    fn drop(&mut self) {
        // SAFETY: this ends what `start` began.
        unsafe { timeEndPeriod(1) };
    }
}

/// Windows shows the pointer of a busy computer after the start of a program,
/// until the program waits for a message in this one way.
fn no_busy_pointer() {
    let mut message = MSG::default();
    // SAFETY: the message goes to this thread, so there is one to take, and
    // `message` is there to be written to.
    unsafe {
        if PostMessageW(null_mut(), WM_NULL, 0, 0) != 0 {
            GetMessageW(&mut message, null_mut(), WM_NULL, WM_NULL);
        }
    }
}

/// The part of a screen that the taskbar leaves free, and how many pixels one
/// measure of the pill is there. It is the screen with the window that the
/// user works in, or else the one with the pointer.
fn screen() -> io::Result<(Area, f32)> {
    let mut pointer = POINT::default();
    let mut about = MONITORINFO {
        cbSize: mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same_dpi) = (0, 0);
    // SAFETY: the calls may be asked about a window or a screen that is gone,
    // and the pointers are those of the variables above.
    unsafe {
        let window = GetForegroundWindow();
        let mut monitor = null_mut();
        if !window.is_null() {
            monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        }
        if monitor.is_null() {
            GetCursorPos(&mut pointer);
            monitor = MonitorFromPoint(pointer, MONITOR_DEFAULTTOPRIMARY);
        }
        if GetMonitorInfoW(monitor, &mut about) == 0 {
            return Err(io::Error::last_os_error());
        }
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same_dpi) != 0 {
            dpi = 0;
        }
    }
    Ok((area(about.rcWork), scale_of(dpi)))
}

pub(super) fn area(part: RECT) -> Area {
    Area {
        x: part.left,
        y: part.top,
        width: part.right - part.left,
        height: part.bottom - part.top,
    }
}

/// How many pixels one measure of the pill is on a screen with so many dots
/// per inch. 0 means that Windows did not tell.
fn scale_of(dpi: u32) -> f32 {
    if dpi == 0 { 1.0 } else { dpi as f32 / PLAIN_DPI }
}

/// The two numbers in the second value of a mouse message. The pointer can be
/// left of the window or above it, so they can be negative.
fn place_in(value: LPARAM) -> (i16, i16) {
    (value as i16, (value >> 16) as i16)
}

/// Writes a picture of `Painter::paint` the way Windows wants its pixels: blue,
/// green, red and how solid. Both have the colours multiplied by that.
fn for_windows(picture: &[u8], image: &mut [u8]) {
    for (from, to) in picture.chunks_exact(4).zip(image.chunks_exact_mut(4)) {
        to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
    }
}

/// What Windows told the window. The places are counted in pixels from its top
/// left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Happened {
    Moved((i16, i16)),
    Left,
    Pressed((i16, i16)),
    Closed,
}

thread_local! {
    /// What `on_message` has heard and the pill has not looked at yet. The two
    /// are on the same thread.
    static HAPPENED: RefCell<Vec<Happened>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    let happened = match message {
        // A click must not take the keyboard away from the user's app.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // Windows tells only once that the pointer has left, so it is
            // asked again at every move.
            // SAFETY: the pointer is that of the variable above.
            unsafe { TrackMouseEvent(&mut track) };
            Happened::Moved(place_in(second))
        }
        WM_MOUSELEAVE => Happened::Left,
        WM_LBUTTONDOWN => Happened::Pressed(place_in(second)),
        WM_DESTROY => Happened::Closed,
        // SAFETY: these are the values that Windows gave.
        _ => return unsafe { DefWindowProcW(window, message, first, second) },
    };
    HAPPENED.with_borrow_mut(|all| all.push(happened));
    0
}

/// The window of the pill, and the picture that Windows takes for it.
struct Window {
    id: HWND,
    context: HDC,
    bitmap: HBITMAP,
    /// The pixels of the bitmap.
    pixels: *mut u8,
    size: SIZE,
}

impl Window {
    /// Makes the window, without showing it yet.
    fn create(place: (i32, i32), (width, height): (u32, u32)) -> io::Result<Self> {
        let mut window = Self {
            id: window(place, (width as i32, height as i32))?,
            context: null_mut(),
            bitmap: null_mut(),
            pixels: null_mut(),
            size: SIZE {
                cx: width as i32,
                cy: height as i32,
            },
        };
        HAPPENED.with_borrow_mut(Vec::clear);
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative for a picture that starts with its top row.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the pointers are those of the variables here. What is made
        // belongs to `window`, which gives it back also if a step fails.
        unsafe {
            window.context = CreateCompatibleDC(null_mut());
            let mut pixels = null_mut();
            window.bitmap = CreateDIBSection(
                window.context,
                &about,
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            );
            if window.context.is_null() || window.bitmap.is_null() || pixels.is_null() {
                return Err(io::Error::last_os_error());
            }
            window.pixels = pixels.cast();
            SelectObject(window.context, window.bitmap);
        }
        Ok(window)
    }

    /// Shows a picture that `Painter::paint` made.
    fn put(&mut self, picture: &[u8]) -> io::Result<()> {
        let length = self.size.cx as usize * self.size.cy as usize * 4;
        // SAFETY: the bitmap has four bytes for each pixel and lives as long
        // as this, and nobody else writes to it.
        let image = unsafe { std::slice::from_raw_parts_mut(self.pixels, length) };
        for_windows(picture, image);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: the pointers are those of variables that live as long as the
        // call. A place that is missing means that the window stays there.
        let done = unsafe {
            UpdateLayeredWindow(
                self.id,
                null_mut(),
                null(),
                &self.size,
                self.context,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Shows the window above all others, without giving it the keyboard.
    fn raise(&self) {
        let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        // SAFETY: the call may be told of a window that is gone.
        unsafe { SetWindowPos(self.id, HWND_TOPMOST, 0, 0, 0, 0, how) };
    }

    /// What has happened since the last time.
    fn news(&self) -> Vec<Happened> {
        let mut message = MSG::default();
        // SAFETY: `message` is there to be written to, and is then as Windows
        // wrote it.
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
        HAPPENED.take()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this thread made the window, and what was not made is null,
        // which these calls refuse.
        unsafe {
            DestroyWindow(self.id);
            // The context goes first, as it holds the bitmap.
            DeleteDC(self.context);
            DeleteObject(self.bitmap);
        }
    }
}

fn window(place: (i32, i32), size: (i32, i32)) -> io::Result<HWND> {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    // SAFETY: the call may do without a name, and then means this program.
    let program = unsafe { GetModuleHandleW(null()) };
    let class = NAME.get_or_init(|| {
        let name = wide(CLASS);
        // SAFETY: the pointer of Windows itself comes from no program.
        let pointer = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program,
            hCursor: pointer,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        // SAFETY: the name ends in a zero, and Windows copies it. Without the
        // class there is no window, which is noticed below.
        unsafe { RegisterClassW(&class) };
        name
    });
    let title = wide("MicFloat");
    // SAFETY: the names end in a zero, and the rest may be missing.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            place.0,
            place.1,
            size.0,
            size.1,
            null_mut(),
            null_mut(),
            program,
            null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::keyboard::alone;
    use iced::futures::channel::mpsc::{UnboundedSender, unbounded};
    use std::path::Path;
    use std::thread::JoinHandle;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CAPTUREBLT, CreateCompatibleBitmap, GetDC, GetDIBits, ReleaseDC, SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, IsWindowVisible, SendMessageW, WM_CLOSE, WindowFromPoint,
    };

    #[test]
    fn a_screen_at_150_percent_has_144_dots_per_inch() {
        assert_eq!(scale_of(96), 1.0);
        assert_eq!(scale_of(144), 1.5);
        assert_eq!(scale_of(192), 2.0);
        assert_eq!(scale_of(0), 1.0);
    }

    #[test]
    fn a_screen_left_of_the_first_one_keeps_its_place() {
        let part = RECT {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 840,
        };
        let expected = Area {
            x: -1920,
            y: -200,
            width: 1920,
            height: 1040,
        };
        assert_eq!(area(part), expected);
    }

    #[test]
    fn a_place_can_be_outside_the_window() {
        assert_eq!(place_in(0x0014_00a0), (160, 20));
        assert_eq!(place_in(0xfffe_ffff), (-1, -2));
    }

    #[test]
    fn red_and_blue_change_places() {
        let mut image = [0; 8];
        for_windows(&[1, 2, 3, 4, 50, 60, 70, 80], &mut image);
        assert_eq!(image, [3, 2, 1, 4, 70, 60, 50, 80]);
    }

    /// A pill on the screen, on a thread of its own.
    struct Shown {
        tell: UnboundedSender<Update>,
        done: JoinHandle<Result<bool, String>>,
        id: isize,
        /// What the clicks asked for.
        asked: mpsc::Receiver<&'static str>,
    }

    fn shown() -> Shown {
        shown_as(settings::Pill::default(), Arc::default())
    }

    fn shown_as(chosen: settings::Pill, level: Arc<Level>) -> Shown {
        let (tell, updates) = unbounded();
        let (ask, asked) = mpsc::channel();
        let also_ask = ask.clone();
        let done = thread::spawn(move || {
            run(
                updates,
                level,
                chosen,
                move || ask.send("finish").unwrap(),
                move || also_ask.send("cancel").unwrap(),
            )
        });
        tell.unbounded_send(Update::Listening).unwrap();
        let class = wide(CLASS);
        let deadline = Instant::now() + Duration::from_secs(20);
        let id = loop {
            // SAFETY: the name ends in a zero, and any window may be asked.
            let id = unsafe {
                let id = FindWindowW(class.as_ptr(), null());
                if IsWindowVisible(id) != 0 { id } else { null_mut() }
            };
            if !id.is_null() {
                break id;
            }
            assert!(Instant::now() < deadline, "there is no pill");
            thread::sleep(Duration::from_millis(20));
        };
        // It has grown to its size.
        thread::sleep(Duration::from_millis(700));
        Shown {
            tell,
            done,
            id: id as isize,
            asked,
        }
    }

    impl Shown {
        fn rectangle(&self) -> RECT {
            let mut place = RECT::default();
            // SAFETY: the pointer is that of the variable above.
            assert_ne!(unsafe { GetWindowRect(self.id as HWND, &mut place) }, 0);
            place
        }

        /// Presses the left button so far from the left and in the middle.
        fn click(&self, part: f32) {
            let place = self.rectangle();
            let x = ((place.right - place.left) as f32 * part) as isize;
            let y = ((place.bottom - place.top) / 2) as isize;
            // SAFETY: the message carries only numbers.
            unsafe { SendMessageW(self.id as HWND, WM_LBUTTONDOWN, 0, x | y << 16) };
        }
    }

    #[test]
    fn the_pill_leaves_the_keyboard_and_the_room_around_it_alone() {
        let _alone = alone();
        // SAFETY: the call takes nothing.
        let front = || unsafe { GetForegroundWindow() } as isize;
        let before = front();
        let pill = shown();
        assert_eq!(front(), before);
        let place = pill.rectangle();
        let at = |x, y| {
            // SAFETY: the call takes numbers.
            unsafe { WindowFromPoint(POINT { x, y }) as isize }
        };
        let middle = (place.top + place.bottom) / 2;
        assert_eq!(at((place.left + place.right) / 2, middle), pill.id);
        // The first pixel of the window has nothing in it.
        assert_ne!(at(place.left, place.top), pill.id);
        pill.click(0.3);
        assert_eq!(pill.asked.recv_timeout(Duration::from_secs(5)), Ok("finish"));
        assert_eq!(front(), before);
        pill.tell.unbounded_send(Update::Close).unwrap();
        assert_eq!(pill.done.join().unwrap(), Ok(false));
    }

    #[test]
    fn a_click_on_the_cross_cancels() {
        let _alone = alone();
        let pill = shown();
        pill.click(0.88);
        assert_eq!(pill.asked.recv_timeout(Duration::from_secs(5)), Ok("cancel"));
        assert_eq!(pill.done.join().unwrap(), Ok(true));
    }

    /// Writes the part of the screen around the pill into a .bmp file.
    fn photograph(pill: &Shown, path: &Path) {
        let place = pill.rectangle();
        let around = 30;
        let (x, y) = (place.left - around, place.top - around);
        let width = place.right - place.left + 2 * around;
        let height = place.bottom - place.top + 2 * around;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        // SAFETY: `pixels` has room for the picture that `info` speaks of, and
        // what is made here is given back in the other order.
        unsafe {
            let screen = GetDC(null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let before = SelectObject(memory, bitmap);
            let how = SRCCOPY | CAPTUREBLT;
            assert_ne!(BitBlt(memory, 0, 0, width, height, screen, x, y, how), 0);
            SelectObject(memory, before);
            let to = pixels.as_mut_ptr().cast();
            let rows = GetDIBits(memory, bitmap, 0, height as u32, to, &mut info, DIB_RGB_COLORS);
            assert_eq!(rows, height);
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
        }
        let mut file = b"BM".to_vec();
        for number in [54 + pixels.len() as u32, 0, 54, 40, width as u32, height as u32] {
            file.extend(number.to_le_bytes());
        }
        file.extend([1, 0, 32, 0]);
        file.extend([0; 24]);
        file.extend(pixels);
        std::fs::write(path, file).unwrap();
    }

    /// Speaks for a while, or keeps silent.
    fn speak(level: &Level, loud: f32) {
        for step in 0..40 {
            // Words with gaps between them.
            let loud = if step % 8 < 6 { loud } else { 0.001 };
            level.set_from(&[loud, -loud]);
            thread::sleep(Duration::from_millis(40));
        }
    }

    /// For the eye: the workflow runs it by its name and keeps the pictures.
    #[test]
    #[ignore = "makes pictures, in the folder that MICFLOAT_PICTURES names"]
    fn pictures_of_the_pill() {
        let _alone = alone();
        let folder = std::env::var_os("MICFLOAT_PICTURES").expect("no folder for the pictures");
        let folder = Path::new(&folder);
        for (name, color) in [("cream", PillColor::Cream), ("graphite", PillColor::Graphite)] {
            let chosen = settings::Pill {
                color,
                ..settings::Pill::default()
            };
            let level = Arc::new(Level::default());
            let pill = shown_as(chosen, level.clone());
            let photo = |what: &str| photograph(&pill, &folder.join(format!("pill-{name}-{what}.bmp")));
            speak(&level, 0.001);
            photo("1-silence");
            speak(&level, 0.2);
            speak(&level, 0.2);
            photo("2-listening");
            for (update, what) in [
                (Update::Transcribing, "3-working"),
                (Update::Notice("Copied"), "4-copied"),
                (Update::Failed("No microphone"), "5-error"),
            ] {
                pill.tell.unbounded_send(update).unwrap();
                thread::sleep(Duration::from_millis(900));
                photo(what);
            }
            pill.tell.unbounded_send(Update::Close).unwrap();
            assert_eq!(pill.done.join().unwrap(), Ok(false));
        }
    }

    #[test]
    fn a_pill_that_is_closed_from_outside_did_not_cancel() {
        let _alone = alone();
        let pill = shown();
        // SAFETY: the message carries nothing.
        unsafe { SendMessageW(pill.id as HWND, WM_CLOSE, 0, 0) };
        assert_eq!(pill.done.join().unwrap(), Ok(false));
    }
}
