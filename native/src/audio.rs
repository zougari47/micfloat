//! Records the default microphone into memory. Nothing is written to disk.

use std::sync::{Arc, Mutex};
use std::time::Duration;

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

/// Mono audio.
pub struct Recording {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

pub enum MicEvent {
    /// The first samples arrived.
    Started,
    /// The stream broke, for example because the mic was unplugged.
    Lost,
}

pub struct Recorder {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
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
        let samples = Arc::new(Mutex::new(Vec::new()));

        let direct = StreamConfig {
            channels: 1,
            sample_rate: MODEL_RATE,
            buffer_size: BufferSize::Fixed(MODEL_BUFFER),
        };
        let sink = Sink {
            samples: samples.clone(),
            level: level.clone(),
        };
        let (stream, sample_rate) = match open::<f32>(&device, direct, sink, on_event.clone()) {
            Ok(stream) => (stream, MODEL_RATE),
            Err(_) => {
                let native = device.default_input_config()?;
                let config = native.config();
                let sink = Sink {
                    samples: samples.clone(),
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
            samples,
            sample_rate,
        })
    }

    /// Closes the mic and returns what it recorded.
    pub fn finish(self) -> Recording {
        drop(self.stream);
        Recording {
            samples: std::mem::take(&mut self.samples.lock().unwrap()),
            sample_rate: self.sample_rate,
        }
    }
}

struct Sink {
    samples: Arc<Mutex<Vec<f32>>>,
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
    let on_error = on_event.clone();
    let mut started = false;
    let mut heard = false;
    let mut mono = Vec::new();
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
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
            if !heard && mono.iter().any(|sample| *sample != 0.0) {
                heard = true;
                timing::mark("first audio that is not digital silence");
            }
            sink.level.set_from(&mono);
            sink.samples.lock().unwrap().extend_from_slice(&mono);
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
