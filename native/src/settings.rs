//! What the user has chosen, kept in one small TOML file.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::words::Pair;

const HEADER: &str = "# MicFloat settings. The Settings window writes this file.\n";

/// A missing key gets its default and an unknown key is ignored, so files
/// from older and newer versions both load. So does a file with a value that
/// makes no sense: that key alone gets its default.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// Paste the text into the focused app. If false it is only copied.
    pub paste_automatically: bool,
    /// The id of the speech model to use, from the catalogue in `models`.
    pub model: String,
    pub transcription: Transcription,
    pub shortcut: Shortcut,
    pub pill: Pill,
    /// The user's own words, see `words`. Last, because TOML wants lists of
    /// tables after the plain keys.
    pub words: Vec<Pair>,
}

/// Where the voice is turned into text. Only the user's own click in the
/// Settings makes this `Online`: the program never does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transcription {
    /// On this computer, with the chosen model. Nothing is sent anywhere.
    #[default]
    Offline,
    /// By the online service, which gets the recording.
    Online,
}

/// The key that starts a dictation from anywhere. The helper that waits for
/// it reads the mode at every press, so a change needs no restart.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Shortcut {
    /// Whether the helper runs, and starts with the computer.
    pub enabled: bool,
    pub mode: ShortcutMode,
}

/// What pressing and releasing the key do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutMode {
    /// Held, the key works as in `Hold`. Tapped, it works as in `Tap`.
    #[default]
    HoldOrTap,
    /// The dictation lasts as long as the key is down.
    Hold,
    /// One press starts the dictation and the next one finishes it.
    Tap,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: ShortcutMode::default(),
        }
    }
}

/// How the pill looks and where it is. A running pill keeps its look: these
/// are read when a dictation starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Pill {
    pub color: PillColor,
    pub size: PillSize,
    pub position: PillPosition,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillColor {
    /// Cream on a light desktop and graphite on a dark one.
    #[default]
    Auto,
    Cream,
    Graphite,
    Ocean,
    Forest,
    Rose,
    Lavender,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// The edge of the screen that the pill is in the middle of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillPosition {
    #[default]
    Bottom,
    Top,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            paste_automatically: true,
            model: crate::models::DEFAULT.into(),
            transcription: Transcription::Offline,
            shortcut: Shortcut::default(),
            pill: Pill::default(),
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
            .and_then(|text| text.parse::<Table>().map_err(|error| error.to_string()))
            .map(|table| Self::from_table(&table));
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

    fn from_table(table: &Table) -> Self {
        let default = Self::default();
        let shortcut = key(table, "shortcut").unwrap_or_else(Table::new);
        let pill = key(table, "pill").unwrap_or_else(Table::new);
        let words = key(table, "words").unwrap_or_else(Vec::<Value>::new);
        Self {
            paste_automatically: key(table, "paste_automatically")
                .unwrap_or(default.paste_automatically),
            model: key(table, "model").unwrap_or(default.model),
            transcription: key(table, "transcription").unwrap_or_default(),
            shortcut: Shortcut {
                enabled: key(&shortcut, "enabled").unwrap_or(default.shortcut.enabled),
                mode: key(&shortcut, "mode").unwrap_or_default(),
            },
            pill: Pill {
                color: key(&pill, "color").unwrap_or_default(),
                size: key(&pill, "size").unwrap_or_default(),
                position: key(&pill, "position").unwrap_or_default(),
            },
            words: words.into_iter().filter_map(usable("words")).collect(),
        }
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

/// The value of a key, if the key is there and its value can be used.
fn key<T: DeserializeOwned>(table: &Table, name: &str) -> Option<T> {
    usable(name)(table.get(name)?.clone())
}

/// Turns a value into what the program wants, or tells that it cannot. One
/// wrong value must not cost the user all the other settings.
fn usable<T: DeserializeOwned>(name: &str) -> impl Fn(Value) -> Option<T> {
    move |value| match value.try_into() {
        Ok(value) => Some(value),
        Err(error) => {
            let error = error.to_string();
            let reason = error.lines().next().unwrap_or_default();
            eprintln!("micfloat-native: ignoring `{name}` in the settings: {reason}");
            None
        }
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
        assert_eq!(settings.transcription, Transcription::Offline);
        assert!(settings.shortcut.enabled);
        assert_eq!(settings.shortcut.mode, ShortcutMode::HoldOrTap);
        assert_eq!(settings.pill, Pill::default());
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
        let broken: [(&str, &[u8]); 2] = [
            ("syntax", b"paste_automatically = = false"),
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
    fn a_wrong_value_costs_only_its_own_key() {
        let dir = dir("wrong-values");
        let path = dir.join("settings.toml");
        let text = "paste_automatically = \"no\"\nmodel = \"parakeet-tdt-0.6b-v2-en\"\n\n\
                    [pill]\ncolor = \"neon\"\nsize = \"large\"\nposition = 3\n\n\
                    [[words]]\nheard = \"tory\"\nwrite = \"Tauri\"\n\n\
                    [[words]]\nheard = 7\n\n\
                    [[words]]\nheard = \"um\"\nwrite = \"\"\n";
        fs::write(&path, text).unwrap();
        let settings = Settings::load_from(&path);
        assert!(settings.paste_automatically);
        assert_eq!(settings.model, "parakeet-tdt-0.6b-v2-en");
        let pill = Pill {
            size: PillSize::Large,
            ..Pill::default()
        };
        assert_eq!(settings.pill, pill);
        assert_eq!(settings.words, [pair("tory", "Tauri"), pair("um", "")]);
        // The file is not counted as broken.
        assert_eq!(names(&dir), ["settings.toml"]);

        for text in ["pill = \"round\"\nwords = 3\n", "[[pill]]\n\n[words]\n"] {
            fs::write(&path, format!("paste_automatically = false\n{text}")).unwrap();
            let settings = Settings::load_from(&path);
            assert!(!settings.paste_automatically);
            assert_eq!(settings.pill, Pill::default());
            assert!(settings.words.is_empty());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_pill_is_saved_in_words() {
        let dir = dir("pill");
        let path = dir.join("settings.toml");
        let settings = Settings {
            pill: Pill {
                color: PillColor::Ocean,
                size: PillSize::Small,
                position: PillPosition::Top,
            },
            ..Settings::default()
        };
        settings.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let pill = "\n[pill]\ncolor = \"ocean\"\nsize = \"small\"\nposition = \"top\"\n";
        assert!(text.ends_with(pill), "{text}");
        assert_eq!(Settings::load_from(&path), settings);

        Settings::default().save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let pill = "\n[pill]\ncolor = \"auto\"\nsize = \"medium\"\nposition = \"bottom\"\n";
        assert!(text.ends_with(pill), "{text}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saved_settings_load_again() {
        let dir = dir("round-trip");
        // The directory does not exist yet.
        let path = dir.join("micfloat/settings.toml");
        let settings = Settings {
            paste_automatically: false,
            model: "parakeet-tdt-0.6b-v2-en".into(),
            transcription: Transcription::Online,
            shortcut: Shortcut {
                enabled: false,
                mode: ShortcutMode::Tap,
            },
            pill: Pill {
                color: PillColor::Lavender,
                size: PillSize::Large,
                position: PillPosition::Top,
            },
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
        assert!(text.contains("transcription = \"offline\""));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_word_online_means_online() {
        let dir = dir("transcription");
        let path = dir.join("settings.toml");
        fs::write(&path, "transcription = \"online\"\n").unwrap();
        assert_eq!(
            Settings::load_from(&path).transcription,
            Transcription::Online
        );
        for value in ["\"offline\"", "\"Online\"", "\"cloud\"", "true", "1"] {
            fs::write(&path, format!("transcription = {value}\nmodel = \"m\"\n")).unwrap();
            let settings = Settings::load_from(&path);
            assert_eq!(settings.transcription, Transcription::Offline, "{value}");
            assert_eq!(settings.model, "m");
        }
        // The key of the service is never in this file.
        let online = Settings {
            transcription: Transcription::Online,
            ..Settings::default()
        };
        online.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("transcription = \"online\"") && !text.contains("key"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_shortcut_is_saved_in_words_and_a_wrong_value_costs_only_itself() {
        let dir = dir("shortcut");
        let path = dir.join("settings.toml");
        Settings::default().save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let shortcut = "\n[shortcut]\nenabled = true\nmode = \"hold_or_tap\"\n";
        assert!(text.contains(shortcut), "{text}");

        let modes = [
            ("\"hold\"", ShortcutMode::Hold),
            ("\"tap\"", ShortcutMode::Tap),
            ("\"hold_or_tap\"", ShortcutMode::HoldOrTap),
            ("\"Hold\"", ShortcutMode::HoldOrTap),
            ("\"toggle\"", ShortcutMode::HoldOrTap),
            ("3", ShortcutMode::HoldOrTap),
        ];
        for (value, mode) in modes {
            let text = format!("[shortcut]\nenabled = false\nmode = {value}\n");
            fs::write(&path, text).unwrap();
            let settings = Settings::load_from(&path);
            assert_eq!(settings.shortcut.mode, mode, "{value}");
            assert!(!settings.shortcut.enabled);
        }
        let wrong = "[shortcut]\nenabled = \"no\"\nmode = \"tap\"\n";
        for text in [wrong, "shortcut = 1\n"] {
            fs::write(&path, format!("model = \"m\"\n{text}")).unwrap();
            let settings = Settings::load_from(&path);
            assert!(settings.shortcut.enabled, "{text}");
            assert_eq!(settings.model, "m");
        }
        assert_eq!(names(&dir), ["settings.toml"]);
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
