//! Speech recognition by an online service, for the user who chose it. The
//! program calls nothing in here by itself: no audio leaves the computer
//! unless the Settings say "online". No platform code here.

mod opus;
mod speechmatics;
mod wav;

use std::fmt;
use std::time::Duration;

use ureq::{Agent, AgentBuilder};

use crate::audio::MODEL_RATE;
use crate::timing;

/// Where the user gets a key for the service.
pub const KEY_PAGE: &str = speechmatics::KEY_PAGE;

/// For tests: the address of another server to talk to, such as a fake one on
/// this computer.
const URL_VARIABLE: &str = "MICFLOAT_SPEECHMATICS_URL";

/// A service that turns a recording into text. To add one: write its module
/// next to `speechmatics` and let `provider` return it.
pub trait Provider: Send + Sync {
    /// Asks the service whether it accepts the key. Sends no audio.
    fn check(&self) -> Result<(), Failure>;

    /// The kind of file that the service gets. WAV is what every service
    /// takes, so a service has to say that it takes the small one.
    fn format(&self) -> Format {
        Format::Wav
    }

    /// The words in a recording, which is a whole file of the kind that
    /// `format` names. Empty if the service found none. Several pieces of a
    /// dictation can be here at once.
    fn transcribe(&self, recording: &[u8]) -> Result<String, Failure>;
}

/// A kind of sound file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    /// Every sample as it is: large, and known everywhere.
    Wav,
    /// Opus in an Ogg file: about a tenth of the size, so it is sent much
    /// sooner on a slow line.
    Opus,
}

/// The service to use, with the user's key for it.
pub fn provider(key: String) -> Box<dyn Provider> {
    let url = std::env::var(URL_VARIABLE).unwrap_or_else(|_| speechmatics::URL.into());
    Box::new(speechmatics::Client::new(url, key))
}

/// The words in speech at `MODEL_RATE`, as the service hears them.
pub fn transcribe(provider: &dyn Provider, speech: &[f32]) -> Result<String, Failure> {
    let recording = match provider.format() {
        Format::Wav => wav::encode(speech, MODEL_RATE),
        Format::Opus => opus::encode(speech, MODEL_RATE).map_err(Failure::Failed)?,
    };
    let seconds = speech.len() as f32 / MODEL_RATE as f32;
    let size = recording.len() / 1000;
    timing::mark(&format!("packed {seconds:.1} s of speech into {size} KB"));
    provider.transcribe(&recording)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// The service could not be reached, or it stopped answering.
    NoConnection(String),
    /// The service does not accept the key.
    KeyRefused,
    /// The service took the recording and then had no text in time.
    TooSlow,
    /// Anything else the service or the way to it did wrong.
    Failed(String),
}

impl Failure {
    /// The few words that fit in the pill.
    pub fn short(&self) -> &'static str {
        match self {
            Self::NoConnection(_) => "No connection",
            Self::KeyRefused => "Key refused",
            Self::TooSlow => "Online too slow",
            Self::Failed(_) => "Online failed",
        }
    }
}

/// The details, for the terminal. The key is never part of them.
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoConnection(detail) => write!(f, "no connection: {detail}"),
            Self::KeyRefused => f.write_str("the service refused the API key"),
            Self::TooSlow => f.write_str("the service did not finish in time"),
            Self::Failed(detail) => f.write_str(detail),
        }
    }
}

/// How long a service may take.
#[derive(Debug, Clone, Copy)]
struct Patience {
    connect: Duration,
    /// How long the service may send nothing, or take nothing.
    silence: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            silence: Duration::from_secs(30),
        }
    }
}

/// What requests are made with. Without `https_only` it also talks to a
/// server that has no encryption, which only a test has.
fn agent(https_only: bool, patience: Patience) -> Agent {
    AgentBuilder::new()
        // For networks that only let a proxy out: `https_proxy` and the like.
        .try_proxy_from_env(true)
        .https_only(https_only)
        .redirects(3)
        .timeout_connect(patience.connect)
        .timeout_read(patience.silence)
        .timeout_write(patience.silence)
        .user_agent(concat!("micfloat/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// What went wrong with a request, as any service reports it.
fn failure(error: ureq::Error) -> Failure {
    use ureq::ErrorKind::{BadHeader, ConnectionFailed, Dns, Io, ProxyConnect};
    match error {
        ureq::Error::Status(401 | 403, _) => Failure::KeyRefused,
        ureq::Error::Status(code, response) => {
            let url = response.get_url().to_owned();
            // Services say why in a short text.
            let words = response.into_string().unwrap_or_default();
            let words: String = words.chars().take(300).collect();
            Failure::Failed(format!("{url} answered {code}: {}", words.trim()))
        }
        ureq::Error::Transport(error) => match error.kind() {
            Dns | ConnectionFailed | Io | ProxyConnect => Failure::NoConnection(error.to_string()),
            // The words of this error quote the header, and one of them holds
            // the key: a key with a line break in it cannot be sent.
            BadHeader => Failure::Failed("a line of the request or the answer was not valid".into()),
            _ => Failure::Failed(error.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_has_words_that_fit_in_the_pill() {
        let failures = [
            Failure::NoConnection("details".into()),
            Failure::KeyRefused,
            Failure::TooSlow,
            Failure::Failed("details".into()),
        ];
        for failure in failures {
            let short = failure.short();
            assert!(short.len() <= 15 && !short.contains("details"), "{short}");
            assert!(!failure.to_string().is_empty());
        }
    }
}
