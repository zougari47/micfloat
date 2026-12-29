//! The entry in the registry that makes Windows start the helper when the user
//! logs in. The user sees it in the Task Manager, and can switch it off there
//! as well, which Windows remembers in another place.

use std::io;
use std::path::Path;

use super::registry;

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "MicFloat";
/// Windows does not start a longer command from there.
const LONGEST_COMMAND: usize = 260;

/// Makes the helper start with the computer, as this program in the place
/// where it is installed.
pub fn enable() -> io::Result<()> {
    enable_in(KEY, super::program()?)
}

/// Stops the helper from starting with the computer.
pub fn disable() -> io::Result<()> {
    registry::delete(KEY, NAME)
}

fn enable_in(key: &str, program: &Path) -> io::Result<()> {
    let command = command(program).ok_or_else(|| {
        let program = program.display();
        io::Error::other(format!("{program} has a name that Windows cannot start at login"))
    })?;
    // Opening the Settings must not write the entry again and again.
    if registry::text(key, NAME).is_some_and(|old| old == command) {
        return Ok(());
    }
    registry::set_text(key, NAME, &command)
}

/// The program in quotes, as its place may have spaces, and its role. Nothing
/// if Windows would not start it.
fn command(program: &Path) -> Option<String> {
    let program = program.to_str().filter(|program| !program.contains('"'))?;
    let command = format!("\"{program}\" helper");
    (command.encode_utf16().count() <= LONGEST_COMMAND).then_some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_quoted_and_not_too_long() {
        assert_eq!(
            command(Path::new("C:\\Program Files\\MicFloat\\micfloat.exe")).unwrap(),
            "\"C:\\Program Files\\MicFloat\\micfloat.exe\" helper"
        );
        assert_eq!(command(Path::new("C:\\a\"b.exe")), None);
        // Nine characters are not the name.
        let longest = "a".repeat(LONGEST_COMMAND - 9);
        assert!(command(Path::new(&longest)).is_some());
        assert_eq!(command(Path::new(&format!("{longest}a"))), None);
    }

    #[test]
    fn enabling_writes_the_entry_and_follows_the_program() {
        let key = registry::TestKey::new("autostart");
        for place in ["C:\\one\\micfloat.exe", "C:\\one\\micfloat.exe", "D:\\two\\micfloat.exe"] {
            let program = Path::new(place);
            enable_in(&key.0, program).unwrap();
            assert_eq!(registry::text(&key.0, NAME), command(program));
        }
        assert!(enable_in(&key.0, Path::new("a\"b")).is_err());
        registry::delete(&key.0, NAME).unwrap();
        assert_eq!(registry::text(&key.0, NAME), None);
    }
}
