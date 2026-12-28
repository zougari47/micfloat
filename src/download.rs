//! Downloads a model file by file, and installs it only when every byte is
//! right.
//!
//! The files are collected in `<id>.part`. A file is called `<name>.partial`
//! while it grows and gets its real name once its SHA-256 is right. When all
//! files are there the directory is renamed to `<id>`. So whatever stops a
//! download, the next one goes on where it stopped.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use ureq::{Agent, AgentBuilder};

use crate::platform;
use crate::models::{Model, RemoteFile, UNFINISHED, megabytes};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the server may send nothing.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: u32 = 8;
/// How often the progress is reported.
const REPORT_INTERVAL: Duration = Duration::from_millis(100);
/// Free bytes that a download leaves on the disk.
const SPARE_SPACE: u64 = 50_000_000;

#[derive(Debug, Clone)]
pub enum Event {
    /// The bytes of the model that are on the disk now.
    Progress(u64),
    /// The last event.
    Done(Result<(), Failure>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    Cancelled,
    /// With the bytes that have to be freed first.
    NoSpace(u64),
    /// The server could not be reached, or it stopped sending.
    Network(String),
    /// The named file was not the one that the catalogue describes.
    Damaged(&'static str),
    Disk(String),
}

impl Failure {
    /// A sentence for the user. The details are for the terminal.
    pub fn words(&self) -> String {
        match self {
            Self::Cancelled => "The download was stopped.".into(),
            Self::NoSpace(bytes) => {
                format!("The disk is too full. Free {} first.", megabytes(*bytes))
            }
            Self::Network(_) => "The download stopped. Check the connection.".into(),
            Self::Damaged(_) => "A file arrived damaged. Try again.".into(),
            Self::Disk(_) => "The files could not be saved.".into(),
        }
    }
}

/// A download that runs on a thread of its own.
pub struct Download {
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Download {
    /// Starts to bring the model into `models`. `report` is called from the
    /// other thread. `before` is an earlier download of the same model: it is
    /// stopped first, so that two never write the same file.
    pub fn start(
        model: &'static Model,
        models: PathBuf,
        before: Option<Self>,
        report: impl Fn(Event) + Send + 'static,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let thread = thread::spawn(move || {
            if let Some(before) = before {
                before.cancel();
                let _ = before.thread.join();
            }
            let mut reported: Option<Instant> = None;
            let mut progress = |done| {
                if reported.is_none_or(|at| at.elapsed() >= REPORT_INTERVAL) {
                    reported = Some(Instant::now());
                    report(Event::Progress(done));
                }
            };
            let result = install(model, &models, true, &stop, &mut progress);
            if let Err(failure) = &result
                && *failure != Failure::Cancelled
            {
                eprintln!(
                    "micfloat: could not download {}: {failure:?}",
                    model.id
                );
            }
            report(Event::Done(result));
        });
        Self { cancel, thread }
    }

    /// Stops soon. What is on the disk stays for the next download.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Brings every missing file and then puts the model in its place.
/// `progress` gets the bytes of the model that are on the disk.
fn install(
    model: &Model,
    models: &Path,
    https_only: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Failure> {
    if model.is_installed(models) {
        return Ok(());
    }
    let part = model.part_dir(models);
    fs::create_dir_all(&part).map_err(disk)?;
    let needed = model.size().saturating_sub(model.downloaded(models)) + SPARE_SPACE;
    if let Some(free) = platform::free_space(&part)
        && free < needed
    {
        return Err(Failure::NoSpace(needed - free));
    }

    let agent = agent(https_only);
    let mut done = 0;
    for file in model.files {
        if !file.is_in(&part) {
            let mut report = |bytes| progress(done + bytes);
            fetch_from_either(&agent, file, &part, cancel, &mut report)?;
        }
        done += file.size;
        progress(done);
    }

    let dir = model.dir(models);
    // What is left of an older install that lost a file.
    if let Err(error) = fs::remove_dir_all(&dir)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(disk(error));
    }
    fs::rename(&part, &dir).map_err(disk)
}

fn agent(https_only: bool) -> Agent {
    AgentBuilder::new()
        // For networks that only let a proxy out: `https_proxy` and the like.
        .try_proxy_from_env(true)
        .https_only(https_only)
        .redirects(MAX_REDIRECTS)
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(SILENCE_TIMEOUT)
        .timeout_write(SILENCE_TIMEOUT)
        .user_agent(concat!("micfloat/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// Tries the backup address once if the first one fails.
fn fetch_from_either(
    agent: &Agent,
    file: &RemoteFile,
    dir: &Path,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(u64),
) -> Result<(), Failure> {
    let first = fetch(agent, file.url, file, dir, cancel, report);
    match (first, file.backup) {
        (Err(failure @ (Failure::Network(_) | Failure::Damaged(_))), Some(backup)) => {
            eprintln!("micfloat: trying {backup} after {failure:?}");
            fetch(agent, backup, file, dir, cancel, report)
        }
        (result, _) => result,
    }
}

/// Brings one file, going on after the bytes that are already there.
/// `report` gets the bytes of the file that are on the disk.
fn fetch(
    agent: &Agent,
    url: &str,
    file: &RemoteFile,
    dir: &Path,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(u64),
) -> Result<(), Failure> {
    let unfinished = dir.join(format!("{}{UNFINISHED}", file.name));
    let damaged = || {
        let _ = fs::remove_file(&unfinished);
        Err(Failure::Damaged(file.name))
    };
    let (mut hasher, mut have) = hash_of_start(&unfinished, file.size).map_err(disk)?;

    if have < file.size {
        let (response, continues) = open(agent, url, have)?;
        let mut options = OpenOptions::new();
        if continues {
            options.append(true);
        } else {
            (hasher, have) = (Sha256::new(), 0);
            options.write(true).truncate(true);
        }
        let mut out = options.create(true).open(&unfinished).map_err(disk)?;
        let mut body = response.into_reader();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Cancelled);
            }
            let count = match body.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Failure::Network(format!("{url}: {error}"))),
            };
            have += count as u64;
            if have > file.size {
                return damaged();
            }
            out.write_all(&buffer[..count]).map_err(disk)?;
            hasher.update(&buffer[..count]);
            report(have);
        }
        if have < file.size {
            return Err(Failure::Network(format!(
                "{url}: the connection ended early"
            )));
        }
        out.sync_all().map_err(disk)?;
    }

    if hex(&hasher.finalize()) != file.sha256 {
        return damaged();
    }
    fs::rename(&unfinished, dir.join(file.name)).map_err(disk)
}

/// Asks for the file from the given byte on. Also tells if the answer really
/// starts there: if false, it is the whole file.
fn open(agent: &Agent, url: &str, from: u64) -> Result<(ureq::Response, bool), Failure> {
    // Packed answers cannot be continued, and the files are packed already.
    let mut request = agent.get(url).set("Accept-Encoding", "identity");
    if from > 0 {
        request = request.set("Range", &format!("bytes={from}-"));
    }
    match request.call() {
        Ok(response) if from == 0 || response.status() == 200 => Ok((response, false)),
        Ok(response) => {
            let range = response.header("Content-Range").unwrap_or_default();
            if response.status() == 206 && range.starts_with(&format!("bytes {from}-")) {
                Ok((response, true))
            } else {
                open(agent, url, 0)
            }
        }
        // The server has no such byte: the file on the disk is not its file.
        Err(ureq::Error::Status(416, _)) if from > 0 => open(agent, url, 0),
        Err(ureq::Error::Status(code, _)) => Err(Failure::Network(format!(
            "{url}: the server answered {code}"
        ))),
        Err(error) => Err(Failure::Network(error.to_string())),
    }
}

/// The hash so far and the length of a file that a download left behind.
/// Nothing if there is no such file, or it is longer than it may be.
fn hash_of_start(unfinished: &Path, full_size: u64) -> io::Result<(Sha256, u64)> {
    let mut hasher = Sha256::new();
    let mut file = match File::open(unfinished) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((hasher, 0)),
        Err(error) => return Err(error),
    };
    if file.metadata()?.len() > full_size {
        return Ok((hasher, 0));
    }
    let mut length = 0;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            return Ok((hasher, length));
        }
        hasher.update(&buffer[..count]);
        length += count as u64;
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn disk(error: io::Error) -> Failure {
    Failure::Disk(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::net::{TcpListener, TcpStream};
    use std::sync::Mutex;

    /// How the test server answers for one path.
    #[derive(Clone)]
    enum Reply {
        /// The file, or the asked part of it.
        File(Vec<u8>),
        /// Always the whole file, as a server that cannot continue.
        Whole(Vec<u8>),
        /// Closes the connection after this many bytes. The next answer is
        /// the file.
        Cut(Vec<u8>, usize),
    }

    /// A small web server on this computer. Unknown paths give 404.
    struct Server {
        address: String,
        replies: Arc<Mutex<HashMap<String, Reply>>>,
        /// For each request the path, and the range if one was asked for.
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let server = Self {
                address: format!("http://{}", listener.local_addr().unwrap()),
                replies: Arc::default(),
                requests: Arc::default(),
            };
            let (replies, requests) = (server.replies.clone(), server.requests.clone());
            thread::spawn(move || {
                for stream in listener.incoming() {
                    answer(stream.unwrap(), &replies, &requests);
                }
            });
            server
        }

        fn serve(&self, path: &str, reply: Reply) -> String {
            self.replies.lock().unwrap().insert(path.into(), reply);
            format!("{}{path}", self.address)
        }

        fn requests(&self) -> Vec<String> {
            std::mem::take(&mut self.requests.lock().unwrap())
        }
    }

    fn answer(
        mut stream: TcpStream,
        replies: &Mutex<HashMap<String, Reply>>,
        requests: &Mutex<Vec<String>>,
    ) {
        let mut request = Vec::new();
        let mut byte = [0];
        while !request.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).unwrap_or(0) == 0 {
                return;
            }
            request.push(byte[0]);
        }
        let request = String::from_utf8(request).unwrap();
        let path = request.split(' ').nth(1).unwrap().to_owned();
        let range = request.lines().find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("range: ")
                .map(str::to_owned)
        });
        let from = range.as_deref().and_then(|range| {
            range
                .strip_prefix("bytes=")?
                .strip_suffix('-')?
                .parse::<usize>()
                .ok()
        });
        requests.lock().unwrap().push(match &range {
            Some(range) => format!("{path} {range}"),
            None => path.clone(),
        });

        let reply = replies.lock().unwrap().get(&path).cloned();
        let (head, body) = match (reply, from) {
            (None, _) => ("404 Not Found".to_owned(), Vec::new()),
            (Some(Reply::File(file)), Some(from)) if from >= file.len() => {
                ("416 Range Not Satisfiable".to_owned(), Vec::new())
            }
            (Some(Reply::File(file)), Some(from)) => {
                let range = format!("bytes {from}-{}/{}", file.len() - 1, file.len());
                (
                    format!("206 Partial Content\r\nContent-Range: {range}"),
                    file[from..].to_vec(),
                )
            }
            (Some(Reply::File(file) | Reply::Whole(file)), _) => ("200 OK".to_owned(), file),
            (Some(Reply::Cut(file, after)), _) => {
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", file.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&file[..after]);
                replies.lock().unwrap().insert(path, Reply::File(file));
                return;
            }
        };
        let head = format!(
            "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&body);
    }

    /// An empty directory of its own for each test.
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-download-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Different bytes for each seed, more than one read takes.
    fn bytes(seed: u8, length: usize) -> Vec<u8> {
        (0..length)
            .map(|index| (index % 251) as u8 ^ seed)
            .collect()
    }

    fn remote(
        name: &'static str,
        content: &[u8],
        url: String,
        backup: Option<String>,
    ) -> RemoteFile {
        RemoteFile {
            name,
            size: content.len() as u64,
            sha256: hex(&Sha256::digest(content)).leak(),
            url: url.leak(),
            backup: backup.map(|backup| &*backup.leak()),
        }
    }

    fn model(files: Vec<RemoteFile>) -> Model {
        Model {
            id: "test",
            name: "Test",
            author: "Nobody",
            licence: "MIT",
            languages: crate::models::languages::ENGLISH,
            description: "For tests.",
            source: "https://example.org",
            kind: crate::models::Kind::Moonshine,
            files: files.leak(),
        }
    }

    fn run(model: &Model, models: &Path) -> Result<(), Failure> {
        install(model, models, false, &AtomicBool::new(false), &mut |_| {})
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
    fn hashes_are_written_in_lowercase_hex() {
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_download_installs_the_model_and_reports_every_byte() {
        let models = dir("whole");
        let server = Server::start();
        let (a, b) = (bytes(1, 200_000), bytes(2, 10));
        let model = model(vec![
            remote(
                "a.bin",
                &a,
                server.serve("/a.bin", Reply::File(a.clone())),
                None,
            ),
            remote(
                "b.txt",
                &b,
                server.serve("/b.txt", Reply::File(b.clone())),
                None,
            ),
        ]);
        let mut reports = Vec::new();
        let cancel = AtomicBool::new(false);
        install(&model, &models, false, &cancel, &mut |done| {
            reports.push(done)
        })
        .unwrap();

        assert_eq!(names(&models), ["test"]);
        assert_eq!(names(&models.join("test")), ["a.bin", "b.txt"]);
        assert_eq!(fs::read(models.join("test/a.bin")).unwrap(), a);
        assert_eq!(fs::read(models.join("test/b.txt")).unwrap(), b);
        assert!(model.is_installed(&models));
        assert!(reports.is_sorted());
        assert_eq!(reports.last(), Some(&200_010));
        assert_eq!(server.requests(), ["/a.bin", "/b.txt"]);

        // An installed model is not asked for again.
        run(&model, &models).unwrap();
        assert!(server.requests().is_empty());
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn a_wrong_file_is_never_installed() {
        let models = dir("wrong");
        let server = Server::start();
        let good = bytes(1, 1000);
        let wrong = [
            ("other bytes", bytes(2, 1000)),
            ("too long", bytes(1, 1001)),
        ];
        for (what, sent) in wrong {
            let url = server.serve("/a.bin", Reply::File(sent));
            let model = model(vec![remote("a.bin", &good, url, None)]);
            assert_eq!(
                run(&model, &models),
                Err(Failure::Damaged("a.bin")),
                "{what}"
            );
            assert_eq!(names(&models), ["test.part"], "{what}");
            assert!(names(&models.join("test.part")).is_empty(), "{what}");
        }
        // A file that is too short may be a broken connection: it is kept, and
        // the next try finds that the server has no more of it.
        let url = server.serve("/a.bin", Reply::File(good[..999].to_vec()));
        let model = model(vec![remote("a.bin", &good, url, None)]);
        for _ in 0..2 {
            assert!(matches!(run(&model, &models), Err(Failure::Network(_))));
            assert!(!model.is_installed(&models));
        }
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn the_backup_is_tried_once_after_a_wrong_or_missing_file() {
        let server = Server::start();
        let good = bytes(1, 1000);
        let backup = server.serve("/backup/a.bin", Reply::File(good.clone()));
        let wrong = server.serve("/wrong/a.bin", Reply::File(bytes(2, 1000)));
        let missing = format!("{}/missing/a.bin", server.address);

        for (name, first) in [("wrong", &wrong), ("missing", &missing)] {
            let models = dir(&format!("backup-{name}"));
            let model = model(vec![remote(
                "a.bin",
                &good,
                first.clone(),
                Some(backup.clone()),
            )]);
            run(&model, &models).unwrap();
            assert_eq!(fs::read(models.join("test/a.bin")).unwrap(), good);
            assert_eq!(
                server.requests(),
                [format!("/{name}/a.bin"), "/backup/a.bin".into()]
            );
            fs::remove_dir_all(&models).unwrap();
        }

        // A wrong backup is the end.
        let models = dir("backup-both-wrong");
        let model = model(vec![remote("a.bin", &good, missing, Some(wrong))]);
        assert_eq!(run(&model, &models), Err(Failure::Damaged("a.bin")));
        assert_eq!(server.requests().len(), 2);
        assert!(!model.is_installed(&models));
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn a_broken_download_goes_on_where_it_stopped() {
        let models = dir("resume");
        let server = Server::start();
        let (a, b) = (bytes(1, 300_000), bytes(2, 500));
        let model = model(vec![
            remote(
                "b.txt",
                &b,
                server.serve("/b.txt", Reply::File(b.clone())),
                None,
            ),
            remote(
                "a.bin",
                &a,
                server.serve("/a.bin", Reply::Cut(a.clone(), 100_000)),
                None,
            ),
        ]);
        assert!(matches!(run(&model, &models), Err(Failure::Network(_))));
        assert_eq!(names(&models), ["test.part"]);
        assert_eq!(names(&models.join("test.part")), ["a.bin.partial", "b.txt"]);
        let kept = fs::read(models.join("test.part/a.bin.partial")).unwrap();
        assert!(!kept.is_empty() && kept.len() <= 100_000);
        assert_eq!(kept, a[..kept.len()]);
        assert_eq!(model.downloaded(&models), 500 + kept.len() as u64);
        server.requests();

        let mut reports = Vec::new();
        let cancel = AtomicBool::new(false);
        install(&model, &models, false, &cancel, &mut |done| {
            reports.push(done)
        })
        .unwrap();
        // The finished file is not asked for again, the other only from where
        // it stopped.
        assert_eq!(server.requests(), [format!("/a.bin bytes={}-", kept.len())]);
        assert_eq!(reports[0], 500);
        assert!(reports[1] > 500 + kept.len() as u64);
        assert_eq!(names(&models), ["test"]);
        assert_eq!(fs::read(models.join("test/a.bin")).unwrap(), a);
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn a_file_starts_again_when_the_server_cannot_continue() {
        let models = dir("no-ranges");
        let server = Server::start();
        let a = bytes(1, 5000);
        let model = model(vec![remote(
            "a.bin",
            &a,
            server.serve("/a.bin", Reply::Whole(a.clone())),
            None,
        )]);
        let part = models.join("test.part");
        fs::create_dir(&part).unwrap();
        fs::write(part.join("a.bin.partial"), &a[..2000]).unwrap();
        run(&model, &models).unwrap();
        assert_eq!(server.requests(), ["/a.bin bytes=2000-"]);
        assert_eq!(fs::read(models.join("test/a.bin")).unwrap(), a);
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn what_a_download_left_behind_is_checked_too() {
        let models = dir("left-behind");
        let server = Server::start();
        let a = bytes(1, 5000);
        let url = server.serve("/a.bin", Reply::File(a.clone()));
        let model = model(vec![remote("a.bin", &a, url, None)]);
        let part = models.join("test.part");
        let partial = part.join("a.bin.partial");
        fs::create_dir(&part).unwrap();

        // Wrong bytes at the start: found at the end, and thrown away.
        fs::write(&partial, bytes(2, 2000)).unwrap();
        assert_eq!(run(&model, &models), Err(Failure::Damaged("a.bin")));
        assert!(names(&part).is_empty());

        // All bytes are there, and wrong: nothing is asked of the server.
        fs::write(&partial, bytes(2, 5000)).unwrap();
        server.requests();
        assert_eq!(run(&model, &models), Err(Failure::Damaged("a.bin")));
        assert!(server.requests().is_empty());

        // Too long to be this file: it starts again.
        fs::write(&partial, bytes(1, 6000)).unwrap();
        run(&model, &models).unwrap();
        assert_eq!(server.requests(), ["/a.bin"]);
        assert_eq!(fs::read(models.join("test/a.bin")).unwrap(), a);

        // All bytes are there, and right: only the name was missing.
        fs::remove_dir_all(models.join("test")).unwrap();
        fs::create_dir(&part).unwrap();
        fs::write(&partial, &a).unwrap();
        run(&model, &models).unwrap();
        assert!(server.requests().is_empty());
        assert!(model.is_installed(&models));
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn cancel_keeps_the_bytes_for_the_next_download() {
        let models = dir("cancel");
        let server = Server::start();
        let a = bytes(1, 1_000_000);
        let url = server.serve("/a.bin", Reply::File(a.clone()));
        let model = model(vec![remote("a.bin", &a, url, None)]);

        let cancel = AtomicBool::new(false);
        let mut stop = |_| cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            install(&model, &models, false, &cancel, &mut stop),
            Err(Failure::Cancelled)
        );
        let kept = model.downloaded(&models);
        assert!(kept > 0 && kept < 1_000_000);
        assert_eq!(names(&models.join("test.part")), ["a.bin.partial"]);
        server.requests();

        run(&model, &models).unwrap();
        assert_eq!(server.requests(), [format!("/a.bin bytes={kept}-")]);
        assert_eq!(fs::read(models.join("test/a.bin")).unwrap(), a);
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn an_install_with_a_file_missing_is_replaced() {
        let models = dir("replace");
        let server = Server::start();
        let (a, b) = (bytes(1, 100), bytes(2, 100));
        let model = model(vec![
            remote(
                "a.bin",
                &a,
                server.serve("/a.bin", Reply::File(a.clone())),
                None,
            ),
            remote(
                "b.txt",
                &b,
                server.serve("/b.txt", Reply::File(b.clone())),
                None,
            ),
        ]);
        fs::create_dir(models.join("test")).unwrap();
        fs::write(models.join("test/a.bin"), &a).unwrap();
        run(&model, &models).unwrap();
        assert_eq!(names(&models), ["test"]);
        assert!(model.is_installed(&models));
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn only_https_is_used_outside_tests() {
        let models = dir("https");
        let server = Server::start();
        let a = bytes(1, 100);
        let url = server.serve("/a.bin", Reply::File(a.clone()));
        let model = model(vec![remote("a.bin", &a, url, None)]);
        let result = install(&model, &models, true, &AtomicBool::new(false), &mut |_| {});
        assert!(matches!(result, Err(Failure::Network(_))));
        assert!(server.requests().is_empty());
        fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn every_failure_has_words_for_the_user() {
        let failures = [
            Failure::Cancelled,
            Failure::NoSpace(12_000_000),
            Failure::Network("details".into()),
            Failure::Damaged("a.bin"),
            Failure::Disk("details".into()),
        ];
        for failure in failures {
            let words = failure.words();
            assert!(
                words.ends_with('.') && !words.contains("details"),
                "{words}"
            );
        }
        assert!(Failure::NoSpace(12_000_000).words().contains("12 MB"));
    }
}
