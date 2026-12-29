//! The Speechmatics batch service: a recording goes up as a job, the job is
//! asked about until it is done, and then its text is fetched.
//!
//! The requests are those of <https://docs.speechmatics.com/api-ref>:
//! `POST /jobs`, `GET /jobs/{id}`, `GET /jobs/{id}/transcript`, and
//! `GET /jobs` to try a key.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use ureq::{Agent, Request, Response};

use super::{Failure, Format, Patience, Provider, agent, failure};
use crate::timing;

/// The address without a region, as the service's own JavaScript client has it.
pub const URL: &str = "https://asr.api.speechmatics.com/v2";
pub const KEY_PAGE: &str = "https://portal.speechmatics.com/";

/// What the service is asked to do with a recording.
const CONFIG: &str = r#"{"type":"transcription","transcription_config":{"language":"en","operating_point":"enhanced"}}"#;
/// How often a job is asked about. A short recording takes a few seconds.
const ASK_INTERVAL: Duration = Duration::from_millis(700);
/// How long a job may take. The longest recording is five minutes.
const JOB_TIMEOUT: Duration = Duration::from_secs(120);

pub struct Client {
    agent: Agent,
    url: String,
    key: String,
    ask_interval: Duration,
    job_timeout: Duration,
}

impl Client {
    /// `url` is the address of the service up to its version, without a
    /// slash at the end.
    pub fn new(url: String, key: String) -> Self {
        Self::patient(url, key, Patience::default())
    }

    fn patient(url: String, key: String, patience: Patience) -> Self {
        Self {
            agent: agent(url.starts_with("https://"), patience),
            url,
            key,
            ask_interval: ASK_INTERVAL,
            job_timeout: JOB_TIMEOUT,
        }
    }

    fn get(&self, path: &str) -> Request {
        self.authorized(self.agent.get(&format!("{}{path}", self.url)))
    }

    fn authorized(&self, request: Request) -> Request {
        request.set("Authorization", &format!("Bearer {}", self.key))
    }

    /// Hands the recording in. Returns the id of the new job.
    fn create_job(&self, recording: &[u8]) -> Result<String, Failure> {
        let boundary = boundary();
        let request = self
            .authorized(self.agent.post(&format!("{}/jobs", self.url)))
            .set(
                "Content-Type",
                &format!("multipart/form-data; boundary={boundary}"),
            );
        let created: Created = read(request.send_bytes(&form(&boundary, recording)))?;
        // The id becomes part of an address.
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if created.id.is_empty() || !created.id.chars().all(plain) {
            return Err(Failure::Failed(
                "the service gave a job a strange id".into(),
            ));
        }
        Ok(created.id)
    }

    /// Waits until the job is done.
    fn wait_for(&self, job: &str) -> Result<(), Failure> {
        let started = Instant::now();
        loop {
            let details: Details = read(self.get(&format!("/jobs/{job}")).call())?;
            match details.job.status.as_str() {
                "done" => return Ok(()),
                "running" if started.elapsed() < self.job_timeout => {
                    thread::sleep(self.ask_interval)
                }
                "running" => return Err(Failure::TooSlow),
                status => {
                    let errors: Vec<String> = details
                        .job
                        .errors
                        .into_iter()
                        .map(|error| error.message)
                        .collect();
                    return Err(Failure::Failed(format!(
                        "the service ended job {job} as {status}: {}",
                        errors.join("; ")
                    )));
                }
            }
        }
    }
}

impl Provider for Client {
    fn check(&self) -> Result<(), Failure> {
        // The list of the user's jobs, cut down to one.
        self.get("/jobs?limit=1").call().map(drop).map_err(failure)
    }

    fn format(&self) -> Format {
        Format::Opus
    }

    fn transcribe(&self, recording: &[u8]) -> Result<String, Failure> {
        let size = recording.len() / 1000;
        let job = self.create_job(recording)?;
        timing::mark(&format!("uploaded a recording of {size} KB"));
        self.wait_for(&job)?;
        timing::mark(&format!("the job of {size} KB is done"));
        let path = format!("/jobs/{job}/transcript?format=json-v2");
        let transcript: Transcript = read(self.get(&path).call())?;
        Ok(transcript.text())
    }
}

/// The parts of a form that separate themselves with this line. It has to
/// be a line that is nowhere in the recording, so it is new every time.
fn boundary() -> String {
    let random = || RandomState::new().build_hasher().finish();
    format!("micfloat-{:016x}{:016x}", random(), random())
}

/// The form that hands a recording in: what to do with it, and the file.
fn form(boundary: &str, recording: &[u8]) -> Vec<u8> {
    let head = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"config\"\r\n\r\n\
         {CONFIG}\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"data_file\"; filename=\"recording.ogg\"\r\n\
         Content-Type: audio/ogg\r\n\r\n"
    );
    let end = format!("\r\n--{boundary}--\r\n");
    [head.as_bytes(), recording, end.as_bytes()].concat()
}

/// What the service answered, as the thing it should be.
fn read<T: DeserializeOwned>(answer: Result<Response, ureq::Error>) -> Result<T, Failure> {
    let answer = answer.map_err(failure)?;
    let url = answer.get_url().to_owned();
    let text = answer
        .into_string()
        .map_err(|error| Failure::NoConnection(format!("{url}: {error}")))?;
    serde_json::from_str(&text).map_err(|error| {
        // Without the words of the error: they can quote the transcript.
        let (kind, line, column) = (error.classify(), error.line(), error.column());
        Failure::Failed(format!(
            "{url} gave an answer that makes no sense: {kind:?} error at line {line}, column {column}"
        ))
    })
}

#[derive(Deserialize)]
struct Created {
    id: String,
}

#[derive(Deserialize)]
struct Details {
    job: Job,
}

#[derive(Deserialize)]
struct Job {
    /// "running", "done", or a word for a job that will never be done.
    status: String,
    #[serde(default)]
    errors: Vec<JobError>,
}

#[derive(Deserialize)]
struct JobError {
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct Transcript {
    #[serde(default)]
    results: Vec<Item>,
}

/// A word or a punctuation mark.
#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type", default)]
    kind: String,
    /// The most likely one first.
    #[serde(default)]
    alternatives: Vec<Alternative>,
    /// For a mark, the side it sticks to: "previous", "next", "both" or
    /// "none".
    #[serde(default)]
    attaches_to: String,
}

#[derive(Deserialize)]
struct Alternative {
    content: String,
}

impl Transcript {
    /// The words with a space between them, and each mark where it belongs.
    fn text(&self) -> String {
        let mut text = String::new();
        // The last mark sticks to what follows it.
        let mut sticks = false;
        for item in &self.results {
            let Some(best) = item.alternatives.first() else {
                continue;
            };
            let mark = item.kind == "punctuation";
            let to_previous = mark && matches!(item.attaches_to.as_str(), "previous" | "both" | "");
            if !text.is_empty() && !to_previous && !sticks {
                text.push(' ');
            }
            text.push_str(&best.content);
            sticks = mark && matches!(item.attaches_to.as_str(), "next" | "both");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    const KEY: &str = "secret-key-of-the-test";
    const RECORDING: &[u8] = b"OggS and then \r\n--some bytes\x00\xff of a recording";

    /// What the test server was asked.
    #[derive(Debug, Clone)]
    struct Asked {
        /// The method and the path, such as "GET /jobs/abc".
        what: String,
        authorization: String,
        content_type: String,
        body: Vec<u8>,
    }

    /// A small Speechmatics on this computer. `answer` gives the status and
    /// the body for each request.
    struct Server {
        url: String,
        asked: Arc<Mutex<Vec<Asked>>>,
    }

    impl Server {
        fn start(answer: impl Fn(&Asked) -> (u16, String) + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let server = Self {
                url: format!("http://{}", listener.local_addr().unwrap()),
                asked: Arc::default(),
            };
            let asked = server.asked.clone();
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let Some(request) = request(&mut stream) else {
                        continue;
                    };
                    asked.lock().unwrap().push(request.clone());
                    let (status, body) = answer(&request);
                    let answer = format!(
                        "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(answer.as_bytes());
                }
            });
            server
        }

        fn client(&self) -> Client {
            let mut client = Client::new(self.url.clone(), KEY.into());
            client.ask_interval = Duration::from_millis(5);
            client
        }

        /// The method and path of every request so far.
        fn asked(&self) -> Vec<String> {
            let asked = self.asked.lock().unwrap();
            asked.iter().map(|asked| asked.what.clone()).collect()
        }
    }

    fn request(stream: &mut TcpStream) -> Option<Asked> {
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).unwrap_or(0) == 0 {
                return None;
            }
            head.push(byte[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let header = |name: &str| {
            head.lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(": ")?;
                    key.eq_ignore_ascii_case(name).then(|| value.to_owned())
                })
                .unwrap_or_default()
        };
        let mut body = vec![0; header("content-length").parse().unwrap_or(0)];
        stream.read_exact(&mut body).ok()?;
        let mut words = head.split(' ');
        Some(Asked {
            what: format!("{} {}", words.next()?, words.next()?),
            authorization: header("authorization"),
            content_type: header("content-type"),
            body,
        })
    }

    const TRANSCRIPT: &str = r#"{"format":"2.9","job":{"id":"abc"},"metadata":{},"results":[
        {"type":"word","start_time":0.1,"alternatives":[{"content":"Hello","confidence":1.0},{"content":"Hallo"}]},
        {"type":"punctuation","attaches_to":"previous","is_eos":false,"alternatives":[{"content":","}]},
        {"type":"word","alternatives":[{"content":"world"}]},
        {"type":"punctuation","attaches_to":"previous","is_eos":true,"alternatives":[{"content":"."}]},
        {"type":"word","alternatives":[{"content":"It"}]},
        {"type":"word","alternatives":[{"content":"works"}]},
        {"type":"punctuation","attaches_to":"previous","alternatives":[{"content":"!"}]}]}"#;

    /// A service where the job "abc" is done after it was asked about
    /// `running` times.
    fn service(running: usize) -> Server {
        let asks = Mutex::new(0);
        Server::start(move |asked| match asked.what.as_str() {
            "POST /jobs" => (201, r#"{"id":"abc"}"#.into()),
            "GET /jobs/abc" => {
                let mut asks = asks.lock().unwrap();
                *asks += 1;
                let status = if *asks > running { "done" } else { "running" };
                let job = format!(r#"{{"job":{{"id":"abc","status":"{status}","duration":3}}}}"#);
                (200, job)
            }
            "GET /jobs/abc/transcript?format=json-v2" => (200, TRANSCRIPT.into()),
            _ => (404, r#"{"code":404,"error":"Job not found"}"#.into()),
        })
    }

    #[test]
    fn a_recording_goes_up_and_its_text_comes_back() {
        let server = service(0);
        let text = server.client().transcribe(RECORDING).unwrap();
        assert_eq!(text, "Hello, world. It works!");
        assert_eq!(
            server.asked(),
            [
                "POST /jobs",
                "GET /jobs/abc",
                "GET /jobs/abc/transcript?format=json-v2"
            ]
        );

        let asked = server.asked.lock().unwrap();
        // Every request carries the key, and only there.
        for asked in asked.iter() {
            assert_eq!(asked.authorization, format!("Bearer {KEY}"));
            assert!(!asked.what.contains(KEY));
        }
        let form = &asked[0];
        let boundary = form
            .content_type
            .strip_prefix("multipart/form-data; boundary=")
            .unwrap();
        let expected = [
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"config\"\r\n\r\n").as_bytes(),
            br#"{"type":"transcription","transcription_config":{"language":"en","operating_point":"enhanced"}}"#,
            format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"data_file\"; \
                 filename=\"recording.ogg\"\r\nContent-Type: audio/ogg\r\n\r\n"
            )
            .as_bytes(),
            RECORDING,
            format!("\r\n--{boundary}--\r\n").as_bytes(),
        ]
        .concat();
        assert_eq!(form.body, expected);
        assert!(
            !form
                .body
                .windows(KEY.len())
                .any(|bytes| bytes == KEY.as_bytes())
        );
    }

    #[test]
    fn a_job_is_asked_about_until_it_is_done() {
        let server = service(3);
        let text = server.client().transcribe(RECORDING).unwrap();
        assert_eq!(text, "Hello, world. It works!");
        let asked = server.asked();
        assert_eq!(asked.len(), 6);
        assert!(asked[1..5].iter().all(|what| what == "GET /jobs/abc"));
    }

    #[test]
    fn a_job_that_takes_too_long_is_given_up() {
        let server = service(usize::MAX);
        let mut client = server.client();
        client.job_timeout = Duration::from_millis(60);
        let started = Instant::now();
        assert_eq!(client.transcribe(RECORDING), Err(Failure::TooSlow));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(server.asked().len() > 3);
    }

    #[test]
    fn a_refused_key_stops_everything() {
        let server = Server::start(|_| (401, r#"{"code":401,"error":"Permission Denied"}"#.into()));
        assert_eq!(server.client().transcribe(RECORDING), Err(Failure::KeyRefused));
        assert_eq!(server.asked(), ["POST /jobs"]);
        assert_eq!(server.client().check(), Err(Failure::KeyRefused));

        let server = Server::start(|_| (403, r#"{"code":403,"error":"Forbidden"}"#.into()));
        assert_eq!(server.client().transcribe(RECORDING), Err(Failure::KeyRefused));
    }

    #[test]
    fn a_rejected_job_fails_with_the_reason() {
        let server = Server::start(|asked| match asked.what.as_str() {
            "POST /jobs" => (201, r#"{"id":"abc"}"#.into()),
            _ => (
                200,
                r#"{"job":{"id":"abc","status":"rejected","errors":[
                    {"timestamp":"2026-01-01T00:00:00Z","message":"unable to read audio"}]}}"#
                    .into(),
            ),
        });
        let Err(Failure::Failed(detail)) = server.client().transcribe(RECORDING) else {
            panic!("the job was not rejected");
        };
        assert!(
            detail.contains("rejected") && detail.contains("unable to read audio"),
            "{detail}"
        );
        assert_eq!(server.asked(), ["POST /jobs", "GET /jobs/abc"]);
    }

    #[test]
    fn a_service_in_trouble_fails_without_the_key_in_the_details() {
        let answers: [(u16, &str); 4] = [
            (500, r#"{"code":500,"error":"Internal Server Error"}"#),
            (429, r#"{"code":429,"error":"Too many jobs"}"#),
            (201, "<html>not what was asked for</html>"),
            (201, r#"{"id":"../../other"}"#),
        ];
        for (status, body) in answers {
            let server = Server::start(move |_| (status, body.into()));
            let failure = server.client().transcribe(RECORDING).unwrap_err();
            assert!(matches!(failure, Failure::Failed(_)), "{failure:?}");
            assert_eq!(failure.short(), "Online failed");
            let words = format!("{failure} {failure:?}");
            assert!(!words.contains(KEY), "{words}");
            assert_eq!(server.asked(), ["POST /jobs"]);
        }
    }

    #[test]
    fn a_key_that_cannot_be_sent_is_not_in_the_details() {
        let server = Server::start(|_| (200, "{}".into()));
        let key = format!("{KEY}\nand more");
        let client = Client::patient(server.url.clone(), key, Patience::default());
        let failure = client.transcribe(RECORDING).unwrap_err();
        let words = format!("{failure} {failure:?}");
        assert!(!words.contains(KEY), "{words}");
    }

    #[test]
    fn a_transcript_that_makes_no_sense_is_not_in_the_details() {
        let answer = Ok(Response::new(200, "OK", r#"{"results":"private words"}"#).unwrap());
        let failure = read::<Transcript>(answer).err().unwrap();
        let words = format!("{failure} {failure:?}");
        assert!(words.contains("line 1") && !words.contains("private"), "{words}");
    }

    #[test]
    fn no_network_is_told_apart_from_the_rest() {
        // An address where nothing listens any more.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let client = Client::new(url, KEY.into());
        let failure = client.transcribe(RECORDING).unwrap_err();
        assert!(matches!(failure, Failure::NoConnection(_)), "{failure:?}");
        assert_eq!(failure.short(), "No connection");
        assert!(!format!("{failure} {failure:?}").contains(KEY));
        assert!(matches!(client.check(), Err(Failure::NoConnection(_))));

        // A name that no server has.
        let client = Client::new("http://micfloat.invalid/v2".into(), KEY.into());
        assert!(matches!(client.check(), Err(Failure::NoConnection(_))));
    }

    #[test]
    fn a_service_that_goes_silent_counts_as_no_connection() {
        let server = Server::start(|_| {
            thread::sleep(Duration::from_millis(600));
            (200, "{}".into())
        });
        let patience = Patience {
            connect: Duration::from_secs(5),
            silence: Duration::from_millis(100),
        };
        let client = Client::patient(server.url.clone(), KEY.into(), patience);
        let started = Instant::now();
        let failure = client.transcribe(RECORDING).unwrap_err();
        assert!(matches!(failure, Failure::NoConnection(_)), "{failure:?}");
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn a_key_is_tried_without_sending_audio() {
        let server = Server::start(|_| (200, r#"{"jobs":[]}"#.into()));
        assert_eq!(server.client().check(), Ok(()));
        assert_eq!(server.asked(), ["GET /jobs?limit=1"]);
        let asked = server.asked.lock().unwrap();
        assert_eq!(asked[0].authorization, format!("Bearer {KEY}"));
        assert!(asked[0].body.is_empty());
    }

    #[test]
    fn only_https_is_used_for_the_real_service() {
        assert!(URL.starts_with("https://"));
        let server = service(0);
        // What is made for the real address does not talk without
        // encryption, wherever it is sent.
        let client = Client::new(URL.into(), KEY.into());
        let plain = client.authorized(client.agent.get(&format!("{}/jobs", server.url)));
        assert!(plain.call().is_err());
        assert!(server.asked().is_empty());
    }

    #[test]
    fn marks_go_where_they_belong() {
        let text = |results: &str| {
            let transcript: Transcript =
                serde_json::from_str(&format!(r#"{{"results":[{results}]}}"#)).unwrap();
            transcript.text()
        };
        assert_eq!(text(""), "");
        assert_eq!(serde_json::from_str::<Transcript>("{}").unwrap().text(), "");
        let word = |content: &str| {
            format!(r#"{{"type":"word","alternatives":[{{"content":"{content}"}}]}}"#)
        };
        let mark = |content: &str, side: &str| {
            format!(
                r#"{{"type":"punctuation","attaches_to":"{side}","alternatives":[{{"content":"{content}"}}]}}"#
            )
        };
        assert_eq!(text(&[word("one"), word("two")].join(",")), "one two");
        let items = [
            word("So"),
            mark("\u{bf}", "next"),
            word("qu\u{e9}"),
            mark("?", "previous"),
        ];
        assert_eq!(text(&items.join(",")), "So \u{bf}qu\u{e9}?");
        let items = [
            word("well"),
            mark("-", "both"),
            word("known"),
            mark("&", "none"),
            word("so"),
        ];
        assert_eq!(text(&items.join(",")), "well-known & so");
        // An item without words is passed over.
        let empty = r#"{"type":"word","alternatives":[]}"#.to_owned();
        assert_eq!(text(&[word("a"), empty, word("b")].join(",")), "a b");
    }

    #[test]
    fn every_form_has_its_own_boundary() {
        let (first, second) = (boundary(), boundary());
        assert_ne!(first, second);
        assert_eq!(first.len(), "micfloat-".len() + 32);
    }
}
