//! What is typed in the search box of the Models page, and which models
//! that leaves.

use super::library::{Library, Status};
use super::word_list::Outcome;
use crate::models::{self, Model, languages};

const SEARCH: &str = "model-search";
/// The id of the search box, the only text field of the page.
pub const FIELDS: &[&str] = &[SEARCH];

#[derive(Debug, Clone)]
pub enum Action {
    /// The text of the search box changed.
    Typed(String),
    /// Puts the keyboard in the search box.
    Focus,
    /// Empties the search box, which shows all models again.
    Clear,
}

/// The models that the page lists, by their places in the catalogue and in
/// its order.
#[derive(Debug, Default, PartialEq)]
pub struct Listing {
    /// Downloaded and ready to use.
    pub on_computer: Vec<usize>,
    /// All others.
    pub to_download: Vec<usize>,
}

impl Listing {
    pub fn is_empty(&self) -> bool {
        self.on_computer.is_empty() && self.to_download.is_empty()
    }
}

#[derive(Default)]
pub struct ModelList {
    /// What is in the search box.
    pub search: String,
}

impl ModelList {
    pub fn act(&mut self, action: Action) -> Outcome {
        let mut outcome = Outcome::default();
        match action {
            Action::Typed(search) => self.search = search,
            Action::Focus => outcome.focus = Some(SEARCH),
            Action::Clear => {
                self.search.clear();
                // Ready for another try.
                outcome.focus = Some(SEARCH);
            }
        }
        outcome
    }

    /// The models that match what is typed: all of them while nothing is.
    pub fn listing(&self, library: &Library) -> Listing {
        let typed = words(&self.search);
        let mut listing = Listing::default();
        for (index, model) in models::ALL.iter().enumerate() {
            let status = library.status(index);
            if !matches(&typed, model, status) {
                continue;
            }
            if *status == Status::Installed {
                listing.on_computer.push(index);
            } else {
                listing.to_download.push(index);
            }
        }
        listing
    }
}

/// The words of a text in small letters. What is neither a letter nor a
/// digit stands between words.
fn words(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether every typed word is known about the model: in its name, its
/// author, its licence, its description, or the name or the code of one of
/// its languages. "downloaded" finds the models that are on this computer.
///
/// A typed word counts when a known word starts with it, so "arab" finds
/// Arabic. One or two letters must be the whole word, so that "fr" finds
/// French by its code, and not every word that starts like it.
fn matches(typed: &[String], model: &Model, status: &Status) -> bool {
    let mut known = Vec::new();
    for text in [model.name, model.author, model.licence, model.description] {
        known.extend(words(text));
    }
    for code in model.languages {
        known.push((*code).to_owned());
        known.extend(words(languages::name(code).unwrap_or_default()));
    }
    if *status == Status::Installed {
        known.push("downloaded".to_owned());
    }
    typed.iter().all(|typed| {
        let short = typed.chars().count() <= 2;
        known
            .iter()
            .any(|known| if short { known == typed } else { known.starts_with(typed) })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::channel::mpsc::unbounded;
    use std::fs;
    use std::path::PathBuf;

    const MISSING: Status = Status::Missing {
        downloaded: 0,
        problem: None,
    };

    fn place(id: &str) -> usize {
        models::ALL.iter().position(|model| model.id == id).unwrap()
    }

    /// The ids of the models that match what is typed, none of them
    /// downloaded.
    fn found(typed: &str) -> Vec<&'static str> {
        let typed = words(typed);
        models::ALL
            .iter()
            .filter(|model| matches(&typed, model, &MISSING))
            .map(|model| model.id)
            .collect()
    }

    /// A library with these models on the disk, as files that hold nothing.
    fn library(name: &str, installed: &[&str]) -> (Library, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-model-list-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        for id in installed {
            let model = models::find(id).unwrap();
            fs::create_dir_all(model.dir(&dir)).unwrap();
            for file in model.files {
                let on_disk = fs::File::create(model.dir(&dir).join(file.name)).unwrap();
                on_disk.set_len(file.size).unwrap();
            }
        }
        fs::create_dir_all(&dir).unwrap();
        let (sender, _) = unbounded();
        (Library::new(Some(dir.clone()), sender), dir)
    }

    fn typed(search: &str) -> ModelList {
        ModelList {
            search: search.into(),
        }
    }

    #[test]
    fn a_text_is_cut_into_words_in_small_letters() {
        assert_eq!(words("Parakeet TDT 0.6B v3"), ["parakeet", "tdt", "0", "6b", "v3"]);
        assert_eq!(words("  CC-BY-4.0, "), ["cc", "by", "4", "0"]);
        assert_eq!(words("Fran\u{e7}ais"), ["fran\u{e7}ais"]);
        assert!(words(" .,- ").is_empty());
        assert!(words("").is_empty());
    }

    #[test]
    fn nothing_typed_finds_every_model() {
        let all: Vec<&str> = models::ALL.iter().map(|model| model.id).collect();
        assert_eq!(found(""), all);
        assert_eq!(found("   "), all);
    }

    #[test]
    fn a_model_is_found_by_its_name_its_author_and_its_licence() {
        assert_eq!(found("tiny"), ["moonshine-tiny-en"]);
        assert_eq!(found("PARAKEET"), ["parakeet-tdt-0.6b-v2-en", "parakeet-tdt-0.6b-v3"]);
        assert_eq!(found("parakeet v3"), ["parakeet-tdt-0.6b-v3"]);
        assert_eq!(found("turbo"), ["whisper-large-v3-turbo"]);
        assert_eq!(found("nvidia"), ["parakeet-tdt-0.6b-v2-en", "parakeet-tdt-0.6b-v3"]);
        assert_eq!(
            found("openai"),
            ["whisper-base", "whisper-small", "whisper-large-v3-turbo"]
        );
        assert_eq!(found("cc-by"), ["parakeet-tdt-0.6b-v2-en", "parakeet-tdt-0.6b-v3"]);
        assert_eq!(found("community"), ["moonshine-base-ar"]);
        assert!(found("zebra").is_empty());
    }

    #[test]
    fn a_model_is_found_by_a_language_that_it_writes() {
        let arabic = [
            "whisper-base",
            "whisper-small",
            "whisper-large-v3-turbo",
            "moonshine-base-ar",
        ];
        assert_eq!(found("arabic"), arabic);
        assert_eq!(found("Arab"), arabic);
        assert_eq!(found("ar"), arabic);
        let french = [
            "parakeet-tdt-0.6b-v3",
            "whisper-base",
            "whisper-small",
            "whisper-large-v3-turbo",
        ];
        assert_eq!(found("french"), french);
        assert_eq!(found("fr"), french);
        // A language that only Whisper writes, with a name of two words.
        assert_eq!(found("haitian creole").len(), 3);
        assert_eq!(found("japanese").len(), 3);
        // Every model that writes English, and no other.
        let english: Vec<&str> = models::ALL
            .iter()
            .filter(|model| model.languages.contains(&"en"))
            .map(|model| model.id)
            .collect();
        assert_eq!(found("english"), english);
        assert_eq!(found("en"), english);
        assert!(!english.contains(&"moonshine-base-ar"));
    }

    #[test]
    fn every_typed_word_has_to_be_known() {
        assert_eq!(found("whisper small"), ["whisper-small"]);
        assert_eq!(found("moonshine"), ["moonshine-base-en", "moonshine-tiny-en", "moonshine-base-ar"]);
        assert_eq!(found("moonshine arabic"), ["moonshine-base-ar"]);
        assert_eq!(found("french nvidia"), ["parakeet-tdt-0.6b-v3"]);
        assert!(found("moonshine french").is_empty());
        assert!(found("whisper zebra").is_empty());
    }

    #[test]
    fn words_of_the_description_find_a_model_too() {
        assert_eq!(found("fast"), ["moonshine-base-en", "moonshine-tiny-en", "moonshine-base-ar"]);
        assert!(found("small").contains(&"moonshine-tiny-en"));
        assert!(found("small").contains(&"whisper-small"));
        assert_eq!(found("accurate"), ["parakeet-tdt-0.6b-v2-en", "whisper-large-v3-turbo"]);
        assert_eq!(found("weak pc"), ["moonshine-tiny-en", "whisper-small"]);
        assert_eq!(found("slow"), ["whisper-small", "whisper-large-v3-turbo"]);
        assert_eq!(found("light"), ["moonshine-base-en", "whisper-base", "moonshine-base-ar"]);
    }

    #[test]
    fn one_or_two_letters_have_to_be_a_whole_word() {
        // Not every model with a word that starts with "f", "fa" or "wh".
        assert!(found("f").is_empty());
        assert_eq!(found("fa"), found("persian"));
        assert!(found("wh").is_empty());
        assert_eq!(found("whi").len(), 3);
        assert_eq!(found("v3"), ["parakeet-tdt-0.6b-v3", "whisper-large-v3-turbo"]);
    }

    #[test]
    fn downloaded_models_come_first_and_are_found_by_that_word() {
        let (library, dir) = library("listing", &["moonshine-base-en", "whisper-small"]);
        let (base, small) = (place("moonshine-base-en"), place("whisper-small"));
        let all = typed("").listing(&library);
        assert_eq!(all.on_computer, [base, small]);
        let others: Vec<usize> = (0..models::ALL.len())
            .filter(|index| ![base, small].contains(index))
            .collect();
        assert_eq!(all.to_download, others);
        assert!(!all.is_empty());

        let downloaded = typed("downloaded").listing(&library);
        assert_eq!(downloaded.on_computer, [base, small]);
        assert!(downloaded.to_download.is_empty());

        let whisper = typed("Whisper").listing(&library);
        assert_eq!(whisper.on_computer, [small]);
        assert_eq!(
            whisper.to_download,
            [place("whisper-base"), place("whisper-large-v3-turbo")]
        );
        assert!(typed("zebra").listing(&library).is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn typing_and_clear_change_the_search() {
        let mut list = ModelList::default();
        let outcome = list.act(Action::Typed("fre".into()));
        assert_eq!(outcome, Outcome::default());
        assert_eq!(list.search, "fre");
        let outcome = list.act(Action::Clear);
        assert!(!outcome.changed);
        assert_eq!(outcome.focus, Some(SEARCH));
        assert!(list.search.is_empty());
        assert_eq!(list.act(Action::Focus).focus, Some(SEARCH));
    }
}
