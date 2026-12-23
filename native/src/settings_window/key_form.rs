//! What the Online page knows: the key that is being typed, what was found
//! out about it, and what the controls of the page do.

use std::fmt;
use std::thread;

use iced::futures::channel::mpsc::UnboundedSender;

use super::Message;
use super::word_list::Outcome;
use crate::linux;
use crate::linux::key_file::KeyFile;
use crate::online::{self, Failure, Provider};
use crate::settings::{Settings, Transcription};

/// The id of the text field for the key.
pub const FIELD: &str = "api-key";
pub const FIELDS: &[&str] = &[FIELD];

/// Something typed that is nobody else's business: it is not shown when a
/// message is printed.
#[derive(Clone, PartialEq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    /// A click on one of the two places where the voice can go.
    Choose(Transcription),
    /// The text of the field changed.
    Typed(Secret),
    /// Shows the key, or hides it again.
    ShowOrHide,
    Clear,
    /// Opens the page where the service hands out keys.
    GetKey,
    /// Asks the service about the key.
    Check,
    /// The answer to `Check`, with the number of the question.
    Checked(u32, Result<(), Failure>),
    /// Puts the keyboard in the field.
    Focus,
}

/// What the line under the field says, if not the usual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Note {
    /// Online was clicked, and there is no key.
    NeedsKey,
    Checking,
    Works,
    Refused,
    NoConnection,
    /// The service could not tell if the key is good.
    NotChecked,
    NotSaved,
    /// The key was taken out while Online was chosen.
    BackOffline,
}

pub struct KeyForm {
    pub key: String,
    /// Whether the key can be read on the screen.
    pub shown: bool,
    pub note: Option<Note>,
    /// Counts the questions to the service, to tell a late answer.
    question: u32,
    /// Nothing without a config directory.
    file: Option<KeyFile>,
    /// Makes the service to ask about a key.
    provider: fn(String) -> Box<dyn Provider>,
    messages: UnboundedSender<Message>,
}

impl KeyForm {
    /// Reads the key from the disk. `messages` takes the answers of the
    /// service.
    pub fn new(file: Option<KeyFile>, messages: UnboundedSender<Message>) -> Self {
        Self {
            key: file.as_ref().and_then(KeyFile::read).unwrap_or_default(),
            shown: false,
            note: None,
            question: 0,
            file,
            provider: online::provider,
            messages,
        }
    }

    pub fn has_key(&self) -> bool {
        !self.key.is_empty()
    }

    /// Does what a control says. Online is chosen in one place only: where
    /// the user clicks on it while there is a key.
    pub fn act(&mut self, action: Action, settings: &mut Settings) -> Outcome {
        let mut outcome = Outcome::default();
        match action {
            Action::Choose(Transcription::Online) if !self.has_key() => {
                self.note = Some(Note::NeedsKey);
                outcome.focus = Some(FIELD);
            }
            Action::Choose(place) => {
                outcome.changed = settings.transcription != place;
                settings.transcription = place;
                self.forget(Note::NeedsKey);
                self.forget(Note::BackOffline);
            }
            Action::Typed(Secret(key)) => outcome.changed = self.set_key(key.trim(), settings),
            Action::Clear => {
                outcome.changed = self.set_key("", settings);
                self.shown = false;
                outcome.focus = Some(FIELD);
            }
            Action::ShowOrHide => self.shown = !self.shown,
            Action::GetKey => linux::open_link(online::KEY_PAGE),
            Action::Check if !self.has_key() => {
                self.note = Some(Note::NeedsKey);
                outcome.focus = Some(FIELD);
            }
            Action::Check if self.note == Some(Note::Checking) => {}
            Action::Check => {
                self.question += 1;
                self.note = Some(Note::Checking);
                let question = self.question;
                let provider = (self.provider)(self.key.clone());
                let messages = self.messages.clone();
                // The answer can take a while, and the window must not wait.
                thread::spawn(move || {
                    let answer = provider.check();
                    if let Err(failure) = &answer {
                        eprintln!("micfloat-native: could not check the API key: {failure}");
                    }
                    let answer = Action::Checked(question, answer);
                    // Fails only when the window is gone.
                    let _ = messages.unbounded_send(Message::Online(answer));
                });
            }
            Action::Checked(question, answer) => {
                // An answer about a key that has changed since says nothing.
                if question == self.question && self.note == Some(Note::Checking) {
                    self.note = Some(match answer {
                        Ok(()) => Note::Works,
                        Err(Failure::KeyRefused) => Note::Refused,
                        Err(Failure::NoConnection(_)) => Note::NoConnection,
                        Err(Failure::TooSlow | Failure::Failed(_)) => Note::NotChecked,
                    });
                }
            }
            Action::Focus => outcome.focus = Some(FIELD),
        }
        outcome
    }

    /// Keeps the new key, on the disk too. Returns true if the settings
    /// changed: without a key, the voice stays on this computer.
    fn set_key(&mut self, key: &str, settings: &mut Settings) -> bool {
        if key == self.key {
            return false;
        }
        self.key = key.to_owned();
        // What was found out was about the old key.
        self.question += 1;
        self.note = None;
        let saved = match &self.file {
            Some(file) if key.is_empty() => file.delete(),
            Some(file) => file.save(key),
            None => Err(std::io::Error::other("there is no config directory")),
        };
        if let Err(error) = saved {
            eprintln!("micfloat-native: could not save the API key: {error}");
            self.note = Some(Note::NotSaved);
        }
        if key.is_empty() && settings.transcription == Transcription::Online {
            settings.transcription = Transcription::Offline;
            self.note = self.note.or(Some(Note::BackOffline));
            return true;
        }
        false
    }

    fn forget(&mut self, note: Note) {
        if self.note == Some(note) {
            self.note = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    /// A service that accepts the key "good" and refuses the others.
    struct Fake(String);

    impl Provider for Fake {
        fn check(&self) -> Result<(), Failure> {
            if self.0 == "good" {
                Ok(())
            } else {
                Err(Failure::KeyRefused)
            }
        }

        fn transcribe(&self, _: &[u8]) -> Result<String, Failure> {
            panic!("the Settings send no audio");
        }
    }

    /// A form with its key file in a directory of its own.
    fn form(name: &str) -> (KeyForm, PathBuf, UnboundedReceiver<Message>) {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-key-form-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("micfloat/speechmatics-key");
        let (sender, receiver) = unbounded();
        let mut form = KeyForm::new(Some(KeyFile::at(path.clone())), sender);
        form.provider = |key| Box::new(Fake(key));
        (form, path, receiver)
    }

    fn typed(key: &str) -> Action {
        Action::Typed(Secret(key.into()))
    }

    const ONLINE: Action = Action::Choose(Transcription::Online);
    const OFFLINE: Action = Action::Choose(Transcription::Offline);

    #[test]
    fn a_typed_key_is_saved_and_never_chooses_online() {
        let (mut form, path, _receiver) = form("typed");
        let mut settings = Settings::default();
        assert!(!form.has_key());
        for key in ["g", "go", " good \n"] {
            let outcome = form.act(typed(key), &mut settings);
            assert_eq!(outcome, Outcome::default());
            assert_eq!(settings, Settings::default());
        }
        assert_eq!(form.key, "good");
        assert_eq!(fs::read_to_string(&path).unwrap(), "good\n");
        // Nor does anything else but the click on Online.
        for action in [Action::ShowOrHide, Action::Check, Action::Focus, OFFLINE] {
            assert!(!form.act(action, &mut settings).changed);
            assert_eq!(settings.transcription, Transcription::Offline);
        }
        // The next window finds the key.
        let (sender, _) = unbounded();
        let again = KeyForm::new(Some(KeyFile::at(path.clone())), sender);
        assert_eq!(again.key, "good");
        assert!(!again.shown);
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn online_is_chosen_only_with_a_key() {
        let (mut form, path, _receiver) = form("choose");
        let mut settings = Settings::default();
        let outcome = form.act(ONLINE, &mut settings);
        assert!(!outcome.changed);
        assert_eq!(outcome.focus, Some(FIELD));
        assert_eq!(settings.transcription, Transcription::Offline);
        assert_eq!(form.note, Some(Note::NeedsKey));

        form.act(typed("a-key"), &mut settings);
        assert_eq!(form.note, None);
        assert!(form.act(ONLINE, &mut settings).changed);
        assert_eq!(settings.transcription, Transcription::Online);
        // A second click changes nothing more.
        assert!(!form.act(ONLINE, &mut settings).changed);
        assert!(form.act(OFFLINE, &mut settings).changed);
        assert_eq!(settings.transcription, Transcription::Offline);
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn without_its_key_online_goes_back_to_this_computer_and_stays_there() {
        for clear in [Action::Clear, typed("")] {
            let (mut form, path, _receiver) = form("clear");
            let mut settings = Settings::default();
            form.act(typed("a-key"), &mut settings);
            form.act(ONLINE, &mut settings);
            form.shown = true;

            assert!(form.act(clear, &mut settings).changed);
            assert_eq!(settings.transcription, Transcription::Offline);
            assert_eq!(form.note, Some(Note::BackOffline));
            assert!(!form.has_key() && !path.exists());
            // A new key does not bring Online back.
            assert!(!form.act(typed("another-key"), &mut settings).changed);
            assert_eq!(settings.transcription, Transcription::Offline);
            fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn check_asks_the_service_on_another_thread() {
        let (mut form, path, mut receiver) = form("check");
        let mut settings = Settings::default();
        // Without a key there is nothing to ask about.
        form.act(Action::Check, &mut settings);
        assert_eq!(form.note, Some(Note::NeedsKey));

        for (key, note) in [("good", Note::Works), ("bad", Note::Refused)] {
            form.act(typed(key), &mut settings);
            form.act(Action::Check, &mut settings);
            assert_eq!(form.note, Some(Note::Checking));
            let answer = loop {
                match receiver.try_recv() {
                    Ok(Message::Online(answer)) => break answer,
                    Ok(_) => panic!("not an answer"),
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            };
            assert!(!form.act(answer, &mut settings).changed);
            assert_eq!(form.note, Some(note));
        }
        assert_eq!(settings, Settings::default());
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_late_answer_about_an_older_key_is_ignored() {
        let (mut form, path, _receiver) = form("late");
        let mut settings = Settings::default();
        form.act(typed("bad"), &mut settings);
        // As `Check` leaves it, without the thread.
        form.question = 1;
        form.note = Some(Note::Checking);
        form.act(typed("good"), &mut settings);
        assert_eq!(form.note, None);
        form.act(Action::Checked(1, Err(Failure::KeyRefused)), &mut settings);
        assert_eq!(form.note, None);

        let answers = [
            (
                Err(Failure::NoConnection("details".into())),
                Note::NoConnection,
            ),
            (Err(Failure::Failed("details".into())), Note::NotChecked),
            (Ok(()), Note::Works),
        ];
        for (answer, note) in answers {
            form.note = Some(Note::Checking);
            form.act(Action::Checked(form.question, answer), &mut settings);
            assert_eq!(form.note, Some(note));
        }
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_key_that_cannot_be_saved_is_told() {
        let (sender, _receiver) = unbounded();
        let mut form = KeyForm::new(None, sender);
        let mut settings = Settings::default();
        form.act(typed("a-key"), &mut settings);
        assert_eq!(form.note, Some(Note::NotSaved));
    }

    #[test]
    fn the_key_is_not_in_what_a_message_prints() {
        let printed = format!("{:?}", typed("a-key"));
        assert!(!printed.contains("a-key"), "{printed}");
    }
}
