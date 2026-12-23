//! The file that makes the desktop start the helper when the user logs in.
//! Every desktop reads these files from the same place, in the same form.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Named after the app, so that the desktop puts both in one group.
const NAME: &str = "com.alpha.micfloat.native.helper.desktop";

/// Makes the helper start with the computer, as this program in the place
/// where it is now.
pub fn enable() -> io::Result<()> {
    enable_in(&path()?, &std::env::current_exe()?)
}

/// Stops the helper from starting with the computer.
pub fn disable() -> io::Result<()> {
    disable_in(&path()?)
}

fn enable_in(path: &Path, program: &Path) -> io::Result<()> {
    let entry = entry(program).ok_or_else(|| {
        let program = program.display();
        io::Error::other(format!(
            "{program} has a name that the desktop cannot start"
        ))
    })?;
    // Opening the Settings must not write the file again and again.
    if fs::read_to_string(path).is_ok_and(|old| old == entry) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, entry)
}

fn disable_in(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn path() -> io::Result<PathBuf> {
    let config = super::config_dir().ok_or_else(|| io::Error::other("HOME is not set"))?;
    Ok(config.join("autostart").join(NAME))
}

/// The text of the file. Nothing if the place of the program cannot be
/// written in such a file.
fn entry(program: &Path) -> Option<String> {
    let program = quoted(program.to_str()?)?;
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=MicFloat helper\n\
         Comment=Waits for the key that starts a dictation\n\
         Exec={program} helper\n\
         Icon=audio-input-microphone\n\
         Terminal=false\n\
         StartupNotify=false\n\
         NoDisplay=true\n"
    ))
}

/// The name as one word of an `Exec` line: in quotes, with a backslash
/// before the characters that mean something in quotes. A backslash itself
/// is doubled once more, as in every text of such a file.
fn quoted(program: &str) -> Option<String> {
    let mut word = String::from('"');
    for character in program.chars() {
        match character {
            '"' | '`' | '$' => word.extend(['\\', '\\', character]),
            '\\' => word.push_str("\\\\\\\\"),
            // The desktop puts things in the place of one percent sign.
            '%' => word.push_str("%%"),
            character if character.is_control() => return None,
            character => word.push(character),
        }
    }
    word.push('"');
    Some(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory of its own for each test.
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-autostart-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn the_entry_starts_the_helper_and_stays_out_of_the_menu() {
        let entry = entry(Path::new("/home/me/.local/bin/micfloat-native")).unwrap();
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(entry.contains("\nExec=\"/home/me/.local/bin/micfloat-native\" helper\n"));
        assert!(entry.contains("\nNoDisplay=true\n"));
        assert!(entry.ends_with('\n'));
    }

    #[test]
    fn odd_characters_in_the_place_of_the_program_are_escaped() {
        assert_eq!(quoted("/opt/My Apps/mic").unwrap(), "\"/opt/My Apps/mic\"");
        assert_eq!(quoted("/a/100%/mic").unwrap(), "\"/a/100%%/mic\"");
        assert_eq!(quoted("/a/$HOME/`b`").unwrap(), r#""/a/\\$HOME/\\`b\\`""#);
        assert_eq!(quoted(r#"/a/"b"\c"#).unwrap(), r#""/a/\\"b\\"\\\\c""#);
        assert_eq!(quoted("/a/b\nc"), None);
        assert_eq!(entry(Path::new("/a/b\nc")), None);
    }

    #[test]
    fn enabling_writes_the_file_once_and_disabling_removes_it() {
        let dir = dir("switch");
        // The directory does not exist yet.
        let path = dir.join("autostart").join(NAME);
        let program = Path::new("/usr/bin/micfloat-native");
        enable_in(&path, program).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, entry(program).unwrap());

        // The same again leaves the file alone.
        let written = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        enable_in(&path, program).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);

        // The program moved: the file follows.
        let moved = Path::new("/home/me/.local/bin/micfloat-native");
        enable_in(&path, moved).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), entry(moved).unwrap());

        disable_in(&path).unwrap();
        assert!(!path.exists());
        // There is nothing to remove the second time.
        disable_in(&path).unwrap();
        assert!(enable_in(&path, Path::new("/a/b\nc")).is_err());
        assert!(!path.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
