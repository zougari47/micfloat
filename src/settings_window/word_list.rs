//! What is being typed on the My words page, and what its controls do.

use crate::settings::Settings;
use crate::words::{self, Added};

const HEARD: &str = "heard";
const WRITE: &str = "write";
/// The ids of the two text fields, in the order that Tab visits them.
pub const FIELDS: &[&str] = &[HEARD, WRITE];

#[derive(Debug, Clone)]
pub enum Action {
    /// The text of the first or the second field changed.
    Heard(String),
    Write(String),
    /// Puts the keyboard in a field, by its place in `FIELDS`.
    Focus(usize),
    Add,
    /// Takes a pair out, by its place in the list.
    Delete(usize),
}

/// A line under the fields about what Add just did.
#[derive(Debug, PartialEq)]
pub enum Hint {
    Refused(&'static str),
    Replaced(String),
}

/// What an action leads to.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    /// The settings changed and want saving.
    pub changed: bool,
    /// The id of the field that the keyboard goes to.
    pub focus: Option<&'static str>,
}

#[derive(Default)]
pub struct WordList {
    pub heard: String,
    pub write: String,
    pub hint: Option<Hint>,
}

impl WordList {
    pub fn act(&mut self, action: Action, settings: &mut Settings) -> Outcome {
        let mut outcome = Outcome::default();
        match action {
            Action::Heard(heard) => self.heard = heard,
            Action::Write(write) => self.write = write,
            Action::Focus(field) => {
                outcome.focus = FIELDS.get(field).copied();
                return outcome;
            }
            Action::Add => {
                // Ready for the next pair, or for another try.
                outcome.focus = Some(HEARD);
                match words::add(&mut settings.words, &self.heard, &self.write) {
                    None => {
                        self.hint = Some(Hint::Refused(
                            "First type the word the way MicFloat writes it.",
                        ));
                        return outcome;
                    }
                    Some(added) => {
                        outcome.changed = true;
                        let heard = std::mem::take(&mut self.heard);
                        self.write.clear();
                        self.hint = (added == Added::Replaced).then(|| {
                            let heard = heard.split_whitespace().collect::<Vec<_>>().join(" ");
                            Hint::Replaced(format!(
                                "Replaced the pair you had for \u{201c}{heard}\u{201d}."
                            ))
                        });
                        return outcome;
                    }
                }
            }
            Action::Delete(index) => {
                if index < settings.words.len() {
                    settings.words.remove(index);
                    outcome.changed = true;
                }
            }
        }
        self.hint = None;
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(heard: &str, write: &str) -> WordList {
        WordList {
            heard: heard.into(),
            write: write.into(),
            hint: None,
        }
    }

    #[test]
    fn add_puts_the_pair_in_the_settings_and_empties_the_fields() {
        let mut settings = Settings::default();
        let mut list = typed(" mic float", "MicFloat ");
        let outcome = list.act(Action::Add, &mut settings);
        assert!(outcome.changed);
        assert_eq!(outcome.focus, Some(HEARD));
        assert_eq!(settings.words.len(), 1);
        assert_eq!(settings.words[0].heard, "mic float");
        assert_eq!(settings.words[0].write, "MicFloat");
        assert!(list.heard.is_empty() && list.write.is_empty());
        assert_eq!(list.hint, None);
    }

    #[test]
    fn add_without_heard_changes_nothing_and_says_why() {
        let mut settings = Settings::default();
        let mut list = typed("  ", "MicFloat");
        let outcome = list.act(Action::Add, &mut settings);
        assert!(!outcome.changed);
        assert!(settings.words.is_empty());
        assert_eq!(list.write, "MicFloat");
        assert!(matches!(list.hint, Some(Hint::Refused(_))));
        // The hint goes away with the next key.
        list.act(Action::Heard("m".into()), &mut settings);
        assert_eq!(list.hint, None);
    }

    #[test]
    fn add_for_the_same_heard_tells_that_the_older_pair_is_gone() {
        let mut settings = Settings::default();
        typed("Tory", "Tori").act(Action::Add, &mut settings);
        let mut list = typed("tory", "Tauri");
        assert!(list.act(Action::Add, &mut settings).changed);
        assert_eq!(settings.words.len(), 1);
        assert_eq!(settings.words[0].write, "Tauri");
        let hint = "Replaced the pair you had for \u{201c}tory\u{201d}.";
        assert_eq!(list.hint, Some(Hint::Replaced(hint.into())));
    }

    #[test]
    fn delete_takes_one_pair_out() {
        let mut settings = Settings::default();
        typed("a", "1").act(Action::Add, &mut settings);
        typed("b", "2").act(Action::Add, &mut settings);
        let mut list = WordList::default();
        assert!(list.act(Action::Delete(0), &mut settings).changed);
        assert_eq!(settings.words.len(), 1);
        assert_eq!(settings.words[0].heard, "a");
        assert!(!list.act(Action::Delete(5), &mut settings).changed);
    }
}
