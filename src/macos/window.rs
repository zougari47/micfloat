//! What iced leaves undone for the Settings window on macOS: an icon in the
//! Dock, the keys that close and minimise a window, and a place where all of
//! it is seen. The icon itself comes from the app bundle.

use iced::window::Window;
use iced::window::raw_window_handle::RawWindowHandle;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem, NSView,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};

/// Dresses the window that has just opened. It has to run on the thread of the
/// window, which is the main thread.
///
/// Not earlier: the app object of the process is made by winit, which wants it
/// to be one of its own kind. Whoever asks for it first makes it.
pub fn dress_window(window: &dyn Window) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main_thread);
    // The app bundle says "no icon in the Dock", which is right for the helper
    // and the pill. This window is an app like any other while it is open.
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    add_window_menu(&app, main_thread);

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit gives its own view, which lives as long as the window, and
    // this is the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    if let Some(window) = view.window() {
        if let Some(screen) = window.screen() {
            let (now, free) = (window.frame(), screen.visibleFrame());
            let new = fitted(now, free);
            if new != now {
                window.setFrame_display(new, true);
            }
        }
        window.makeKeyAndOrderFront(None);
    }
    // The user has just asked for this window, but a process that starts
    // without an icon in the Dock opens it behind the others.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
}

/// winit makes the menu of the app, with Hide and Quit. The usual keys for a
/// window need a menu too. There is no menu Edit: it would take Command+C and
/// Command+V away from the text fields, which know these keys themselves.
fn add_window_menu(app: &NSApplication, main_thread: MainThreadMarker) {
    let menu = |title: &str| {
        // SAFETY: the start of a menu, with a title as it asks for.
        unsafe { NSMenu::initWithTitle(main_thread.alloc(), &NSString::from_str(title)) }
    };
    let item = |title: &str, action: Option<Sel>, key: &str| -> Retained<NSMenuItem> {
        // SAFETY: every window knows the actions below, and the menu gives
        // them to the one in front.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                main_thread.alloc(),
                &NSString::from_str(title),
                action,
                &NSString::from_str(key),
            )
        }
    };
    // SAFETY: plain calls on the menu of this app.
    unsafe {
        let Some(bar) = app.mainMenu() else {
            return;
        };
        let windows = menu("Window");
        windows.addItem(&item("Minimise", Some(sel!(performMiniaturize:)), "m"));
        windows.addItem(&item("Close", Some(sel!(performClose:)), "w"));
        let place = item("Window", None, "");
        place.setSubmenu(Some(&windows));
        bar.addItem(&place);
    }
}

/// The window, moved as little as needed to lie in the free part of the screen,
/// and smaller only where that is too small for it.
fn fitted(window: NSRect, free: NSRect) -> NSRect {
    let width = window.size.width.min(free.size.width);
    let height = window.size.height.min(free.size.height);
    let x = window.origin.x.clamp(free.origin.x, free.origin.x + free.size.width - width);
    let y = window.origin.y.clamp(free.origin.y, free.origin.y + free.size.height - height);
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    #[test]
    fn the_window_lies_in_the_free_part_of_the_screen() {
        // A small MacBook with large text, and a Dock of 70 points.
        let free = rect(0.0, 70.0, 1024.0, 545.0);
        assert_eq!(fitted(rect(132.0, -30.0, 760.0, 708.0), free), rect(132.0, 70.0, 760.0, 545.0));
        // Under the menu bar of a larger one, and where it is right already.
        let free = rect(0.0, 70.0, 1512.0, 874.0);
        assert_eq!(fitted(rect(376.0, 300.0, 760.0, 708.0), free), rect(376.0, 236.0, 760.0, 708.0));
        assert_eq!(fitted(rect(376.0, 100.0, 760.0, 708.0), free), rect(376.0, 100.0, 760.0, 708.0));
    }
}
