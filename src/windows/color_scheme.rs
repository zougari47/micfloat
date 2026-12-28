//! Whether the apps of Windows are light or dark, and the font that they use.

use std::io;
use std::thread;

use super::registry::{self, Watched};
use super::{Wake, fonts, wait_for};

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const NAME: &str = "AppsUseLightTheme";

/// What the Settings window says of the colour Auto of the pill.
pub const AUTO: &str = "Auto follows Windows: cream when apps are light, graphite when they are dark.";

/// False where Windows does not say, as light is its default.
pub fn is_dark() -> bool {
    number_is_dark(registry::number(KEY, NAME))
}

fn number_is_dark(light: Option<u32>) -> bool {
    light == Some(0)
}

/// The family of the font that the windows of the system use.
pub fn ui_font() -> Option<String> {
    fonts::of_the_system().map(|(family, _)| family.to_owned())
}

/// Calls `on_change`, from another thread, when the user switches between
/// light and dark.
pub fn watch(on_change: impl Fn(bool) + Send + 'static) {
    thread::spawn(move || {
        if let Err(error) = follow(on_change) {
            eprintln!("micfloat: cannot follow light and dark: {error}");
        }
    });
}

fn follow(on_change: impl Fn(bool)) -> io::Result<()> {
    let mut dark = is_dark();
    let key = Watched::open(KEY)?;
    let changed = Wake::new()?;
    loop {
        // Asked for before the look, so that no change falls in between.
        changed.quiet();
        key.tell(changed.descriptor())?;
        if is_dark() != dark {
            dark = !dark;
            on_change(dark);
        }
        wait_for(&[changed.descriptor()], None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_zero_is_dark() {
        assert!(number_is_dark(Some(0)));
        assert!(!number_is_dark(Some(1)));
        assert!(!number_is_dark(None));
    }
}
