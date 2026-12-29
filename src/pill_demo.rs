//! Shows the pill in all its states, one after the other, with no microphone
//! and no model: for looking at it, for pictures and for tests. The states
//! are named in the terminal as they begin.

use std::cell::Cell;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc;

use crate::meter::Level;
use crate::pill_motion::Update;
use crate::platform::pill;
use crate::settings::Settings;

/// How long a state stays when nobody says it.
pub const STAY: Duration = Duration::from_millis(1500);
/// How often the made-up voice changes.
const VOICE: Duration = Duration::from_millis(30);

/// Shows the pill as the user chose it. A click on it is named too, and one
/// that cancels ends the show.
pub fn run(stay: Duration) -> Result<i32, String> {
    let level = Arc::new(Level::default());
    let (updates, receiver) = mpsc::unbounded();
    let voice = level.clone();
    thread::spawn(move || {
        let show = |name: &str, update: Update, loudness: fn(f32) -> f32| {
            // The pill can be gone, and then nobody listens.
            let _ = updates.unbounded_send(update);
            println!("{name}");
            let start = Instant::now();
            while start.elapsed() < stay {
                voice.set_from(&[loudness(start.elapsed().as_secs_f32()); 64]);
                thread::sleep(VOICE);
            }
        };
        let silence = |_| 0.0005;
        show("silence", Update::Listening, silence);
        show("speaking", Update::Listening, |time| 0.12 + 0.1 * (time * 9.0).sin());
        show("working", Update::Transcribing, silence);
        show("copied", Update::Notice("Copied"), silence);
        show("error", Update::Failed("No microphone"), silence);
        let _ = updates.unbounded_send(Update::Close);
    });

    let finished = Cell::new(0);
    let on_finish = move || {
        finished.set(finished.get() + 1);
        println!("finish {}", finished.get());
    };
    let cancelled = pill::run(receiver, level, Settings::load().pill, on_finish, || {
        println!("cancel");
    })
    .map_err(|error| error.to_string())?;
    println!("{}", if cancelled { "cancelled" } else { "closed" });
    Ok(0)
}
