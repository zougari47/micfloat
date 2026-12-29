//! The font of the windows and of the pill. The few words in the pill need one
//! font. Left alone, the program opens every font file of the computer for
//! them: see `vendor/fontdb/MICFLOAT.md`.

use std::path::{Path, PathBuf};

/// The families that every Mac has, the best first, and their files. The font
/// of macOS itself is not among them: apps are not meant to ask for it by
/// name, and all its weights are in one variable file.
const FAMILIES: [(&str, &str); 3] = [
    ("Helvetica Neue", "HelveticaNeue.ttc"),
    ("Helvetica", "Helvetica.ttc"),
    ("Arial", "Supplemental/Arial.ttf"),
];

/// From now on this process loads one font file instead of the fonts of the
/// system. Call it before the first text is drawn, and only in a process
/// that shows nothing but the pill.
// The pill calls it, which a later step makes.
#[allow(dead_code)]
pub fn only_the_pills() {
    // Without a file all fonts are loaded.
    fontdb::instead_of_system_fonts(|| of_the_system().map(|(_, file)| file).into_iter().collect());
}

/// The font for the windows: the name and the file.
pub fn of_the_system() -> Option<(&'static str, PathBuf)> {
    first_in(Path::new("/System/Library/Fonts"), |file| file.is_file())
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
        let dir = Path::new("/Fonts");
        let family = |there: &[&str]| {
            first_in(dir, |file| there.iter().any(|name| file == dir.join(name)))
                .map(|(family, _)| family)
        };
        assert_eq!(family(&["Helvetica.ttc", "HelveticaNeue.ttc"]), Some("Helvetica Neue"));
        assert_eq!(family(&["Supplemental/Arial.ttf"]), Some("Arial"));
        assert_eq!(family(&[]), None);
    }

    #[test]
    fn the_file_of_this_computer_holds_the_family() {
        let (family, file) = of_the_system().unwrap();
        let mut fonts = fontdb::Database::new();
        fonts.load_font_file(file).unwrap();
        let mut families = fonts.faces().flat_map(|face| &face.families);
        assert!(families.any(|(name, _)| name == family));
    }
}
