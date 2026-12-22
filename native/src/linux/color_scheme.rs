//! Reads KDE's colour scheme from its config file, which costs microseconds,
//! instead of asking the desktop portal over D-Bus.

use std::path::PathBuf;

/// False when the desktop is not KDE or uses its light default.
pub fn is_dark() -> bool {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
    config
        .and_then(|dir| std::fs::read_to_string(dir.join("kdeglobals")).ok())
        .and_then(|text| window_background(&text))
        .is_some_and(|[r, g, b]| 0.299 * r + 0.587 * g + 0.114 * b < 128.0)
}

fn window_background(kdeglobals: &str) -> Option<[f32; 3]> {
    let value = kdeglobals
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Colors:Window]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("BackgroundNormal="))?;
    let mut channels = value.split(',').map(|channel| channel.trim().parse().ok());
    Some([channels.next()??, channels.next()??, channels.next()??])
}

#[cfg(test)]
mod tests {
    use super::window_background;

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
}
