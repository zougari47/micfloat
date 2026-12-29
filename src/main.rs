// Without this, Windows opens a terminal at every start that does not come from
// one: see `windows/console.rs`. The tests are a program for the terminal.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod audio;
mod download;
mod engine;
mod helper;
#[cfg(target_os = "linux")]
mod linux;
mod listen;
#[cfg(target_os = "macos")]
mod macos;
mod meter;
mod models;
mod online;
mod pieces;
mod pill_demo;
mod pill_look;
mod pill_motion;
mod pill_window;
mod session;
mod settings;
mod settings_window;
mod timing;
mod transcribe;
mod trim;
mod voice;
#[cfg(windows)]
mod windows;
mod words;

// What only works on one system. All the code outside the folder of a system
// calls it by this name.
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use engine::Engine;
use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use platform::delivery::Delivery;
use platform::instance::{self, Claim};
use platform::key_file::KeyFile;
use platform::{clipboard, clipboard_server, keyboard, pill};
use listen::Listener;
use meter::Level;
use models::{Installed, Kind};
use pill_motion::Update;
use session::Event;
use settings::{Settings, Transcription};
use transcribe::Transcriber;

fn main() {
    // First, as it changes where everything after it is printed.
    #[cfg(not(target_os = "linux"))]
    platform::console::join_terminal();
    timing::start();
    // Asked now, while the answer is right: an update can replace the file.
    let _ = platform::program();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        // A double click on the app of macOS.
        [] if platform::opened_as_app() => settings_window::run(None),
        [] => dictate(),
        ["settings"] => settings_window::run(None),
        // Opens on the named page, for example `settings models`.
        ["settings", page] => settings_window::run(Some(page)),
        // Waits in the background for the key: see `helper`.
        ["helper"] => helper::run(),
        ["helper", "status"] => Ok(helper::report()),
        ["helper", "stop"] => Ok(helper::stop()),
        // For internal use: see `platform::clipboard`.
        [clipboard::SERVER_ARGUMENT] => {
            clipboard_server::run();
            Ok(0)
        }
        // For testing without a mic. `transcribe` asks the model or the online
        // service, as the Settings say.
        ["paste"] => paste_stdin(),
        // Shows the pill in all its states, for some seconds each.
        ["pill"] => pill_demo::run(pill_demo::STAY),
        ["pill", seconds] => match seconds.parse().map(Duration::try_from_secs_f32) {
            Ok(Ok(stay)) => pill_demo::run(stay),
            _ => Err("the number of seconds is not a number".into()),
        },
        ["transcribe", file] => transcribe_file(file, transcribe::THREADS),
        ["transcribe", file, threads] => match threads.parse() {
            Ok(threads) => transcribe_file(file, threads),
            Err(_) => Err("the thread count is not a number".into()),
        },
        _ => Err("this program takes no arguments".into()),
    };
    let code = match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("micfloat: {error}");
            1
        }
    };
    let _ = std::io::stdout().flush();
    platform::quit(code);
}

fn dictate() -> Result<i32, String> {
    let instance = match instance::claim() {
        Ok(Claim::First(instance)) => instance,
        Ok(Claim::Told) => return Ok(0),
        Err(error) => return Err(format!("could not check for a running instance: {error}")),
    };

    let (events, receiver) = mpsc::channel();
    let finish = events.clone();
    let over = Over::default();
    {
        let (over, leaving) = (over.clone(), over.clone());
        // A later launch finishes a dictation that takes in speech. One
        // that is over only shows how it ended: it makes way for the
        // launch, which must not wait for a pill that is on its way out.
        let on_launch = move |words: String| {
            if over.code().is_some() {
                return words != instance::FINISH;
            }
            let _ = finish.send(Event::Finish);
            false
        };
        let leave = move || {
            keyboard::settle();
            platform::quit(leaving.code().unwrap_or(0));
        };
        instance
            .on_launch_or_leave(on_launch, leave)
            .map_err(|error| format!("could not listen for a second launch: {error}"))?;
    }

    let level = Arc::new(Level::default());
    let (updates, pill_updates) = iced::futures::channel::mpsc::unbounded();
    let settings = Settings::load();
    let look = settings.pill;
    let session = {
        let engine = match engine(&settings)? {
            Ok(engine) => engine,
            Err(missing) => return ask_for(missing, updates, pill_updates, level, look, over),
        };
        let level = level.clone();
        let events = events.clone();
        let over = over.clone();
        let on_over = move |worked: bool| over.set(i32::from(!worked), look);
        std::thread::spawn(move || {
            session::run(engine, settings, level, events, receiver, updates, on_over)
        })
    };

    let finish = events.clone();
    let on_finish = move || {
        let _ = finish.send(Event::Finish);
    };
    let cancel = events.clone();
    let on_cancel = move || {
        let _ = cancel.send(Event::Cancel);
        over.set(0, look);
    };
    let cancelled = pill::run(pill_updates, level, look, on_finish, on_cancel)
        .map_err(|error| error.to_string())?;
    if cancelled {
        keyboard::settle();
        return Ok(0);
    }
    // Normally the session is over by now. If the compositor removed the pill,
    // stop recording and keep what was said.
    let _ = events.send(Event::Finish);
    match session.join() {
        Ok(true) => Ok(0),
        _ => Ok(1),
    }
}

/// Whether the dictation of this process is over: its text is where it
/// goes, or it failed, or the user cancelled it, and all that is left is a
/// pill that shows how it ended. Holds the exit code of the process then.
#[derive(Clone, Default)]
struct Over(Arc<Mutex<Option<i32>>>);

impl Over {
    fn code(&self) -> Option<i32> {
        *self.0.lock().unwrap()
    }

    /// From now on a new dictation can start at once. The helper is told,
    /// because it waits for the end of this process otherwise.
    ///
    /// Only with a pill that moves smoothly, which takes a moment to leave.
    /// The other one is as it always was, also in this: a launch while it
    /// shows its last words starts nothing.
    fn set(&self, code: i32, pill: settings::Pill) {
        if pill.smooth_animations {
            *self.0.lock().unwrap() = Some(code);
            helper::tell_over();
        }
    }
}

fn paste_stdin() -> Result<i32, String> {
    let delivery = Delivery::prepare(Settings::load().paste_automatically);
    let text = std::io::read_to_string(std::io::stdin()).map_err(|error| error.to_string())?;
    let outcome = delivery.deliver(&text, || eprintln!("waiting for permission to paste"))?;
    eprintln!("{outcome:?}");
    Ok(0)
}

fn transcribe_file(file: &str, threads: i32) -> Result<i32, String> {
    let wave = sherpa_onnx::Wave::read(file).ok_or_else(|| format!("could not read {file}"))?;
    let sample_rate = wave.sample_rate() as u32;
    let start = Instant::now();
    let settings = Settings::load();
    let engine = engine(&settings)?.map_err(|missing| missing.error)?;
    let longest_piece = engine.longest_piece();
    type TextOf = Box<dyn FnOnce(&[Vec<f32>]) -> Result<String, String>>;
    let (text_of, how): (TextOf, String) = match engine {
        Engine::Local(model) => {
            let transcriber = Transcriber::load(&model, threads)?;
            let text_of = move |pieces: &[Vec<f32>]| {
                let texts: Vec<String> = pieces
                    .iter()
                    .map(|piece| transcriber.transcribe(piece))
                    .collect();
                Ok(transcribe::join(&texts))
            };
            (Box::new(text_of), format!("{threads} threads"))
        }
        online @ Engine::Online(_) => {
            // As in a dictation: each piece is sent on its own.
            let mut work = online.start(|_| {});
            let text_of = move |pieces: &[Vec<f32>]| {
                for piece in pieces {
                    work.hear(piece.clone());
                }
                work.finish().map_err(|failure| match failure {
                    engine::Failure::NoModel(detail) => detail,
                    engine::Failure::Online(failure) => failure.to_string(),
                })
            };
            (Box::new(text_of), "online".to_owned())
        }
    };
    let loaded = start.elapsed();
    let mut listener = Listener::new(sample_rate, longest_piece);
    let mut pieces = listener.hear(wave.samples());
    pieces.extend(listener.finish(&[]));
    let listened = start.elapsed() - loaded;
    let text = text_of(&pieces)?;
    let transcribed = start.elapsed() - loaded - listened;
    let text = words::replace(text, &settings.words);
    println!("{text}");
    let lengths: Vec<String> = pieces
        .iter()
        .map(|piece| format!("{:.1}", piece.len() as f32 / audio::MODEL_RATE as f32))
        .collect();
    eprintln!(
        "audio {:.1} s, pieces [{}] s, {how}, model load {:.3} s, \
         voice detection {:.3} s, transcription {:.3} s",
        wave.samples().len() as f32 / sample_rate as f32,
        lengths.join(", "),
        loaded.as_secs_f32(),
        listened.as_secs_f32(),
        transcribed.as_secs_f32(),
    );
    Ok(0)
}

/// What has to be set up before the first dictation.
struct Missing {
    /// The page of the Settings where it is set up.
    page: &'static str,
    /// What the pill says meanwhile.
    notice: &'static str,
    error: &'static str,
}

const NO_MODEL: Missing = Missing {
    page: "models",
    notice: "Choose a model",
    error: "the chosen speech model is not installed, see the Models page",
};
const NO_KEY: Missing = Missing {
    page: "online",
    notice: "Add an API key",
    error: "online is chosen but there is no API key, see the Online page",
};

/// What to dictate with: the online service if, and only if, the Settings
/// say so, and else the model on this computer. If its model or its key is
/// missing, that is told: the other one is never used instead.
fn engine(settings: &Settings) -> Result<Result<Engine, Missing>, String> {
    match settings.transcription {
        Transcription::Offline => Ok(model(settings)?.map(Engine::Local).ok_or(NO_MODEL)),
        Transcription::Online => Ok(KeyFile::of_user()
            .and_then(|file| file.read())
            .map(|key| Engine::Online(online::provider(key)))
            .ok_or(NO_KEY)),
    }
}

/// The model to use: the one in `MICFLOAT_MODEL_DIR`, which is for tests,
/// or else the one chosen in the Settings. Nothing if that one is not
/// installed.
fn model(settings: &Settings) -> Result<Option<Installed>, String> {
    if let Some(dir) = std::env::var_os("MICFLOAT_MODEL_DIR") {
        let dir = PathBuf::from(dir);
        // A folder with the name of a model of the catalogue is that model.
        // Any other folder is asked for its files.
        let name = dir.file_name().and_then(|name| name.to_str());
        let kind = name
            .and_then(models::find)
            .map(|model| model.kind)
            .or_else(|| transcribe::kind_in(&dir))
            .ok_or_else(|| format!("{} holds no model that can be loaded", dir.display()))?;
        let language = language_for(kind, settings);
        return Ok(Some(Installed {
            dir,
            kind,
            language,
        }));
    }
    let models = platform::models_dir().ok_or(platform::NO_MODELS_DIR)?;
    let installed = models::find(&settings.model)
        .filter(|model| model.is_installed(&models))
        .map(|model| Installed {
            dir: model.dir(&models),
            kind: model.kind,
            language: language_for(model.kind, settings),
        });
    Ok(installed)
}

/// The language of the Settings, for a model of this kind: see
/// `Kind::language`. Says so if the model could be told a language, but
/// does not know this one.
fn language_for(kind: Kind, settings: &Settings) -> Option<&'static str> {
    let wanted = settings.language.as_deref();
    let language = kind.language(wanted);
    if let Some(wanted) = wanted
        && language.is_none()
        && !kind.languages_to_tell().is_empty()
    {
        eprintln!("micfloat: the model does not know the language {wanted:?} and finds it out");
    }
    language
}

/// The first use, or the model or the key was deleted: the pill says so for
/// a moment and the Settings open on the right page. Nothing is downloaded.
fn ask_for(
    missing: Missing,
    updates: UnboundedSender<Update>,
    pill_updates: UnboundedReceiver<Update>,
    level: Arc<Level>,
    look: settings::Pill,
    over: Over,
) -> Result<i32, String> {
    if let Err(error) = platform::open_settings(missing.page) {
        eprintln!("micfloat: could not open the Settings: {error}");
    }
    // There is no dictation that a later launch could finish.
    over.set(1, look);
    std::thread::spawn(move || session::send_to_settings(updates, missing.notice));
    pill::run(pill_updates, level, look, || {}, || {}).map_err(|error| error.to_string())?;
    Err(missing.error.into())
}
