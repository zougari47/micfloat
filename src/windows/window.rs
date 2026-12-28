//! What iced leaves undone for the Settings window on Windows: its icon, a
//! title bar in the colours of the window, and a place where all of it is seen.

use std::mem;
use std::ptr::{self, null, null_mut};

use windows_sys::Win32::Foundation::{HANDLE, HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON,
    SM_CXSMICON, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_SETICON,
};
use windows_sys::core::BOOL;

use super::pill::area;
use crate::pill_window::Area;

/// The number that `build.rs` gives to the icon.
const ICON: u16 = 1;

/// Gives the window that has just opened its icon, in the size of the title
/// bar and in that of the taskbar, and moves it off the taskbar.
pub fn dress_window(window: u64) {
    let window = window as usize as HWND;
    // SAFETY: Windows checks the window. An icon that is asked for as shared
    // stays for as long as the program.
    unsafe {
        let dpi = GetDpiForWindow(window);
        for (which, measure) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let icon = icon(GetSystemMetricsForDpi(measure, dpi));
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
    fit(window);
}

/// Makes the title bar dark or light. Windows 10 before the year 2020 does not
/// know this, and keeps it light.
pub fn colour_title_bar(window: u64, dark: bool) {
    let dark = BOOL::from(dark);
    // SAFETY: Windows checks the window, and reads as many bytes as `dark` has.
    unsafe {
        DwmSetWindowAttribute(
            window as usize as HWND,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            mem::size_of::<BOOL>() as u32,
        )
    };
}

/// The icon of the program, so many pixels wide. Null if it has none.
fn icon(size: i32) -> HANDLE {
    // SAFETY: a small number stands for a name here. The call may do without
    // the name of the program, and then means this one.
    unsafe {
        let name = ptr::without_provenance(usize::from(ICON));
        LoadImageW(GetModuleHandleW(null()), name, IMAGE_ICON, size, size, LR_SHARED)
    }
}

/// Windows chooses the place of a new window without a look at its height. On
/// a small screen, or a large one at 150%, the end of it would be below the
/// taskbar.
fn fit(window: HWND) {
    let mut place = RECT::default();
    let mut about = MONITORINFO {
        cbSize: mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Windows checks the window, and the pointers are those of the
    // variables above.
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(window, &mut place) == 0 || GetMonitorInfoW(monitor, &mut about) == 0 {
            return;
        }
        let now = area(place);
        let new = fitted(now, area(about.rcWork));
        if new != now {
            let how = SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(window, null_mut(), new.x, new.y, new.width, new.height, how);
        }
    }
}

/// The window, moved as little as needed to lie in the free part of the screen,
/// and smaller only where that is too small for it.
fn fitted(window: Area, free: Area) -> Area {
    let width = window.width.min(free.width);
    let height = window.height.min(free.height);
    Area {
        x: window.x.clamp(free.x, free.x + free.width - width),
        y: window.y.clamp(free.y, free.y + free.height - height),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1008,
    };

    fn at(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_window_that_is_seen_whole_stays_where_it_is() {
        let window = at(78, 78, 776, 719);
        assert_eq!(fitted(window, FREE), window);
    }

    #[test]
    fn a_window_that_reaches_below_the_taskbar_moves_up() {
        assert_eq!(fitted(at(300, 400, 776, 719), FREE), at(300, 289, 776, 719));
    }

    #[test]
    fn a_window_that_is_taller_than_the_screen_gets_smaller() {
        assert_eq!(fitted(at(190, 190, 1162, 1070), FREE), at(190, 0, 1162, 1008));
    }

    #[test]
    fn a_screen_left_of_the_first_one_works_the_same() {
        let free = at(-1920, 40, 1920, 1040);
        assert_eq!(fitted(at(-500, 20, 776, 719), free), at(-776, 40, 776, 719));
    }

    #[test]
    fn the_program_has_its_icon() {
        for size in [16, 24, 32, 48, 256] {
            assert!(!icon(size).is_null(), "{size}");
        }
    }
}
