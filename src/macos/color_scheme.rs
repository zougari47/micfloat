//! Whether macOS is light or dark, and the font of the windows.

use std::thread;
use std::time::Duration;

use objc2_core_foundation::{
    CFPreferencesAppSynchronize, CFPreferencesCopyAppValue, CFString,
    kCFPreferencesCurrentApplication,
};

use super::fonts;

/// Among the settings that all apps share. There is no such setting while
/// macOS is light. With "Auto" macOS changes it in the evening.
const NAME: &str = "AppleInterfaceStyle";

/// What the Settings window says of the colour Auto of the pill.
pub const AUTO: &str =
    "Auto follows your desktop: cream when it is light, graphite when it is dark.";

/// How often `watch` looks.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

pub fn is_dark() -> bool {
    // SAFETY: a constant of the system, which is there from the start.
    let app = unsafe { kCFPreferencesCurrentApplication };
    // Without this a program can go on seeing what it saw first.
    CFPreferencesAppSynchronize(app);
    let style = CFPreferencesCopyAppValue(&CFString::from_static_str(NAME), app);
    let style = style.and_then(|style| Some(style.downcast_ref::<CFString>()?.to_string()));
    style_is_dark(style.as_deref())
}

fn style_is_dark(style: Option<&str>) -> bool {
    style == Some("Dark")
}

/// The family of the font that the windows use.
pub fn ui_font() -> Option<String> {
    fonts::of_the_system().map(|(family, _)| family.to_owned())
}

/// Calls `on_change`, from another thread, when the user or the evening
/// switches between light and dark.
///
/// macOS tells of the change only where a loop of its own kind runs, so this
/// looks. Only the Settings window asks for it, and only while it is open.
pub fn watch(on_change: impl Fn(bool) + Send + 'static) {
    thread::spawn(move || {
        let mut dark = is_dark();
        loop {
            thread::sleep(WATCH_INTERVAL);
            if is_dark() != dark {
                dark = !dark;
                on_change(dark);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn only_the_word_dark_is_dark() {
        assert!(style_is_dark(Some("Dark")));
        assert!(!style_is_dark(Some("Light")));
        assert!(!style_is_dark(None));
    }

    #[test]
    fn it_is_what_the_system_says_in_a_terminal() {
        let said = Command::new("/usr/bin/defaults").args(["read", "-g", NAME]).output().unwrap();
        let said = String::from_utf8_lossy(&said.stdout);
        assert_eq!(is_dark(), said.trim() == "Dark");
    }
}
