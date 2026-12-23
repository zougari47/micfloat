//! The font of the pill. The few words in the pill need one font. Left
//! alone, the program opens every font file of the computer for them, which
//! takes a second or two when the disk has not read them lately: see
//! `vendor/fontdb/MICFLOAT.md`.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;

use crate::timing;

/// The families that the words of the pill were drawn with when all fonts
/// were loaded, in the order in which they were tried: the one that the
/// text library calls sans-serif, and then its stand-ins.
const FAMILIES: &str = "Open Sans,Noto Sans,DejaVu Sans,FreeSans";

/// From now on this process loads one font file instead of the fonts of the
/// system. Call it before the first text is drawn, and only in a process
/// that shows nothing but the pill.
pub fn only_the_pills() {
    fontdb::instead_of_system_fonts(files);
    // Found out while the pill appears, so that its first words do not
    // wait for it.
    thread::spawn(files);
}

/// The font file of the pill, found out once. Empty if nobody can tell:
/// then all fonts are loaded, as before.
fn files() -> Vec<PathBuf> {
    static FILES: OnceLock<Vec<PathBuf>> = OnceLock::new();
    FILES
        .get_or_init(|| {
            let file = find();
            match &file {
                Some(file) => timing::mark(&format!("pill font is {}", file.display())),
                None => timing::mark("pill font not found, all fonts are loaded"),
            }
            file.into_iter().collect()
        })
        .clone()
}

/// Asks fontconfig for the first of the families that is installed. It
/// answers from its cache and opens no font. Where none of them is
/// installed it names the font that it would use instead.
fn find() -> Option<PathBuf> {
    let wanted = format!("{FAMILIES}:weight=regular:slant=roman:width=normal");
    let answer = Command::new("fc-match")
        .args(["--format", "%{file}\n", &wanted])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|answer| answer.status.success())?;
    file_in(&String::from_utf8_lossy(&answer.stdout))
}

/// The file that fontconfig named: one line with a whole path.
fn file_in(answer: &str) -> Option<PathBuf> {
    let file = PathBuf::from(answer.lines().next()?.trim());
    file.is_absolute().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_fontconfig_is_one_whole_path() {
        let file = "/usr/share/fonts/TTF/OpenSans-Regular.ttf";
        assert_eq!(file_in(&format!("{file}\n")), Some(PathBuf::from(file)));
        assert_eq!(file_in(&format!("  {file}  \nmore\n")), Some(PathBuf::from(file)));
        // Nothing, or something that is not a place on the disk.
        for answer in ["", "\n", "OpenSans-Regular.ttf\n", "Fontconfig error\n"] {
            assert_eq!(file_in(answer), None, "{answer:?}");
        }
    }

    #[test]
    fn the_font_is_found_once_and_is_a_file_where_fontconfig_is_installed() {
        let files = files();
        assert!(files.len() <= 1);
        assert!(files.iter().all(|file| file.is_file()), "{files:?}");
        assert_eq!(super::files(), files);
    }
}
