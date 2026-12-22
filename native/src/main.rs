mod audio;
mod download;
mod linux;
mod listen;
mod meter;
mod models;
mod pieces;
mod session;
mod settings;
mod settings_window;
mod timing;
mod transcribe;
mod trim;
mod voice;

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use linux::delivery::Delivery;
use linux::instance::{self, Claim};
use linux::{clipboard, clipboard_server, keyboard, pill};
use listen::Listener;
use meter::Level;
use session::Event;
use settings::Settings;
use transcribe::Transcriber;

fn main() {
    timing::start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => dictate(),
        ["settings"] => settings_window::run(),
        // For internal use: see `linux::clipboard`.
        [clipboard::SERVER_ARGUMENT] => {
            clipboard_server::run();
            Ok(0)
        }
        // For testing without a mic.
        ["paste"] => paste_stdin(),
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
            eprintln!("micfloat-native: {error}");
            1
        }
    };
    let _ = std::io::stdout().flush();
    linux::quit(code);
}

fn dictate() -> Result<i32, String> {
    let instance = match instance::claim() {
        Ok(Claim::First(instance)) => instance,
        Ok(Claim::Told) => return Ok(0),
        Err(error) => return Err(format!("could not check for a running instance: {error}")),
    };

    let (events, receiver) = mpsc::channel();
    let finish = events.clone();
    instance
        .on_launch(move || {
            let _ = finish.send(Event::Finish);
        })
        .map_err(|error| format!("could not listen for a second launch: {error}"))?;

    let level = Arc::new(Level::default());
    let (updates, pill_updates) = iced::futures::channel::mpsc::unbounded();
    let session = {
        let model_dir = model_dir()?;
        let settings = Settings::load();
        let level = level.clone();
        let events = events.clone();
        std::thread::spawn(move || {
            session::run(model_dir, settings, level, events, receiver, updates)
        })
    };

    let finish = events.clone();
    let on_finish = move || {
        let _ = finish.send(Event::Finish);
    };
    let cancelled = pill::run(pill_updates, level, on_finish).map_err(|error| error.to_string())?;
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
    let transcriber = Transcriber::load(&model_dir()?, threads)?;
    let loaded = start.elapsed();
    let mut listener = Listener::new(sample_rate);
    let mut pieces = listener.hear(wave.samples());
    pieces.extend(listener.finish(&[]));
    let listened = start.elapsed() - loaded;
    let texts: Vec<String> = pieces
        .iter()
        .map(|piece| transcriber.transcribe(piece))
        .collect();
    let transcribed = start.elapsed() - loaded - listened;
    println!("{}", transcribe::join(&texts));
    let lengths: Vec<String> = pieces
        .iter()
        .map(|piece| format!("{:.1}", piece.len() as f32 / audio::MODEL_RATE as f32))
        .collect();
    eprintln!(
        "audio {:.1} s, pieces [{}] s, {threads} threads, model load {:.3} s, \
         voice detection {:.3} s, transcription {:.3} s",
        wave.samples().len() as f32 / sample_rate as f32,
        lengths.join(", "),
        loaded.as_secs_f32(),
        listened.as_secs_f32(),
        transcribed.as_secs_f32(),
    );
    Ok(0)
}

fn model_dir() -> Result<PathBuf, String> {
    std::env::var_os("MICFLOAT_MODEL_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(linux::data_dir()?.join("micfloat/models/moonshine-base-en")))
        .ok_or_else(|| "neither MICFLOAT_MODEL_DIR nor HOME is set".into())
}
