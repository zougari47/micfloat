//! The clipboard, seen from the dictation process.
//!
//! On Wayland a process can only offer text for as long as it lives, and the
//! clipboard has to outlive the dictation. A second process, started from the
//! same program, therefore owns it: see `clipboard_server`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// The hidden argument that starts the clipboard process.
pub const SERVER_ARGUMENT: &str = "serve-clipboard";

/// What the dictation tells the clipboard process, over its stdin.
#[derive(Debug, PartialEq)]
pub enum Request {
    /// Offer this text until an app has read it, then put back what was there.
    Paste(String),
    /// Offer this text until something else is copied.
    Copy(String),
    /// The paste keys are about to be pressed.
    Typing,
}

impl Request {
    pub fn encode(&self) -> Vec<u8> {
        let (tag, text) = match self {
            Self::Paste(text) => (b'p', text.as_str()),
            Self::Copy(text) => (b'c', text.as_str()),
            Self::Typing => (b't', ""),
        };
        let mut bytes = vec![tag];
        bytes.extend((text.len() as u64).to_le_bytes());
        bytes.extend(text.as_bytes());
        bytes
    }

    /// Takes the first complete request out of `buffer`.
    pub fn take(buffer: &mut Vec<u8>) -> Option<Self> {
        let length = u64::from_le_bytes(buffer.get(1..9)?.try_into().ok()?);
        let end = 9 + usize::try_from(length).ok()?;
        let text = String::from_utf8_lossy(buffer.get(9..end)?).into_owned();
        let tag = buffer[0];
        buffer.drain(..end);
        Some(match tag {
            b'p' => Self::Paste(text),
            b'c' => Self::Copy(text),
            _ => Self::Typing,
        })
    }
}

/// Answers of the clipboard process, one per line on its stdout.
pub mod answer {
    /// The text is on the clipboard.
    pub const READY: &str = "ready";
    /// An app has read the text after the paste keys.
    pub const READ: &str = "read";
    /// No app did, so the text stays on the clipboard.
    pub const UNREAD: &str = "unread";
}

pub struct Clipboard {
    // Not waited for: it is meant to outlive this process.
    _server: Child,
    requests: ChildStdin,
    answers: BufReader<ChildStdout>,
}

impl Clipboard {
    /// Starts the clipboard process, which begins by saving what the user has
    /// on the clipboard. It ends by itself if it is never given a text.
    pub fn open() -> Result<Self, String> {
        // The file that this process runs, even after an update has put a new
        // one in its place: the two talk to each other, so they have to be of
        // the same version.
        let mut server = Command::new("/proc/self/exe")
            .arg(SERVER_ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("could not start the clipboard process: {error}"))?;
        let requests = server.stdin.take().expect("stdin is piped");
        let answers = BufReader::new(server.stdout.take().expect("stdout is piped"));
        Ok(Self {
            _server: server,
            requests,
            answers,
        })
    }

    /// Puts the text on the clipboard for a paste that follows at once.
    pub fn offer_for_paste(&mut self, text: &str) -> Result<(), String> {
        self.send(&Request::Paste(text.to_owned()))?;
        self.expect_ready()
    }

    /// Puts the text on the clipboard until something else is copied.
    pub fn copy(&mut self, text: &str) -> Result<(), String> {
        self.send(&Request::Copy(text.to_owned()))?;
        self.expect_ready()
    }

    /// Call right before the paste keys are pressed.
    pub fn typing(&mut self) -> Result<(), String> {
        self.send(&Request::Typing)
    }

    /// Waits until the text was read. False means that no app wanted it, and
    /// that it stays on the clipboard.
    pub fn was_read(&mut self) -> Result<bool, String> {
        match self.answer()?.as_str() {
            answer::READ => Ok(true),
            answer::UNREAD => Ok(false),
            other => Err(format!("unexpected clipboard answer: {other}")),
        }
    }

    fn send(&mut self, request: &Request) -> Result<(), String> {
        self.requests
            .write_all(&request.encode())
            .map_err(|error| format!("the clipboard process is gone: {error}"))
    }

    fn expect_ready(&mut self) -> Result<(), String> {
        match self.answer()?.as_str() {
            answer::READY => Ok(()),
            // An error message of the clipboard process.
            other => Err(other.to_owned()),
        }
    }

    fn answer(&mut self) -> Result<String, String> {
        let mut line = String::new();
        match self.answers.read_line(&mut line) {
            Ok(0) => Err("the clipboard process ended".into()),
            Ok(_) => Ok(line.trim_end().to_owned()),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Request;

    #[test]
    fn requests_survive_arriving_in_pieces() {
        let text = "Déjà vu, \"quoted\"\nsecond line 🎤".to_owned();
        let sent = [
            Request::Paste(text.clone()),
            Request::Typing,
            Request::Copy(text),
        ];
        let mut received = Vec::new();
        let mut buffer = Vec::new();
        for byte in sent.iter().flat_map(Request::encode) {
            buffer.push(byte);
            received.extend(Request::take(&mut buffer));
        }
        assert_eq!(received, sent);
        assert!(buffer.is_empty());
    }
}
