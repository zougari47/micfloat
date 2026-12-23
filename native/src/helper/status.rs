//! What the helper is doing, in a small file that the Settings window reads.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::linux::instance;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Not ready yet, or the desktop went away and is waited for.
    Starting,
    /// The desktop is asking the user to confirm the key.
    Asking,
    /// Waiting for the key, written as the desktop writes it, such as
    /// "Meta+M". Empty if the shortcut has no key.
    Ready(String),
    /// This desktop gives no global key, and the helper has ended.
    Unsupported,
}

impl Status {
    /// Tells the Settings window. It works without, so an error is only
    /// printed.
    pub fn write(&self) {
        let written = path().and_then(|path| {
            // Never half a line: the Settings may be reading.
            let new = path.with_extension("new");
            fs::write(&new, self.to_line())?;
            fs::rename(&new, &path)
        });
        if let Err(error) = written {
            eprintln!("micfloat-native: could not write the helper's status: {error}");
        }
    }

    /// What the helper last told, if it told anything.
    pub fn read() -> Option<Self> {
        Self::from_line(&fs::read_to_string(path().ok()?).ok()?)
    }

    fn to_line(&self) -> String {
        match self {
            Self::Starting => "starting\n".into(),
            Self::Asking => "asking\n".into(),
            Self::Ready(key) => format!("ready {key}\n"),
            Self::Unsupported => "unsupported\n".into(),
        }
    }

    fn from_line(line: &str) -> Option<Self> {
        let line = line.lines().next()?;
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "starting" => Some(Self::Starting),
            "asking" => Some(Self::Asking),
            "ready" => Some(Self::Ready(rest.trim().to_owned())),
            "unsupported" => Some(Self::Unsupported),
            _ => None,
        }
    }
}

pub fn path() -> io::Result<PathBuf> {
    instance::helper_file("status")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_read_as_it_was_written() {
        let all = [
            Status::Starting,
            Status::Asking,
            Status::Ready("Meta+M".into()),
            Status::Ready("Ctrl+Alt+Space".into()),
            Status::Ready(String::new()),
            Status::Unsupported,
        ];
        for status in all {
            assert_eq!(Status::from_line(&status.to_line()), Some(status));
        }
    }

    #[test]
    fn a_line_that_makes_no_sense_is_no_status() {
        for line in ["", "\n", "running", "Ready Meta+M"] {
            assert_eq!(Status::from_line(line), None, "{line:?}");
        }
        // A key with a name of two words.
        let ready = Status::Ready("Meta+Page Up".into());
        assert_eq!(Status::from_line("ready Meta+Page Up\nmore\n"), Some(ready));
    }
}
