//! What the user has chosen, kept in one small TOML file.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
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
    /// The language to expect, by its code in `models::languages`, such as
    /// "fr". Nothing: the model finds it out by itself. Only a model that
    /// can be told a language uses this: see `models::Kind::language`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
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
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shortcut {
    /// Whether the helper runs, and starts with the computer.
    pub enabled: bool,
    pub mode: ShortcutMode,
    /// The key, such as "Ctrl+Alt+D", where the program takes the key
    /// itself: in an X11 session. Nothing means Super+M. A Wayland desktop
    /// keeps the key for the user, and this is not used there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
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
            key: None,
        }
    }
}

/// How the pill looks and where it is. A running pill keeps its look: these
/// are read when a dictation starts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Pill {
    pub color: PillColor,
    /// The user's own two colours. Only `PillColor::Custom` shows them, but
    /// they are kept while another colour is chosen.
    pub custom_background: Rgb,
    pub custom_bars: Rgb,
    pub transparency: Transparency,
    pub size: PillSize,
    pub position: PillPosition,
    pub animation: PillAnimation,
    /// The pill grows in, blends from one state to the next and shrinks
    /// away. If false it changes at once, as it did before it could move.
    pub smooth_animations: bool,
}

impl Default for Pill {
    fn default() -> Self {
        Self {
            color: PillColor::default(),
            // Honey with dark bars: what Custom shows until the user picks.
            custom_background: Rgb(0xf4, 0xb8, 0x60),
            custom_bars: Rgb(0x2b, 0x27, 0x22),
            transparency: Transparency::default(),
            size: PillSize::default(),
            position: PillPosition::default(),
            animation: PillAnimation::default(),
            smooth_animations: true,
        }
    }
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
    /// The two colours that the user picked.
    Custom,
}

/// A colour without transparency: red, green and blue. In the file it is
/// written as web pages write it, such as "#f4b860".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Reads "#f4b860", "f4b860" or the short "#fb6", in small or big
    /// letters. Nothing for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim();
        let digits = digits.strip_prefix('#').unwrap_or(digits);
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let part = |range| u8::from_str_radix(&digits[range], 16).ok();
        match digits.len() {
            6 => Some(Self(part(0..2)?, part(2..4)?, part(4..6)?)),
            // Each digit stands for two of itself.
            3 => Some(Self(part(0..1)? * 17, part(1..2)? * 17, part(2..3)? * 17)),
            _ => None,
        }
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("not a colour such as \"#f4b860\""))
    }
}

/// How much of what is behind the pill shows through its background, in
/// percent. Never more than `MAX`, so that the pill cannot disappear.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Transparency(u8);

impl Transparency {
    pub const MAX: u8 = 60;

    /// More than `MAX` counts as `MAX`.
    pub fn new(percent: u8) -> Self {
        Self(percent.min(Self::MAX))
    }

    pub fn percent(self) -> u8 {
        self.0
    }

    /// How solid the background is: 1 hides all that is behind it.
    pub fn opacity(self) -> f32 {
        1.0 - f32::from(self.percent()) / 100.0
    }
}

impl<'de> Deserialize<'de> for Transparency {
    /// A number outside the range counts as the nearest end of it.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let percent = f64::deserialize(deserializer)?;
        if percent.is_nan() {
            return Err(D::Error::custom("not a number"));
        }
        Ok(Self::new(percent.round().clamp(0.0, 100.0) as u8))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// Where on the screen the pill is. `Bottom` and `Top` are the middle of
/// that edge, which is all that older settings files know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillPosition {
    BottomLeft,
    #[default]
    Bottom,
    BottomRight,
    TopLeft,
    Top,
    TopRight,
}

/// Where the pill is between the left and the right of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Centre,
    Right,
}

impl PillPosition {
    pub const fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::Top | Self::TopRight)
    }

    pub const fn side(self) -> Side {
        match self {
            Self::BottomLeft | Self::TopLeft => Side::Left,
            Self::Bottom | Self::Top => Side::Centre,
            Self::BottomRight | Self::TopRight => Side::Right,
        }
    }
}

/// What moves in the pill while the user speaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillAnimation {
    #[default]
    Bars,
    Wave,
    Dots,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            paste_automatically: true,
            model: crate::models::DEFAULT.into(),
            language: None,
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

    /// Saves what the Settings window holds. Nothing in the window changes
    /// `key` under `[shortcut]`: the user writes that line into the file,
    /// also while the window is open, so the line of the file stays.
    pub fn save(&mut self) -> io::Result<()> {
        let path = path().ok_or_else(|| io::Error::other("there is no config directory"))?;
        self.save_around_key(&path)
    }

    fn save_around_key(&mut self, path: &Path) -> io::Result<()> {
        self.shortcut.key = Self::load_from(path).shortcut.key;
        self.save_to(path)
    }

    fn load_from(path: &Path) -> Self {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    eprintln!("micfloat: could not read {}: {error}", path.display());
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
                "micfloat: {} is broken, using the defaults ({kept}): {error}",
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
            language: key(table, "language"),
            transcription: key(table, "transcription").unwrap_or_default(),
            shortcut: Shortcut {
                enabled: key(&shortcut, "enabled").unwrap_or(default.shortcut.enabled),
                mode: key(&shortcut, "mode").unwrap_or_default(),
                key: key(&shortcut, "key"),
            },
            pill: Pill {
                color: key(&pill, "color").unwrap_or_default(),
                custom_background: key(&pill, "custom_background")
                    .unwrap_or(default.pill.custom_background),
                custom_bars: key(&pill, "custom_bars").unwrap_or(default.pill.custom_bars),
                transparency: key(&pill, "transparency").unwrap_or_default(),
                size: key(&pill, "size").unwrap_or_default(),
                position: key(&pill, "position").unwrap_or_default(),
                animation: key(&pill, "animation").unwrap_or_default(),
                smooth_animations: key(&pill, "smooth_animations")
                    .unwrap_or(default.pill.smooth_animations),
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
            eprintln!("micfloat: ignoring `{name}` in the settings: {reason}");
            None
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(crate::platform::config_dir()?.join("micfloat/settings.toml"))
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
        assert_eq!(settings.language, None);
        assert_eq!(settings.transcription, Transcription::Offline);
        assert!(settings.shortcut.enabled);
        assert_eq!(settings.shortcut.mode, ShortcutMode::HoldOrTap);
        assert_eq!(settings.shortcut.key, None);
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
                color: PillColor::Custom,
                custom_background: Rgb(0x1f, 0x2a, 0x44),
                custom_bars: Rgb(0xff, 0xd1, 0x66),
                transparency: Transparency::new(35),
                size: PillSize::Small,
                position: PillPosition::TopRight,
                animation: PillAnimation::Wave,
                smooth_animations: false,
            },
            ..Settings::default()
        };
        settings.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let pill = "\n[pill]\ncolor = \"custom\"\ncustom_background = \"#1f2a44\"\n\
                    custom_bars = \"#ffd166\"\ntransparency = 35\nsize = \"small\"\n\
                    position = \"top_right\"\nanimation = \"wave\"\n\
                    smooth_animations = false\n";
        assert!(text.ends_with(pill), "{text}");
        assert_eq!(Settings::load_from(&path), settings);

        Settings::default().save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let pill = "\n[pill]\ncolor = \"auto\"\ncustom_background = \"#f4b860\"\n\
                    custom_bars = \"#2b2722\"\ntransparency = 0\nsize = \"medium\"\n\
                    position = \"bottom\"\nanimation = \"bars\"\n\
                    smooth_animations = true\n";
        assert!(text.ends_with(pill), "{text}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The pill of a file with only these lines under `[pill]`.
    fn pill_of(dir: &Path, lines: &str) -> Pill {
        let path = dir.join("settings.toml");
        fs::write(&path, format!("model = \"m\"\n\n[pill]\n{lines}\n")).unwrap();
        let settings = Settings::load_from(&path);
        // Whatever the pill says, the rest of the file counts.
        assert_eq!(settings.model, "m", "{lines}");
        settings.pill
    }

    #[test]
    fn a_pill_from_the_version_before_keeps_its_place_and_gets_the_new_defaults() {
        let dir = dir("pill-before");
        // All that the version before wrote, and all that it could write.
        let places = [("bottom", PillPosition::Bottom), ("top", PillPosition::Top)];
        for (word, position) in places {
            let lines = format!("color = \"forest\"\nsize = \"large\"\nposition = \"{word}\"");
            let pill = Pill {
                color: PillColor::Forest,
                size: PillSize::Large,
                position,
                ..Pill::default()
            };
            assert_eq!(pill_of(&dir, &lines), pill);
            assert_eq!(position.side(), Side::Centre);
        }
        let default = Pill::default();
        assert_eq!(default.transparency.percent(), 0);
        assert_eq!(default.transparency.opacity(), 1.0);
        assert_eq!(default.animation, PillAnimation::Bars);
        assert_eq!(default.position, PillPosition::Bottom);
        // A file from before the pill could move gets the motion.
        assert!(default.smooth_animations);
        assert_eq!(names(&dir), ["settings.toml"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_pill_can_be_in_six_places() {
        let dir = dir("pill-places");
        let places = [
            ("bottom_left", PillPosition::BottomLeft, false, Side::Left),
            ("bottom", PillPosition::Bottom, false, Side::Centre),
            (
                "bottom_right",
                PillPosition::BottomRight,
                false,
                Side::Right,
            ),
            ("top_left", PillPosition::TopLeft, true, Side::Left),
            ("top", PillPosition::Top, true, Side::Centre),
            ("top_right", PillPosition::TopRight, true, Side::Right),
        ];
        for (word, position, top, side) in places {
            let pill = pill_of(&dir, &format!("position = \"{word}\"\nsize = \"small\""));
            assert_eq!(pill.position, position, "{word}");
            assert_eq!((position.is_top(), position.side()), (top, side), "{word}");
            assert_eq!(pill.size, PillSize::Small);
        }
        for wrong in [
            "\"left\"",
            "\"Top\"",
            "\"bottom-left\"",
            "\"middle\"",
            "2",
            "true",
        ] {
            let pill = pill_of(&dir, &format!("position = {wrong}\nsize = \"small\""));
            assert_eq!(pill.position, PillPosition::Bottom, "{wrong}");
            assert_eq!(pill.size, PillSize::Small);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_wrong_value_of_the_pill_costs_only_its_own_key() {
        let dir = dir("pill-wrong");
        let good = "color = \"custom\"\ncustom_background = \"#102030\"\n\
                    custom_bars = \"#A0B0C0\"\ntransparency = 40\nsize = \"large\"\n\
                    position = \"top_left\"\nanimation = \"dots\"\n\
                    smooth_animations = false";
        let all_good = Pill {
            color: PillColor::Custom,
            custom_background: Rgb(0x10, 0x20, 0x30),
            custom_bars: Rgb(0xa0, 0xb0, 0xc0),
            transparency: Transparency::new(40),
            size: PillSize::Large,
            position: PillPosition::TopLeft,
            animation: PillAnimation::Dots,
            smooth_animations: false,
        };
        assert_eq!(pill_of(&dir, good), all_good);

        let default = Pill::default();
        // Each line is made wrong in turn, and only its key falls back.
        let wrong: [(&str, &str, Pill); 8] = [
            (
                "color = \"custom\"",
                "color = \"neon\"",
                Pill {
                    color: default.color,
                    ..all_good
                },
            ),
            (
                "custom_background = \"#102030\"",
                "custom_background = \"blue\"",
                Pill {
                    custom_background: default.custom_background,
                    ..all_good
                },
            ),
            (
                "custom_bars = \"#A0B0C0\"",
                "custom_bars = 255",
                Pill {
                    custom_bars: default.custom_bars,
                    ..all_good
                },
            ),
            (
                "transparency = 40",
                "transparency = \"half\"",
                Pill {
                    transparency: default.transparency,
                    ..all_good
                },
            ),
            (
                "size = \"large\"",
                "size = 3",
                Pill {
                    size: default.size,
                    ..all_good
                },
            ),
            (
                "position = \"top_left\"",
                "position = \"north\"",
                Pill {
                    position: default.position,
                    ..all_good
                },
            ),
            (
                "animation = \"dots\"",
                "animation = \"fire\"",
                Pill {
                    animation: default.animation,
                    ..all_good
                },
            ),
            (
                "smooth_animations = false",
                "smooth_animations = \"no\"",
                Pill {
                    smooth_animations: default.smooth_animations,
                    ..all_good
                },
            ),
        ];
        for (line, wrong_line, expected) in wrong {
            assert!(good.contains(line));
            assert_eq!(
                pill_of(&dir, &good.replace(line, wrong_line)),
                expected,
                "{wrong_line}"
            );
            // A missing key gets its default as well.
            let without = good.replace(line, "");
            assert_eq!(pill_of(&dir, &without), expected, "without {line}");
        }
        // The file is not counted as broken.
        assert_eq!(names(&dir), ["settings.toml"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_colour_is_read_as_web_pages_write_it() {
        assert_eq!(Rgb::parse("#f4b860"), Some(Rgb(0xf4, 0xb8, 0x60)));
        assert_eq!(Rgb::parse("F4B860"), Some(Rgb(0xf4, 0xb8, 0x60)));
        assert_eq!(Rgb::parse(" #000000 "), Some(Rgb(0, 0, 0)));
        assert_eq!(Rgb::parse("#fb6"), Some(Rgb(0xff, 0xbb, 0x66)));
        assert_eq!(Rgb::parse("fff"), Some(Rgb(255, 255, 255)));
        for wrong in [
            "",
            "#",
            "#f4b86",
            "#f4b8600",
            "#f4b86g",
            "red",
            "#ff00ff80",
            "##ffffff",
        ] {
            assert_eq!(Rgb::parse(wrong), None, "{wrong}");
        }
        // Not ASCII, and as long as a colour in bytes.
        assert_eq!(Rgb::parse("#\u{e9}\u{e9}\u{e9}"), None);
        assert_eq!(Rgb(0xf4, 0xb8, 0x60).hex(), "#f4b860");
        assert_eq!(Rgb(0, 10, 255).hex(), "#000aff");
        assert_eq!(Rgb::parse(&Rgb(1, 2, 3).hex()), Some(Rgb(1, 2, 3)));
    }

    #[test]
    fn only_true_and_false_switch_the_motion_of_the_pill() {
        let dir = dir("pill-smooth");
        assert!(!pill_of(&dir, "smooth_animations = false").smooth_animations);
        assert!(pill_of(&dir, "smooth_animations = true").smooth_animations);
        // Anything else is the default, and costs no other key.
        for wrong in ["\"false\"", "0", "\"off\"", "[false]"] {
            let pill = pill_of(&dir, &format!("smooth_animations = {wrong}\nsize = \"large\""));
            assert!(pill.smooth_animations, "{wrong}");
            assert_eq!(pill.size, PillSize::Large);
        }
        assert_eq!(names(&dir), ["settings.toml"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_pill_never_gets_more_transparent_than_its_limit() {
        let dir = dir("pill-transparency");
        let values = [
            ("0", 0),
            ("25", 25),
            ("60", 60),
            // Past an end of the range is that end.
            ("61", 60),
            ("100", 60),
            ("1000000", 60),
            ("-5", 0),
            ("37.4", 37),
            ("inf", 60),
            // Not a number at all: the default.
            ("nan", 0),
            ("\"50\"", 0),
            ("true", 0),
        ];
        for (value, percent) in values {
            let pill = pill_of(&dir, &format!("transparency = {value}\nsize = \"large\""));
            assert_eq!(pill.transparency.percent(), percent, "{value}");
            assert_eq!(pill.size, PillSize::Large);
        }
        assert_eq!(Transparency::new(200).percent(), Transparency::MAX);
        assert_eq!(Transparency::new(50).opacity(), 0.5);
        // At its most transparent the background still covers two fifths.
        assert!((Transparency::new(Transparency::MAX).opacity() - 0.4).abs() < 0.001);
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
            language: Some("ar".into()),
            transcription: Transcription::Online,
            shortcut: Shortcut {
                enabled: false,
                mode: ShortcutMode::Tap,
                key: Some("Ctrl+Alt+D".into()),
            },
            pill: Pill {
                color: PillColor::Lavender,
                custom_background: Rgb(0, 0x80, 0xff),
                custom_bars: Rgb(0xff, 0xff, 0xff),
                transparency: Transparency::new(Transparency::MAX),
                size: PillSize::Large,
                position: PillPosition::BottomLeft,
                animation: PillAnimation::Dots,
                smooth_animations: false,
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
    fn a_language_is_written_only_once_one_is_chosen() {
        let dir = dir("language");
        let path = dir.join("settings.toml");
        Settings::default().save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("language"), "{text}");

        let french = Settings {
            language: Some("fr".into()),
            ..Settings::default()
        };
        french.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        // Before the tables, where a plain key has to be.
        let lines = "model = \"moonshine-base-en\"\nlanguage = \"fr\"\ntranscription";
        assert!(text.contains(lines), "{text}");
        assert_eq!(Settings::load_from(&path), french);

        // What is no text is no language, and costs no other key.
        for wrong in ["3", "true", "[\"fr\"]"] {
            fs::write(&path, format!("language = {wrong}\nmodel = \"m\"\n")).unwrap();
            let settings = Settings::load_from(&path);
            assert_eq!(settings.language, None, "{wrong}");
            assert_eq!(settings.model, "m");
        }
        assert_eq!(names(&dir), ["settings.toml"]);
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
        // A key is only written once the user has named one.
        assert!(!text.contains("key ="), "{text}");
        let keys = [("\"F9\"", Some("F9")), ("\"Ctrl+Alt+D\"", Some("Ctrl+Alt+D")), ("9", None)];
        for (value, key) in keys {
            fs::write(&path, format!("[shortcut]\nkey = {value}\n")).unwrap();
            let settings = Settings::load_from(&path);
            assert_eq!(settings.shortcut.key.as_deref(), key, "{value}");
            assert!(settings.shortcut.enabled);
        }
        let named = Settings::load_from(&path);
        fs::write(&path, "[shortcut]\nkey = \"F9\"\n").unwrap();
        let named = Settings {
            shortcut: Settings::load_from(&path).shortcut,
            ..named
        };
        named.save_to(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("mode = \"hold_or_tap\"\nkey = \"F9\"\n"), "{text}");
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

    #[test]
    fn a_save_keeps_the_key_that_the_user_wrote_meanwhile() {
        let dir = dir("key-meanwhile");
        let path = dir.join("settings.toml");
        fs::write(&path, "[shortcut]\nkey = \"F9\"\n").unwrap();
        // The window read the file, and then the user changed the line.
        let mut held = Settings::load_from(&path);
        fs::write(&path, "[shortcut]\nkey = \"F8\"\n").unwrap();
        held.shortcut.enabled = false;
        held.save_around_key(&path).unwrap();
        let saved = Settings::load_from(&path);
        assert_eq!(saved.shortcut.key.as_deref(), Some("F8"));
        assert!(!saved.shortcut.enabled);
        assert_eq!(held, saved);
        // A line that the user took out is not written back either.
        fs::write(&path, "[shortcut]\nenabled = false\n").unwrap();
        held.save_around_key(&path).unwrap();
        assert_eq!(Settings::load_from(&path).shortcut.key, None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
