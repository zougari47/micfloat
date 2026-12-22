//! The speech models the user can choose from, where each one comes from,
//! and what is on the disk. Nothing here downloads anything.

use std::fs;
use std::path::{Path, PathBuf};

/// The model that is chosen until the user chooses another.
pub const DEFAULT: &str = "moonshine-base-en";

/// How a model is built, which decides how its files are loaded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Moonshine,
    /// A NeMo transducer: an encoder, a decoder and a joiner.
    Parakeet,
}

impl Kind {
    /// Tells the kind of the model in a directory from the files in it.
    /// Moonshine if it is not clear.
    pub fn of(dir: &Path) -> Self {
        if dir.join("joiner.int8.onnx").is_file() {
            Self::Parakeet
        } else {
            Self::Moonshine
        }
    }
}

pub struct Model {
    /// Also the name of its directory, and what the settings file holds.
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub licence: &'static str,
    /// One line that helps to choose.
    pub description: &'static str,
    /// A page about the files, for the user to read.
    pub source: &'static str,
    pub kind: Kind,
    pub files: &'static [RemoteFile],
}

/// One file of a model. The address names a fixed revision, so the size and
/// the SHA-256 stay true.
pub struct RemoteFile {
    pub name: &'static str,
    pub size: u64,
    /// In lowercase hex.
    pub sha256: &'static str,
    pub url: &'static str,
    /// Another place with the same bytes, tried when `url` fails.
    pub backup: Option<&'static str>,
}

/// In the order of the Models page.
///
/// Both come from the sherpa-onnx project's pages on Hugging Face. There is
/// no second source for single files: the project's GitHub releases hold the
/// same models, but only as archives.
pub const ALL: &[Model] = &[
    Model {
        id: DEFAULT,
        name: "Moonshine base",
        author: "Moonshine AI (Useful Sensors)",
        licence: "MIT",
        description: "Fast and light. English. The one to start with.",
        source: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
        kind: Kind::Moonshine,
        files: &[
            RemoteFile {
                name: "encoder_model.ort",
                size: 31_326_816,
                sha256: "7c66495948d0d08ec1af454cd4b5514862ae6511e94712a60e6d83eaec8dc8cf",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/encoder_model.ort",
                backup: None,
            },
            RemoteFile {
                name: "decoder_model_merged.ort",
                size: 109_424_400,
                sha256: "d9d7b333af34bc552580576ddcf248a1c6c839e0d3b43b09afb9376ed009899d",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/decoder_model_merged.ort",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 549_350,
                sha256: "2870d843e14c1e187bf1913a521562a63b53933814bd7f2145120468f494a049",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/tokens.txt",
                backup: None,
            },
            RemoteFile {
                name: "LICENSE",
                size: 13_344,
                sha256: "6148d7574a6554b7379b633cfd4c4fe5840c3f548d13bc83e00b52dc6fa00abd",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/LICENSE",
                backup: None,
            },
        ],
    },
    Model {
        id: "parakeet-tdt-0.6b-v2-en",
        name: "Parakeet TDT 0.6B v2",
        author: "NVIDIA",
        licence: "CC-BY-4.0",
        description: "More accurate. English. Needs more memory and time.",
        source: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
        kind: Kind::Parakeet,
        files: &[
            RemoteFile {
                name: "encoder.int8.onnx",
                size: 652_282_309,
                sha256: "92a10bd9c23936ea0566c29f963bc57c2a5df4261b6a8921c39abea66557ca8b",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/encoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "decoder.int8.onnx",
                size: 7_257_753,
                sha256: "4d097bae3bac5c96018d5293ba39f1b657296102b142affda40378f38b020f41",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/decoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "joiner.int8.onnx",
                size: 1_739_080,
                sha256: "77a29f3e5ac7d37074e0af465391b80f314015d5b97f0f90c6c7767f1d56f428",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/joiner.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 9_384,
                sha256: "ec182b70dd42113aff6c5372c75cac58c952443eb22322f57bbd7f53977d497d",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/tokens.txt",
                backup: None,
            },
        ],
    },
];

/// The model of the catalogue with this id.
pub fn find(id: &str) -> Option<&'static Model> {
    ALL.iter().find(|model| model.id == id)
}

/// The end of the name of a file that is not whole yet.
pub const UNFINISHED: &str = ".partial";

impl Model {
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
        assert_eq!(ALL[0].size(), 141_313_910);
        assert_eq!(ALL[1].size(), 661_288_526);
        for (index, model) in ALL.iter().enumerate() {
            assert!(ALL[..index].iter().all(|other| other.id != model.id));
            let plain = |letter: char| letter.is_ascii_alphanumeric() || "-.".contains(letter);
            assert!(model.id.chars().all(plain) && !model.id.starts_with('.'));
            assert!(model.source.starts_with("https://"));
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
                    assert!(url.starts_with("https://"), "{url}");
                    assert!(url.ends_with(&format!("/{}", file.name)), "{url}");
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
    fn the_files_tell_the_kind_of_a_model() {
        let models = dir("kind");
        assert_eq!(Kind::of(&models), Kind::Moonshine);
        for model in ALL {
            assert_eq!(find(model.id).unwrap().name, model.name);
            let dir = model.dir(&models);
            fs::create_dir(&dir).unwrap();
            for file in model.files {
                fs::write(dir.join(file.name), b"").unwrap();
            }
            assert_eq!(Kind::of(&dir), model.kind, "{}", model.id);
        }
        assert!(find("unknown").is_none());
        fs::remove_dir_all(&models).unwrap();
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
    fn sizes_are_shown_in_whole_megabytes() {
        assert_eq!(megabytes(0), "0 MB");
        assert_eq!(megabytes(499_999), "0 MB");
        assert_eq!(megabytes(141_313_910), "141 MB");
        assert_eq!(megabytes(661_288_526), "661 MB");
    }
}
