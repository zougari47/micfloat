//! Brings the text into the app that has the keyboard. A placeholder: a later
//! step replaces it.

/// Where the text went.
#[derive(Debug)]
// Never made until a later step replaces this file.
#[allow(dead_code)]
pub enum Outcome {
    /// The app has read the text.
    Pasted,
    /// The text waits on the clipboard.
    Copied,
}

pub struct Delivery;

impl Delivery {
    /// Gets ready while the user still talks. `paste` is false when the user
    /// wants the text copied only.
    pub fn prepare(_paste: bool) -> Self {
        Self
    }

    /// `on_question` is called when the system asks the user something.
    pub fn deliver(self, _text: &str, _on_question: impl Fn()) -> Result<Outcome, String> {
        Err("pasting does not work on Windows yet".into())
    }
}
