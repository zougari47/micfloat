//! What the user has chosen, kept in one small TOML file.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::words::Pair;

const HEADER: &str = "# MicFloat settings. The Settings window writes this file.\n";

/// A missing key gets its default and an unknown key is ignored, so files
/// from older and newer versions both load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Paste the text into the focused app. If false it is only copied.
    pub paste_automatically: bool,
    /// The id of the speech model to use, from the catalogue in `models`.
    pub model: String,
    /// The user's own words, see `words`. Last, because TOML wants lists of
    /// tables after the plain keys.
    pub words: Vec<Pair>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            paste_automatically: true,
            model: crate::models::DEFAULT.into(),
            words: Vec::new(),
        }
    }
}

impl Settings {
    /// Never fails: without a usable file these are the defaults.
    pub fn load() -> Self {
        path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    pub fn save(&self) -> io::Result<()> {
        let path = path().ok_or_else(|| io::Error::other("there is no config directory"))?;
        self.save_to(&path)
    }

    fn load_from(path: &Path) -> Self {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    eprintln!("micfloat-native: could not read {}: {error}", path.display());
                }
                return Self::default();
            }
        };
        let parsed = String::from_utf8(bytes)
            .map_err(|error| error.to_string())
            .and_then(|text| toml::from_str(&text).map_err(|error| error.to_string()));
        parsed.unwrap_or_else(|error| {
            // Keep the file, so that the next save does not destroy it.
            let aside = with_suffix(path, "broken");
            let kept = match fs::rename(path, &aside) {
                Ok(()) => format!("kept as {}", aside.display()),
                Err(error) => format!("could not be moved aside: {error}"),
            };
            eprintln!(
                "micfloat-native: {} is broken, using the defaults ({kept}): {error}",
                path.display()
            );
            Self::default()
        })
    }

    /// Writes a new file next to the old one and renames it, so that a reader
    /// sees either the old settings or the new ones, never half a file.
    fn save_to(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temporary = with_suffix(path, &format!("{}.tmp", std::process::id()));
        let written = File::create(&temporary).and_then(|mut file| {
            file.write_all(HEADER.as_bytes())?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        });
        let saved = written.and_then(|()| fs::rename(&temporary, path));
        if saved.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        saved
    }
}

fn path() -> Option<PathBuf> {
    Some(crate::linux::config_dir()?.join("micfloat/settings.toml"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory of its own for each test.
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-settings-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn pair(heard: &str, write: &str) -> Pair {
        Pair {
            heard: heard.into(),
            write: write.into(),
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_missing_file_gives_the_defaults_and_creates_nothing() {
        let dir = dir("missing");
        let settings = Settings::load_from(&dir.join("micfloat/settings.toml"));
        assert_eq!(settings, Settings::default());
        assert!(settings.paste_automatically);
        assert_eq!(settings.model, "moonshine-base-en");
        assert!(settings.words.is_empty());
        assert!(names(&dir).is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_key_gets_its_default() {
        let dir = dir("empty");
        let path = dir.join("settings.toml");
        fs::write(&path, "# nothing chosen yet\n").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        assert_eq!(names(&dir), ["settings.toml"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unknown_key_is_ignored() {
        let dir = dir("unknown");
        let path = dir.join("settings.toml");
        let text = "from_the_future = 3\npaste_automatically = false\n\n[more]\nwords = [\"a\"]\n";
        fs::write(&path, text).unwrap();
        let settings = Settings::load_from(&path);
        assert!(!settings.paste_automatically);
        // A file from before there were models to choose from.
        assert_eq!(settings.model, crate::models::DEFAULT);
        assert_eq!(names(&dir), ["settings.toml"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_broken_file_gives_the_defaults_and_is_kept_aside() {
        let broken: [(&str, &[u8]); 3] = [
            ("syntax", b"paste_automatically = = false"),
            ("type", b"paste_automatically = \"no\"\n"),
            ("not-text", &[0xff, 0xfe, 0x00]),
        ];
        for (name, text) in broken {
            let dir = dir(name);
            let path = dir.join("settings.toml");
            fs::write(&path, text).unwrap();
            assert_eq!(Settings::load_from(&path), Settings::default());
            assert_eq!(names(&dir), ["settings.toml.broken"]);
            assert_eq!(fs::read(dir.join("settings.toml.broken")).unwrap(), text);
            fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn saved_settings_load_again() {
        let dir = dir("round-trip");
        // The directory does not exist yet.
        let path = dir.join("micfloat/settings.toml");
        let settings = Settings {
            paste_automatically: false,
            model: "parakeet-tdt-0.6b-v2-en".into(),
            words: vec![pair("mic float", "MicFloat"), pair("say \"hi\"", "")],
        };
        settings.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), settings);
        Settings::default().save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        // No temporary file is left behind.
        assert_eq!(names(&dir.join("micfloat")), ["settings.toml"]);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with('#') && text.contains("paste_automatically = true"));
        assert!(text.contains("model = \"moonshine-base-en\""));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn words_are_saved_in_a_form_that_is_easy_to_read() {
        let dir = dir("words");
        let path = dir.join("settings.toml");
        let settings = Settings {
            words: vec![pair("mic float", "MicFloat"), pair("tory", "Tauri")],
            ..Settings::default()
        };
        settings.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let words = "\n[[words]]\nheard = \"mic float\"\nwrite = \"MicFloat\"\n\n\
                     [[words]]\nheard = \"tory\"\nwrite = \"Tauri\"\n";
        assert!(text.ends_with(words), "{text}");
        assert_eq!(Settings::load_from(&path), settings);
        fs::remove_dir_all(&dir).unwrap();
    }
}
