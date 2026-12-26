//! The speech models the user can choose from, where each one comes from,
//! and what is on the disk. Nothing here downloads anything.
//!
//! The list itself is in `catalogue`: to add a model, add one entry there.

mod catalogue;
pub mod languages;

use std::fs;
use std::path::{Path, PathBuf};

use crate::pieces;
pub use catalogue::ALL;

/// The model that is chosen until the user chooses another.
pub const DEFAULT: &str = "moonshine-base-en";

/// How a model is built, which decides how its files are loaded and what
/// they are called on the disk: see `transcribe`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Moonshine,
    /// A NeMo transducer: an encoder, a decoder and a joiner.
    Parakeet,
    /// An encoder and a decoder of Whisper, which knows many languages.
    Whisper,
}

impl Kind {
    /// Parakeet comes before Whisper: a folder is asked for the files of
    /// each kind in this order, and a Parakeet has all the files of a
    /// Whisper, and a joiner.
    pub const ALL: [Self; 3] = [Self::Moonshine, Self::Parakeet, Self::Whisper];

    /// The seconds of the longest piece of speech that a model of this kind
    /// takes at once.
    pub const fn longest_piece(self) -> f32 {
        match self {
            Self::Moonshine | Self::Parakeet => pieces::LONGEST,
            // Whisper hears 30 seconds at a time, and the library drops what
            // comes after 29.5. A piece also gets a little silence added.
            Self::Whisper => 28.0,
        }
    }

    /// The languages that a model of this kind can be told to expect. The
    /// other kinds know one language, or find it out by themselves.
    pub const fn languages_to_tell(self) -> &'static [&'static str] {
        match self {
            Self::Whisper => languages::WHISPER,
            Self::Moonshine | Self::Parakeet => &[],
        }
    }

    /// The language to tell a model of this kind: the wanted one, if such a
    /// model can be told it. No other code may reach the library, which ends
    /// the program on a language that the model does not know.
    pub fn language(self, wanted: Option<&str>) -> Option<&'static str> {
        let wanted = wanted?;
        let known = self.languages_to_tell();
        known.iter().copied().find(|code| *code == wanted)
    }
}

/// A model on the disk, with what it takes to load it.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub dir: PathBuf,
    pub kind: Kind,
    /// The language to expect, from `Kind::language`. Nothing: the model
    /// finds it out by itself, or knows only one.
    pub language: Option<&'static str>,
}

pub struct Model {
    /// Also the name of its directory, and what the settings file holds.
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub licence: &'static str,
    /// The languages it writes, by their codes in `languages`.
    pub languages: &'static [&'static str],
    /// A line or two that help to choose. The card says the languages
    /// itself. The search box looks through these words too, so a model is
    /// found by "fast" or "small" only if its description says so.
    pub description: &'static str,
    /// A page about the files, for the user to read.
    pub source: &'static str,
    pub kind: Kind,
    pub files: &'static [RemoteFile],
}

/// One file of a model. The address names a fixed revision, so the size and
/// the SHA-256 stay true.
pub struct RemoteFile {
    /// Its name on the disk, by which the loader asks for it. The address
    /// ends with it, and may have more before it: the Whisper files are
    /// called after their size there.
    pub name: &'static str,
    pub size: u64,
    /// In lowercase hex.
    pub sha256: &'static str,
    pub url: &'static str,
    /// Another place with the same bytes, tried when `url` fails.
    pub backup: Option<&'static str>,
}

/// The model of the catalogue with this id.
pub fn find(id: &str) -> Option<&'static Model> {
    ALL.iter().find(|model| model.id == id)
}

/// The end of the name of a file that is not whole yet.
pub const UNFINISHED: &str = ".partial";

impl Model {
    /// Its languages in a few words: the names of up to three, or else how
    /// many there are.
    pub fn languages_shown(&self) -> String {
        if self.languages.len() > 3 {
            return format!("{} languages", self.languages.len());
        }
        let names: Vec<&str> = self
            .languages
            .iter()
            .map(|code| languages::name(code).unwrap_or(code))
            .collect();
        names.join(", ")
    }

    /// The bytes of all its files.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Where the model is once it is whole. `models` holds all models.
    pub fn dir(&self, models: &Path) -> PathBuf {
        models.join(self.id)
    }

    /// Where its files are collected during a download.
    pub fn part_dir(&self, models: &Path) -> PathBuf {
        models.join(format!("{}.part", self.id))
    }

    /// True if every file is there with the right size. The contents were
    /// checked when they were downloaded, and are not read again.
    pub fn is_installed(&self, models: &Path) -> bool {
        let dir = self.dir(models);
        self.files.iter().all(|file| file.is_in(&dir))
    }

    /// The bytes that a download has brought so far.
    pub fn downloaded(&self, models: &Path) -> u64 {
        let dir = self.part_dir(models);
        let sizes = self.files.iter().map(|file| {
            if file.is_in(&dir) {
                file.size
            } else {
                let unfinished = dir.join(format!("{}{UNFINISHED}", file.name));
                size_of(&unfinished).map_or(0, |size| size.min(file.size))
            }
        });
        sizes.sum()
    }

    /// Removes the model and what a download has brought of it.
    pub fn delete(&self, models: &Path) -> std::io::Result<()> {
        for dir in [self.dir(models), self.part_dir(models)] {
            if let Err(error) = fs::remove_dir_all(&dir)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error);
            }
        }
        Ok(())
    }
}

impl RemoteFile {
    /// True if the directory has a file with this name and size.
    pub fn is_in(&self, dir: &Path) -> bool {
        size_of(&dir.join(self.name)) == Some(self.size)
    }
}

/// The bytes of everything in the directory of the models.
pub fn disk_use(models: &Path) -> u64 {
    let files_in = |dir: &Path| {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
    };
    files_in(models)
        .flat_map(|dir| files_in(&dir))
        .filter_map(|file| size_of(&file))
        .sum()
}

fn size_of(file: &Path) -> Option<u64> {
    let facts = fs::metadata(file).ok()?;
    facts.is_file().then(|| facts.len())
}

/// For example "141 MB". A megabyte is a million bytes, as on the web pages
/// the models come from.
pub fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes + 500_000) / 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory of its own for each test.
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-models-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SMALL: Model = Model {
        id: "small",
        name: "Small",
        author: "Nobody",
        licence: "MIT",
        languages: languages::ENGLISH,
        description: "For tests.",
        source: "https://example.org/small",
        kind: Kind::Moonshine,
        files: &[
            RemoteFile {
                name: "a.bin",
                size: 5,
                sha256: "",
                url: "https://example.org/a.bin",
                backup: None,
            },
            RemoteFile {
                name: "b.txt",
                size: 3,
                sha256: "",
                url: "https://example.org/b.txt",
                backup: None,
            },
        ],
    };

    #[test]
    fn the_catalogue_is_sound() {
        assert_eq!(ALL[0].id, DEFAULT);
        // The bytes that a download brings, as the page of each model says.
        let sizes = [
            ("moonshine-base-en", 141_313_910),
            ("moonshine-tiny-en", 44_256_550),
            ("parakeet-tdt-0.6b-v2-en", 661_288_526),
            ("parakeet-tdt-0.6b-v3", 671_607_391),
            ("whisper-base", 160_609_290),
            ("whisper-small", 375_485_327),
            ("whisper-large-v3-turbo", 1_036_613_791),
            ("moonshine-base-ar", 141_314_070),
        ];
        let listed: Vec<(&str, u64)> = ALL.iter().map(|model| (model.id, model.size())).collect();
        assert_eq!(listed, sizes);
        for (index, model) in ALL.iter().enumerate() {
            assert!(ALL[..index].iter().all(|other| other.id != model.id));
            let plain = |letter: char| letter.is_ascii_alphanumeric() || "-.".contains(letter);
            assert!(model.id.chars().all(plain) && !model.id.starts_with('.'));
            assert!(model.source.starts_with("https://"));
            for words in [model.name, model.author, model.licence, model.description] {
                assert!(!words.is_empty() && words.trim() == words, "{words}");
            }
            assert!(model.description.ends_with('.'), "{}", model.id);
            assert!(!model.languages.is_empty());
            for (index, code) in model.languages.iter().enumerate() {
                assert!(languages::name(code).is_some(), "{code}");
                assert!(!model.languages[..index].contains(code), "{code}");
            }
            assert!(!model.files.is_empty());
            for (index, file) in model.files.iter().enumerate() {
                assert!(
                    model.files[..index]
                        .iter()
                        .all(|other| other.name != file.name)
                );
                assert!(!file.name.contains('/') && !file.name.ends_with(UNFINISHED));
                assert!(file.size > 0);
                assert_eq!(file.sha256.len(), 64);
                let hex = |letter: char| letter.is_ascii_digit() || ('a'..='f').contains(&letter);
                assert!(file.sha256.chars().all(hex));
                for url in std::iter::once(file.url).chain(file.backup) {
                    // From the page that the card links to.
                    assert!(url.starts_with(&format!("{}/resolve/", model.source)), "{url}");
                    assert!(url.starts_with("https://"), "{url}");
                    assert!(url.ends_with(file.name), "{url}");
                    assert!(is_pinned(url), "{url}");
                }
            }
        }
    }

    /// True if the address names a revision by its full hash.
    fn is_pinned(url: &str) -> bool {
        let Some((_, rest)) = url.split_once("/resolve/") else {
            return false;
        };
        let revision = rest.split('/').next().unwrap();
        revision.len() == 40 && revision.chars().all(|letter| letter.is_ascii_hexdigit())
    }

    #[test]
    fn a_model_is_found_by_its_id() {
        for model in ALL {
            assert_eq!(find(model.id).unwrap().name, model.name);
        }
        assert!(find("unknown").is_none());
    }

    #[test]
    fn only_a_language_that_the_kind_knows_is_told_to_a_model() {
        assert_eq!(Kind::Whisper.language(Some("fr")), Some("fr"));
        assert_eq!(Kind::Whisper.language(Some("ar")), Some("ar"));
        assert_eq!(Kind::Whisper.language(None), None);
        for wrong in ["", "auto", "FR", "french", "xx", "fr "] {
            assert_eq!(Kind::Whisper.language(Some(wrong)), None, "{wrong}");
        }
        // These cannot be told a language at all.
        assert_eq!(Kind::Moonshine.language(Some("en")), None);
        assert_eq!(Kind::Parakeet.language(Some("fr")), None);
        for model in ALL {
            // What a model can be told is what its card says it writes.
            let told = model.kind.languages_to_tell();
            assert!(told.is_empty() || told == model.languages, "{}", model.id);
        }
    }

    #[test]
    fn no_kind_takes_longer_pieces_than_the_cutter_makes() {
        for kind in Kind::ALL {
            let longest = kind.longest_piece();
            assert!((20.0..=pieces::LONGEST).contains(&longest), "{kind:?}");
        }
    }

    #[test]
    fn a_moving_address_is_not_pinned() {
        assert!(!is_pinned(
            "https://huggingface.co/a/b/resolve/main/tokens.txt"
        ));
        assert!(!is_pinned("https://example.org/releases/latest/tokens.txt"));
    }

    #[test]
    fn a_model_is_installed_when_every_file_has_its_size() {
        let models = dir("installed");
        assert!(!SMALL.is_installed(&models));
        let dir = SMALL.dir(&models);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.bin"), b"12345").unwrap();
        assert!(!SMALL.is_installed(&models));
        fs::write(dir.join("b.txt"), b"12").unwrap();
        assert!(!SMALL.is_installed(&models));
        fs::write(dir.join("b.txt"), b"123").unwrap();
        assert!(SMALL.is_installed(&models));
        // A file more does no harm.
        fs::write(dir.join("notes"), b"hello").unwrap();
        assert!(SMALL.is_installed(&models));
        assert_eq!(disk_use(&models), 13);
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn a_download_under_way_is_counted_and_is_not_an_install() {
        let models = dir("part");
        assert_eq!(SMALL.downloaded(&models), 0);
        let part = SMALL.part_dir(&models);
        fs::create_dir(&part).unwrap();
        fs::write(part.join("a.bin"), b"12345").unwrap();
        fs::write(part.join("b.txt.partial"), b"1").unwrap();
        assert_eq!(SMALL.downloaded(&models), 6);
        assert!(!SMALL.is_installed(&models));
        assert_eq!(disk_use(&models), 6);
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn delete_removes_the_model_and_its_download() {
        let models = dir("delete");
        // Nothing to delete is fine too.
        SMALL.delete(&models).unwrap();
        for dir in [SMALL.dir(&models), SMALL.part_dir(&models)] {
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("a.bin"), b"12345").unwrap();
        }
        fs::create_dir(models.join("other")).unwrap();
        SMALL.delete(&models).unwrap();
        let left: Vec<_> = fs::read_dir(&models).unwrap().collect();
        assert_eq!(left.len(), 1);
        assert_eq!(disk_use(&models), 0);
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn a_card_names_a_few_languages_and_counts_many() {
        assert_eq!(SMALL.languages_shown(), "English");
        let two = Model {
            languages: &["fr", "ar"],
            ..SMALL
        };
        assert_eq!(two.languages_shown(), "French, Arabic");
        let many = Model {
            languages: &["fr", "ar", "en", "de"],
            ..SMALL
        };
        assert_eq!(many.languages_shown(), "4 languages");
    }

    #[test]
    fn sizes_are_shown_in_whole_megabytes() {
        assert_eq!(megabytes(0), "0 MB");
        assert_eq!(megabytes(499_999), "0 MB");
        assert_eq!(megabytes(141_313_910), "141 MB");
        assert_eq!(megabytes(661_288_526), "661 MB");
    }
}
