//! Records the default microphone into memory. Nothing is written to disk.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::meter::Level;
use crate::timing;

/// What the speech model expects. Asking the audio system for it directly
/// avoids converting later.
pub const MODEL_RATE: u32 = 16_000;
/// About 30 ms, so the bars follow the voice closely.
const MODEL_BUFFER: u32 = 512;
const OPEN_TIMEOUT: Duration = Duration::from_secs(3);
/// More than audio should ever take from the mic to this program.
const MAX_DELAY: Duration = Duration::from_millis(250);
/// The longest recording.
pub const MAX_LENGTH: Duration = Duration::from_secs(5 * 60);

pub enum MicEvent {
    /// The first samples arrived.
    Started,
    /// The stream broke, for example because the mic was unplugged.
    Lost,
    /// The recording has its longest length, and what follows is dropped.
    Full,
}

pub struct Recorder {
    stream: cpal::Stream,
    heard: Arc<Mutex<Heard>>,
    sample_rate: u32,
}

/// What the mic delivered and nobody has taken yet.
#[derive(Default)]
struct Heard {
    samples: Vec<f32>,
    /// When the last sample was spoken, which is a little before it arrived.
    until: Option<Instant>,
    /// All the samples that were ever kept.
    kept: usize,
}

impl Heard {
    /// Keeps the samples that still fit in a recording of `limit` samples.
    /// Returns false if some did not. A clock ends a recording from a real
    /// mic first, but a device that is not one can deliver hours of audio in
    /// a second, and nothing else would stop it from filling the memory.
    fn add(&mut self, samples: &[f32], limit: usize) -> bool {
        let room = limit.saturating_sub(self.kept).min(samples.len());
        self.samples.extend_from_slice(&samples[..room]);
        self.kept += room;
        room == samples.len()
    }
}

impl Recorder {
    /// Opens the default mic. `on_event` is called from the audio thread.
    pub fn start(
        level: Arc<Level>,
        on_event: impl Fn(MicEvent) + Clone + Send + 'static,
    ) -> Result<Self, cpal::Error> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let heard = Arc::new(Mutex::new(Heard::default()));

        let direct = StreamConfig {
            channels: 1,
            sample_rate: MODEL_RATE,
            buffer_size: BufferSize::Fixed(MODEL_BUFFER),
        };
        let sink = Sink {
            heard: heard.clone(),
            level: level.clone(),
        };
        let (stream, sample_rate) = match open::<f32>(&device, direct, sink, on_event.clone()) {
            Ok(stream) => (stream, MODEL_RATE),
            Err(_) => {
                let native = device.default_input_config()?;
                let config = native.config();
                let sink = Sink {
                    heard: heard.clone(),
                    level,
                };
                let stream = match native.sample_format() {
                    SampleFormat::I16 => open::<i16>(&device, config, sink, on_event)?,
                    SampleFormat::I32 => open::<i32>(&device, config, sink, on_event)?,
                    _ => open::<f32>(&device, config, sink, on_event)?,
                };
                (stream, config.sample_rate)
            }
        };
        stream.play()?;
        Ok(Self {
            stream,
            heard,
            sample_rate,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Returns what was recorded since the last call.
    pub fn take(&self) -> Vec<f32> {
        std::mem::take(&mut self.heard.lock().unwrap().samples)
    }

    /// Waits, usually about 30 ms, for what was said before this call but has
    /// not arrived yet.
    pub fn catch_up(&self) {
        let now = Instant::now();
        while now.elapsed() < MAX_DELAY && self.heard.lock().unwrap().until < Some(now) {
            thread::sleep(Duration::from_millis(4));
        }
    }

    /// Closes the mic and returns the rest of the recording.
    pub fn finish(self) -> Vec<f32> {
        drop(self.stream);
        std::mem::take(&mut self.heard.lock().unwrap().samples)
    }
}

struct Sink {
    heard: Arc<Mutex<Heard>>,
    level: Arc<Level>,
}

fn open<T>(
    device: &cpal::Device,
    config: StreamConfig,
    sink: Sink,
    on_event: impl Fn(MicEvent) + Clone + Send + 'static,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let sample_rate = config.sample_rate;
    let limit = (MAX_LENGTH.as_secs_f32() * sample_rate as f32) as usize;
    let on_error = on_event.clone();
    let mut started = false;
    let mut full = false;
    let mut sound = false;
    let mut mono = Vec::new();
    device.build_input_stream(
        config,
        move |data: &[T], info: &cpal::InputCallbackInfo| {
            if data.is_empty() {
                return;
            }
            if !started {
                started = true;
                timing::mark("first audio");
                on_event(MicEvent::Started);
            }
            mono.clear();
            mono.extend(data.chunks_exact(channels).map(|frame| {
                let sum: f32 = frame.iter().map(|s| f32::from_sample_(*s)).sum();
                sum / channels as f32
            }));
            if !sound && mono.iter().any(|sample| *sample != 0.0) {
                sound = true;
                timing::mark("first audio that is not digital silence");
            }
            sink.level.set_from(&mono);
            let timestamp = info.timestamp();
            let age_of_first = timestamp.callback.duration_since(timestamp.capture);
            let length = Duration::from_secs_f32(mono.len() as f32 / sample_rate as f32);
            let mut heard = sink.heard.lock().unwrap();
            heard.until = Instant::now().checked_sub(age_of_first.saturating_sub(length));
            if !heard.add(&mono, limit) && !full {
                full = true;
                on_event(MicEvent::Full);
            }
        },
        move |error| match error.kind() {
            ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {}
            _ => {
                eprintln!("micfloat-native: {error}");
                on_error(MicEvent::Lost);
            }
        },
        Some(OPEN_TIMEOUT),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_stops_growing_at_its_longest_length() {
        let mut heard = Heard::default();
        assert!(heard.add(&[0.1; 400], 1000));
        // Taking the samples makes no room for more.
        assert_eq!(std::mem::take(&mut heard.samples).len(), 400);
        assert!(heard.add(&[0.2; 600], 1000));
        assert!(!heard.add(&[0.3; 512], 1000));
        assert!(!heard.add(&[0.3; 512], 1000));
        assert_eq!(heard.samples, [0.2; 600]);

        let mut heard = Heard::default();
        assert!(!heard.add(&[0.1; 1500], 1000));
        assert_eq!(heard.samples.len(), 1000);
    }
}
