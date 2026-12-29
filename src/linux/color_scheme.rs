//! Reads KDE's colour scheme and font from its config file, which costs
//! microseconds, instead of asking the desktop portal over D-Bus.

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime};

/// What the Settings window says of the colour Auto of the pill.
pub const AUTO: &str = "Auto follows your desktop: cream when it is light, graphite when it is dark.";

/// How often `watch` looks at the file's date.
const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// False when the desktop is not KDE or uses its light default.
pub fn is_dark() -> bool {
    read().is_some_and(|text| text_is_dark(&text))
}

/// The family of the font that the desktop's own windows use, if this is KDE.
pub fn ui_font() -> Option<String> {
    let text = read()?;
    // KDE leaves the line out while the font is its default.
    let family = value(&text, "[General]", "font=")
        .and_then(|font| font.split(',').next())
        .map(str::trim)
        .filter(|family| !family.is_empty())
        .unwrap_or("Noto Sans");
    Some(family.to_owned())
}

/// Calls `on_change`, from another thread, when the desktop switches between
/// light and dark.
pub fn watch(on_change: impl Fn(bool) + Send + 'static) {
    thread::spawn(move || {
        let mut dark = is_dark();
        let mut written = modified();
        loop {
            thread::sleep(WATCH_INTERVAL);
            let now = modified();
            if now == written {
                continue;
            }
            written = now;
            if is_dark() != dark {
                dark = !dark;
                on_change(dark);
            }
        }
    });
}

fn path() -> Option<PathBuf> {
    Some(super::config_dir()?.join("kdeglobals"))
}

fn read() -> Option<String> {
    std::fs::read_to_string(path()?).ok()
}

fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()?).ok()?.modified().ok()
}

fn text_is_dark(kdeglobals: &str) -> bool {
    window_background(kdeglobals)
        .is_some_and(|[r, g, b]| 0.299 * r + 0.587 * g + 0.114 * b < 128.0)
}

fn window_background(kdeglobals: &str) -> Option<[f32; 3]> {
    let value = value(kdeglobals, "[Colors:Window]", "BackgroundNormal=")?;
    let mut channels = value.split(',').map(|channel| channel.trim().parse().ok());
    Some([channels.next()??, channels.next()??, channels.next()??])
}

/// The text after `key`, which ends in `=`, in the given section.
fn value<'a>(kdeglobals: &'a str, section: &str, key: &str) -> Option<&'a str> {
    kdeglobals
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != section)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix(key))
}

#[cfg(test)]
mod tests {
    use super::{value, window_background};

    #[test]
    fn reads_the_window_section_only() {
        let text = "[Colors:View]\nBackgroundNormal=1,2,3\n\n[Colors:Window]\nBackgroundAlternate=9,9,9\nBackgroundNormal=32,35,38\n[Other]\n";
        assert_eq!(window_background(text), Some([32.0, 35.0, 38.0]));
        assert_eq!(
            window_background("[Colors:Window]\n[X]\nBackgroundNormal=1,2,3"),
            None
        );
        assert_eq!(window_background(""), None);
    }

    #[test]
    fn reads_the_font_line() {
        let text = "[General]\nfixed=Hack,10\nfont=Inter,10,-1,5,400,0\n";
        assert_eq!(value(text, "[General]", "font="), Some("Inter,10,-1,5,400,0"));
        assert_eq!(value("[General]\n", "[General]", "font="), None);
    }
}
