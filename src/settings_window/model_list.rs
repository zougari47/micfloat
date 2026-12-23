//! What is typed in the search box of the Models page, which models that
//! leaves, and the language that the user fixes for a model.

use std::fmt;

use super::library::{Library, Status};
use super::word_list::Outcome;
use crate::models::{self, Model, languages};
use crate::settings::Settings;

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
    /// A language was picked for the model in use.
    Language(Language),
    /// The left or the right arrow key on the list of languages: the
    /// language before, or with `true` the one after.
    Step(bool),
    /// Enter on the list of languages. The arrow keys change it.
    Nothing,
}

/// What the list of languages offers: one language by its code, or nothing,
/// with which the model finds the language out by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Language(pub Option<&'static str>);

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            None => "Detect by itself",
            Some(code) => languages::name(code).unwrap_or(code),
        })
    }
}

impl Language {
    /// What the list offers for this model: to find the language out, then
    /// its languages by their names. Nothing for a model that cannot be
    /// told a language.
    pub fn choices(model: &Model) -> Vec<Self> {
        let mut codes = model.kind.languages_to_tell().to_vec();
        if codes.is_empty() {
            return Vec::new();
        }
        codes.sort_by_key(|code| languages::name(code).unwrap_or(code));
        let languages = codes.into_iter().map(|code| Self(Some(code)));
        std::iter::once(Self(None)).chain(languages).collect()
    }

    /// What the settings choose for this model.
    pub fn chosen(model: &Model, settings: &Settings) -> Self {
        Self(model.kind.language(settings.language.as_deref()))
    }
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
    pub fn act(&mut self, action: Action, settings: &mut Settings) -> Outcome {
        let mut outcome = Outcome::default();
        match action {
            Action::Typed(search) => self.search = search,
            Action::Focus => outcome.focus = Some(SEARCH),
            Action::Clear => {
                self.search.clear();
                // Ready for another try.
                outcome.focus = Some(SEARCH);
            }
            Action::Language(language) => outcome.changed = choose(language, settings),
            Action::Step(forward) => {
                let Some(model) = models::find(&settings.model) else {
                    return outcome;
                };
                let choices = Language::choices(model);
                let chosen = Language::chosen(model, settings);
                let place = choices.iter().position(|choice| *choice == chosen);
                let next = match (place, forward) {
                    (Some(place), true) => place + 1,
                    (Some(place), false) => place.saturating_sub(1),
                    (None, _) => 0,
                };
                if let Some(language) = choices.get(next) {
                    outcome.changed = choose(*language, settings);
                }
            }
            Action::Nothing => {}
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

/// Writes the language into the settings, if the model in use can be told
/// one. Returns true if the settings changed.
fn choose(language: Language, settings: &mut Settings) -> bool {
    let can_be_told = models::find(&settings.model)
        .is_some_and(|model| !model.kind.languages_to_tell().is_empty());
    let language = language.0.map(str::to_owned);
    if !can_be_told || settings.language == language {
        return false;
    }
    settings.language = language;
    true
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
    fn typing_and_clear_change_only_the_search() {
        let mut settings = Settings::default();
        let mut list = ModelList::default();
        let outcome = list.act(Action::Typed("fre".into()), &mut settings);
        assert_eq!(outcome, Outcome::default());
        assert_eq!(list.search, "fre");
        let outcome = list.act(Action::Clear, &mut settings);
        assert!(!outcome.changed);
        assert_eq!(outcome.focus, Some(SEARCH));
        assert!(list.search.is_empty());
        assert_eq!(list.act(Action::Focus, &mut settings).focus, Some(SEARCH));
        assert_eq!(list.act(Action::Nothing, &mut settings), Outcome::default());
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_list_of_languages_starts_with_detect_and_goes_by_name() {
        let whisper = models::find("whisper-base").unwrap();
        let choices = Language::choices(whisper);
        assert_eq!(choices.len(), 100);
        assert_eq!(choices[0], Language(None));
        assert_eq!(choices[0].to_string(), "Detect by itself");
        let names: Vec<String> = choices[1..].iter().map(Language::to_string).collect();
        assert!(names.is_sorted());
        assert_eq!(names[0], "Afrikaans");
        assert_eq!(names[2], "Amharic");
        assert_eq!(names[3], "Arabic");
        assert!(choices.contains(&Language(Some("fr"))));
        // These find the language out, or know one: there is nothing to choose.
        for id in ["moonshine-base-en", "parakeet-tdt-0.6b-v3", "moonshine-base-ar"] {
            assert!(Language::choices(models::find(id).unwrap()).is_empty(), "{id}");
        }
    }

    #[test]
    fn a_language_is_kept_for_a_model_that_can_be_told_one() {
        let mut list = ModelList::default();
        let mut settings = Settings {
            model: "whisper-small".into(),
            ..Settings::default()
        };
        let whisper = models::find("whisper-small").unwrap();
        assert_eq!(Language::chosen(whisper, &settings), Language(None));
        let french = Action::Language(Language(Some("fr")));
        assert!(list.act(french.clone(), &mut settings).changed);
        assert_eq!(settings.language.as_deref(), Some("fr"));
        assert_eq!(Language::chosen(whisper, &settings), Language(Some("fr")));
        // The same choice again changes nothing.
        assert!(!list.act(french.clone(), &mut settings).changed);
        assert!(list.act(Action::Language(Language(None)), &mut settings).changed);
        assert_eq!(settings.language, None);

        // A code that the user wrote and no model knows shows as "detect".
        settings.language = Some("klingon".into());
        assert_eq!(Language::chosen(whisper, &settings), Language(None));

        // Moonshine cannot be told a language: the choice stays as it is.
        let mut settings = Settings::default();
        assert!(!list.act(french, &mut settings).changed);
        assert!(!list.act(Action::Step(true), &mut settings).changed);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_arrow_keys_go_through_the_languages_and_stop_at_the_ends() {
        let mut list = ModelList::default();
        let mut settings = Settings {
            model: "whisper-base".into(),
            ..Settings::default()
        };
        // Before "detect" there is nothing.
        assert!(!list.act(Action::Step(false), &mut settings).changed);
        assert_eq!(settings.language, None);
        assert!(list.act(Action::Step(true), &mut settings).changed);
        assert_eq!(settings.language.as_deref(), Some("af"));
        assert!(list.act(Action::Step(true), &mut settings).changed);
        assert_eq!(settings.language.as_deref(), Some("sq"));
        assert!(list.act(Action::Step(false), &mut settings).changed);
        assert!(list.act(Action::Step(false), &mut settings).changed);
        assert_eq!(settings.language, None);
        // After the last language there is nothing either.
        settings.language = Some("yo".into());
        assert!(!list.act(Action::Step(true), &mut settings).changed);
        assert_eq!(settings.language.as_deref(), Some("yo"));
    }
}
