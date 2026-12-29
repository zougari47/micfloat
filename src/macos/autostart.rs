//! The file that makes macOS start the helper when the user logs in: a launch
//! agent. The user sees it in the System Settings under Login Items, and can
//! switch it off there as well, which macOS remembers in another place.
//!
//! macOS reads the file at login. Nobody asks it to start the helper earlier:
//! the Settings window does that itself.
//!
//! The file names the program that wrote it. From the app that is
//! `MicFloat.app/Contents/MacOS/micfloat` in the place of the app. A program
//! outside the bundle works less well: macOS does not know it as MicFloat, and
//! it cannot ask for the microphone. `AssociatedBundleIdentifiers` with the id
//! of the app makes the System Settings show its name and icon.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::APP_ID;

/// The name of the agent for macOS, and of its file.
const LABEL: &str = "com.alpha.micfloat.helper";

/// Makes the helper start with the computer, as this program in the place
/// where it is installed.
pub fn enable() -> io::Result<()> {
    enable_in(&path()?, super::program()?)
}

/// Stops the helper from starting with the computer.
pub fn disable() -> io::Result<()> {
    disable_in(&path()?)
}

fn enable_in(path: &Path, program: &Path) -> io::Result<()> {
    let agent = agent(program).ok_or_else(|| {
        let program = program.display();
        io::Error::other(format!("{program} has a name that macOS cannot start at login"))
    })?;
    // Opening the Settings must not write the file again and again: macOS
    // tells the user about each new one.
    if fs::read_to_string(path).is_ok_and(|old| old == agent) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, agent)
}

fn disable_in(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn path() -> io::Result<PathBuf> {
    let home = super::home().ok_or_else(|| io::Error::other("HOME is not set"))?;
    Ok(home.join(format!("Library/LaunchAgents/{LABEL}.plist")))
}

/// The text of the file. Nothing if the place of the program cannot be
/// written in such a file.
///
/// `Interactive` says that the user waits for this program: macOS slows down
/// other agents, and with them the dictations that they start.
fn agent(program: &Path) -> Option<String> {
    let program = escaped(program.to_str()?)?;
    Some(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>AssociatedBundleIdentifiers</key>
	<string>{APP_ID}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
		<string>helper</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#
    ))
}

/// The text as it stands in XML, which has no way to write control characters.
fn escaped(text: &str) -> Option<String> {
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn macos_reads_the_place_of_the_program_from_the_file() {
        let dir = std::env::temp_dir().join(format!("micfloat-agent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // The folder does not exist on a new Mac.
        let path = dir.join("LaunchAgents/test.plist");
        // The second time nothing changes, and then the program has moved.
        for program in ["/one/micfloat", "/one/micfloat", "/Apps & <more>/M\"ic'Flöat"] {
            enable_in(&path, Path::new(program)).unwrap();
            let read = Command::new("/usr/bin/plutil")
                .args(["-extract", "ProgramArguments.0", "raw", "-o", "-"])
                .arg(&path)
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&read.stdout).trim_end(), program);
        }
        assert!(enable_in(&path, Path::new("/a\nb")).is_err());
        disable_in(&path).unwrap();
        assert!(!path.exists());
        disable_in(&path).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_file_is_not_written_again_and_again() {
        let path = std::env::temp_dir().join(format!("micfloat-agent-{}.plist", std::process::id()));
        let program = Path::new("/one/micfloat");
        enable_in(&path, program).unwrap();
        let mut closed = fs::metadata(&path).unwrap().permissions();
        closed.set_readonly(true);
        fs::set_permissions(&path, closed).unwrap();
        // Writing would fail now.
        enable_in(&path, program).unwrap();
        assert!(enable_in(&path, Path::new("/two/micfloat")).is_err());
        disable_in(&path).unwrap();
    }
}
