//! The font of the windows and of the pill. The few words in the pill need one
//! font. Left alone, the program opens every font file of the computer for
//! them: see `vendor/fontdb/MICFLOAT.md`.

use std::path::{Path, PathBuf};

/// The families that may be there, the best first, and their files.
const FAMILIES: [(&str, &str); 3] = [
    ("Segoe UI", "segoeui.ttf"),
    ("Tahoma", "tahoma.ttf"),
    ("Arial", "arial.ttf"),
];

/// From now on this process loads one font file instead of the fonts of the
/// system. Call it before the first text is drawn, and only in a process
/// that shows nothing but the pill.
// Nobody calls it until a later step brings the pill.
#[allow(dead_code)]
pub fn only_the_pills() {
    // Without a file all fonts are loaded.
    fontdb::instead_of_system_fonts(|| of_the_system().map(|(_, file)| file).into_iter().collect());
}

/// The font that Windows uses for its own windows, or a stand-in: the name
/// and the file.
pub fn of_the_system() -> Option<(&'static str, PathBuf)> {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
    first_in(&windows.join("Fonts"), |file| file.is_file())
}

fn first_in(dir: &Path, is_there: impl Fn(&Path) -> bool) -> Option<(&'static str, PathBuf)> {
    FAMILIES
        .iter()
        .map(|(family, file)| (*family, dir.join(file)))
        .find(|(_, file)| is_there(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_font_that_is_there_is_taken() {
        let dir = Path::new("C:\\Windows\\Fonts");
        let family = |there: &[&str]| {
            first_in(dir, |file| there.iter().any(|name| file == dir.join(name)))
                .map(|(family, _)| family)
        };
        assert_eq!(family(&["arial.ttf", "segoeui.ttf"]), Some("Segoe UI"));
        assert_eq!(family(&["arial.ttf", "tahoma.ttf"]), Some("Tahoma"));
        assert_eq!(family(&["arial.ttf"]), Some("Arial"));
        assert_eq!(family(&[]), None);
    }

    #[test]
    fn this_computer_has_one() {
        assert!(of_the_system().is_some());
    }
}
