mod linux;
mod meter;
mod timing;

use std::sync::Arc;
use std::time::Duration;

use iced::futures::channel::mpsc;

use linux::pill::{self, Update};
use meter::Level;

fn main() {
    timing::start();

    // Placeholder voice until the mic is wired in.
    let level = Arc::new(Level::default());
    let (updates, receiver) = mpsc::unbounded();
    let voice = level.clone();
    std::thread::spawn(move || {
        let _ = updates.unbounded_send(Update::Listening);
        for step in 0..200 {
            let loudness = (step as f32 * 0.09).sin().max(0.0) * 0.2;
            voice.set_from(&[loudness; 16]);
            std::thread::sleep(Duration::from_millis(20));
        }
        for update in [
            Update::Transcribing,
            Update::Failed("Placeholder error".into()),
            Update::Close,
        ] {
            let _ = updates.unbounded_send(update);
            std::thread::sleep(Duration::from_secs(2));
        }
    });

    if let Err(error) = pill::run(receiver, level) {
        eprintln!("micfloat-native: {error}");
        std::process::exit(1);
    }
}
