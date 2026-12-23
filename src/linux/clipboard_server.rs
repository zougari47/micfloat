//! The process that owns the clipboard during and after a dictation.
//!
//! It starts together with the recording and saves what the user has copied, so
//! that this costs no time later. It then offers the dictated text, notices
//! when an app reads it, and puts the saved content back. A Wayland client has
//! to stay alive for its content to stay available, so the process lives on
//! until something else is copied. It loads neither the speech model nor the
//! pill.
//!
//! Text is offered both as the clipboard and as the primary selection, because
//! Shift+Insert reads the first in most apps and the second in most terminals.
//!
//! This is the Wayland way. On a desktop without layer-shell the process does
//! the same with X11 selections, in `x11::clipboard_server`.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child,
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use super::clipboard::{Request, answer};
use super::{desktop, x11};

pub(super) const TEXT_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "STRING",
    "TEXT",
];
/// Clipboard managers leave content marked like this out of their history.
const SECRET_TYPE: &str = "x-kde-passwordManagerHint";

/// Limits for saving one selection.
pub(super) const SAVE_BYTES: usize = 64 * 1024 * 1024;
pub(super) const SAVE_TIME: Duration = Duration::from_millis(1500);
/// How long an app may take to read the text after the paste keys.
pub(super) const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// Some apps read more than once, so wait for this much quiet.
pub(super) const READ_QUIET: Duration = Duration::from_millis(500);

/// MIME types with their data.
pub(super) type Content = Vec<(String, Arc<[u8]>)>;

#[derive(Clone, Copy)]
enum Selection {
    Clipboard = 0,
    Primary = 1,
}

/// Runs until the clipboard process is no longer needed.
pub fn run() {
    // SAFETY: these calls only affect this process, which has one thread. The
    // name replaces "exe", the end of the path it was started with.
    unsafe {
        libc::setsid();
        libc::prctl(libc::PR_SET_NAME, c"micfloat-clip".as_ptr());
    }
    let _ = std::env::set_current_dir("/");
    // On a desktop without layer-shell the clipboard is an X11 one.
    let served = match desktop::current() {
        Ok(desktop) if desktop.shows_through_x11() => x11::clipboard_server::serve(),
        Ok(_) => serve(),
        Err(error) => Err(error.into()),
    };
    if let Err(error) = served {
        say(&error.to_string());
    }
}

fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Server>(&connection)?;
    let handle = queue.handle();
    let manager: ExtDataControlManagerV1 = globals
        .bind(&handle, 1..=1, ())
        .map_err(|_| "this desktop does not let apps set the clipboard")?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    let device = manager.get_data_device(&seat, &handle, ());
    let mut server = Server {
        connection,
        handle,
        manager,
        device,
        changed: Vec::new(),
        saved: [None, None],
        sources: [None, None],
        phase: Phase::Watching,
        writers: Vec::new(),
        finished: false,
    };
    queue.roundtrip(&mut server)?;

    // Unlike `Stdin` this has no buffer, in which the rest of a long text would
    // wait unnoticed by `wait`.
    let mut stdin = Some(File::from(io::stdin().as_fd().try_clone_to_owned()?));
    let mut received = Vec::new();
    while !server.is_done() {
        server.save_changes();
        server.advance(&mut queue)?;

        let readable = wait(&mut queue, &mut server, stdin.is_some())?;
        if let Some(input) = &mut stdin
            && readable
        {
            let mut chunk = [0; 4096];
            match input.read(&mut chunk)? {
                0 => {
                    stdin = None;
                    server.dictation_ended();
                }
                length => received.extend(&chunk[..length]),
            }
        }
        while let Some(request) = Request::take(&mut received) {
            // Learn about anything copied until now first.
            queue.roundtrip(&mut server)?;
            server.save_changes();
            server.handle(request);
            queue.roundtrip(&mut server)?;
            if !matches!(server.phase, Phase::Pasting { typed: Some(_), .. }) {
                say(answer::READY);
            }
        }
    }
    for writer in server.writers {
        let _ = writer.join();
    }
    Ok(())
}

/// Waits for Wayland events, which it dispatches, for input on stdin, or until
/// the server has something to do. Returns whether stdin has input.
fn wait(
    queue: &mut EventQueue<Server>,
    server: &mut Server,
    use_stdin: bool,
) -> Result<bool, Box<dyn std::error::Error>> {
    queue.flush()?;
    let Some(guard) = queue.prepare_read() else {
        queue.dispatch_pending(server)?;
        return Ok(false);
    };
    let timeout = server.deadline().map_or(-1, |deadline| {
        // Rounded up, so that the deadline has passed afterwards.
        deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as i32
            + 1
    });
    let mut fds = [
        poll_in(guard.connection_fd().as_raw_fd()),
        // Negative descriptors are ignored.
        poll_in(if use_stdin { libc::STDIN_FILENO } else { -1 }),
    ];
    poll(&mut fds, timeout)?;
    if fds[0].revents != 0 {
        guard.read()?;
    } else {
        drop(guard);
    }
    queue.dispatch_pending(server)?;
    Ok(fds[1].revents != 0)
}

pub(super) fn poll_in(fd: i32) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}

pub(super) fn poll(fds: &mut [libc::pollfd], timeout_ms: i32) -> io::Result<()> {
    // SAFETY: the pointer and the length describe a valid slice.
    let result = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
    match result {
        -1 => match io::Error::last_os_error() {
            error if error.kind() == io::ErrorKind::Interrupted => Ok(()),
            error => Err(error),
        },
        _ => Ok(()),
    }
}

pub(super) fn say(answer: &str) {
    // Fails only when the dictation is already over.
    let _ = writeln!(io::stdout(), "{answer}");
}

enum Phase {
    /// No text yet.
    Watching,
    Pasting {
        text: String,
        /// When the paste keys were pressed.
        typed: Option<Instant>,
        last_read: Option<Instant>,
    },
    /// Offering content until something else is copied.
    Serving,
}

struct Server {
    connection: Connection,
    handle: QueueHandle<Self>,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    /// What was copied since the last `save_changes`.
    changed: Vec<(Selection, Option<ExtDataControlOfferV1>)>,
    /// What to put back after a paste.
    saved: [Option<Content>; 2],
    /// What this process currently offers.
    sources: [Option<ExtDataControlSourceV1>; 2],
    phase: Phase,
    writers: Vec<JoinHandle<()>>,
    finished: bool,
}

impl Server {
    fn is_done(&self) -> bool {
        self.finished
            || matches!(self.phase, Phase::Serving) && self.sources.iter().all(Option::is_none)
    }

    fn handle(&mut self, request: Request) {
        match request {
            Request::Paste(text) => {
                for selection in [Selection::Clipboard, Selection::Primary] {
                    self.offer(selection, Some(secret_text(&text)));
                }
                self.phase = Phase::Pasting {
                    text,
                    typed: None,
                    last_read: None,
                };
            }
            Request::Copy(text) => self.keep(&text),
            Request::Typing => {
                if let Phase::Pasting { typed, .. } = &mut self.phase {
                    *typed = Some(Instant::now());
                }
            }
        }
    }

    /// The dictation process has ended and will ask for nothing more.
    fn dictation_ended(&mut self) {
        match &self.phase {
            Phase::Watching => self.finished = true,
            // It ended before it could press the keys.
            Phase::Pasting {
                text, typed: None, ..
            } => {
                let text = text.clone();
                self.keep(&text);
            }
            _ => {}
        }
    }

    /// When `advance` has something to do.
    fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Pasting {
                last_read: Some(last_read),
                ..
            } => Some(last_read + READ_QUIET),
            Phase::Pasting {
                typed: Some(typed), ..
            } => Some(typed + READ_TIMEOUT),
            _ => None,
        }
    }

    /// Ends the paste once the text was read, or once nobody wanted it.
    fn advance(
        &mut self,
        queue: &mut EventQueue<Self>,
    ) -> Result<(), wayland_client::DispatchError> {
        if self
            .deadline()
            .is_none_or(|deadline| Instant::now() < deadline)
        {
            return Ok(());
        }
        // Learn about anything that was copied until now, and leave that alone.
        queue.roundtrip(self)?;
        if let Phase::Pasting {
            text, last_read, ..
        } = &self.phase
        {
            if last_read.is_some() {
                self.put_back(Selection::Clipboard);
                self.put_back(Selection::Primary);
                self.phase = Phase::Serving;
            } else {
                let text = text.clone();
                if self.sources[Selection::Clipboard as usize].is_some() {
                    self.keep(&text);
                } else {
                    self.put_back(Selection::Primary);
                    self.phase = Phase::Serving;
                }
                say(answer::UNREAD);
            }
        }
        Ok(())
    }

    /// Offers the text like any copied text.
    fn keep(&mut self, text: &str) {
        self.offer(Selection::Clipboard, Some(plain_text(text)));
        self.put_back(Selection::Primary);
        self.phase = Phase::Serving;
    }

    /// Restores what the user had, unless something was copied since.
    fn put_back(&mut self, selection: Selection) {
        if self.sources[selection as usize].is_some() {
            let content = self.saved[selection as usize].take();
            self.offer(selection, content);
        }
    }

    /// None empties the selection.
    fn offer(&mut self, selection: Selection, content: Option<Content>) {
        let source = content.map(|content| {
            let types: Vec<String> = content.iter().map(|(name, _)| name.clone()).collect();
            let source = self.manager.create_data_source(&self.handle, content);
            for name in types {
                source.offer(name);
            }
            source
        });
        match selection {
            Selection::Clipboard => self.device.set_selection(source.as_ref()),
            Selection::Primary => self.device.set_primary_selection(source.as_ref()),
        }
        if let Some(old) = std::mem::replace(&mut self.sources[selection as usize], source) {
            old.destroy();
        }
    }

    /// Saves what was newly copied, as long as no text is being offered.
    fn save_changes(&mut self) {
        for (selection, offer) in std::mem::take(&mut self.changed) {
            if matches!(self.phase, Phase::Watching) {
                self.saved[selection as usize] =
                    offer.as_ref().and_then(|offer| self.read_offer(offer));
            }
            if let Some(offer) = offer {
                offer.destroy();
            }
        }
    }

    fn read_offer(&self, offer: &ExtDataControlOfferV1) -> Option<Content> {
        let types = offer.data::<OfferedTypes>()?.0.lock().unwrap().clone();
        let deadline = Instant::now() + SAVE_TIME;
        let mut space = SAVE_BYTES;
        let mut content = Content::new();
        for name in types_to_save(types) {
            // What does not fit is left out, the rest is still worth keeping.
            if let Ok(Some(data)) = self.receive(offer, &name, space, deadline) {
                space -= data.len();
                content.push((name, data.into()));
            }
        }
        (!content.is_empty()).then_some(content)
    }

    /// Reads one type of an offer. None if it is too big or takes too long.
    fn receive(
        &self,
        offer: &ExtDataControlOfferV1,
        name: &str,
        space: usize,
        deadline: Instant,
    ) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
        let (mut reader, writer) = io::pipe()?;
        offer.receive(name.to_owned(), writer.as_fd());
        self.connection.flush()?;
        drop(writer);

        let mut data = Vec::new();
        let mut chunk = vec![0; 64 * 1024];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut fds = [poll_in(reader.as_raw_fd())];
            poll(&mut fds, left.as_millis() as i32)?;
            if fds[0].revents == 0 {
                if left.is_zero() {
                    return Ok(None);
                }
                continue;
            }
            match reader.read(&mut chunk)? {
                0 => return Ok(Some(data)),
                length if data.len() + length > space => return Ok(None),
                length => data.extend(&chunk[..length]),
            }
        }
    }

    fn send(&mut self, content: &Content, name: &str, target: OwnedFd) {
        let Some((_, data)) = content.iter().find(|(offered, _)| offered == name) else {
            return;
        };
        if TEXT_TYPES.contains(&name)
            && let Phase::Pasting {
                typed: Some(_),
                last_read,
                ..
            } = &mut self.phase
            && last_read.replace(Instant::now()).is_none()
        {
            say(answer::READ);
        }
        let data = data.clone();
        // A slow reader must not hold up everything else.
        self.writers.retain(|writer| !writer.is_finished());
        self.writers.push(thread::spawn(move || {
            // SAFETY: `target` is an open descriptor. Without O_NONBLOCK the
            // write waits for the reader.
            unsafe { libc::fcntl(target.as_raw_fd(), libc::F_SETFL, 0) };
            let _ = File::from(target).write_all(&data);
        }));
    }
}

pub(super) fn plain_text(text: &str) -> Content {
    let data: Arc<[u8]> = text.as_bytes().into();
    TEXT_TYPES
        .iter()
        .map(|name| (name.to_string(), data.clone()))
        .collect()
}

pub(super) fn secret_text(text: &str) -> Content {
    let mut content = plain_text(text);
    content.push((SECRET_TYPE.into(), b"secret".as_slice().into()));
    content
}

/// Leaves out what is not worth or not safe to keep.
pub(super) fn types_to_save(mut types: Vec<String>) -> Vec<String> {
    // Password managers remove their secrets after a while. A copy of ours
    // would stay.
    if types.iter().any(|name| name == SECRET_TYPE) {
        return Vec::new();
    }
    // Apps offer a picture in many formats and convert it when asked, which is
    // slow. One lossless format is enough.
    if types.iter().any(|name| name == "image/png") {
        types.retain(|name| {
            !name.starts_with("image/") || name == "image/png" || name.starts_with("image/svg")
        });
    }
    types
}

/// The MIME types of an offer, collected as they are announced.
#[derive(Default)]
struct OfferedTypes(Mutex<Vec<String>>);

impl Dispatch<ExtDataControlDeviceV1, ()> for Server {
    fn event(
        server: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_device_v1::Event;
        match event {
            Event::Selection { id } => server.changed.push((Selection::Clipboard, id)),
            Event::PrimarySelection { id } => server.changed.push((Selection::Primary, id)),
            Event::Finished => server.finished = true,
            _ => {}
        }
    }

    event_created_child!(Server, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, OfferedTypes::default()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, OfferedTypes> for Server {
    fn event(
        _: &mut Self,
        _: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        types: &OfferedTypes,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            types.0.lock().unwrap().push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, Content> for Server {
    fn event(
        server: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        content: &Content,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_source_v1::Event;
        match event {
            Event::Send { mime_type, fd } => server.send(content, &mime_type, fd),
            // Something else was copied.
            Event::Cancelled => {
                for own in &mut server.sources {
                    own.take_if(|own| own == source);
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Server {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Server: ignore WlSeat);
delegate_noop!(Server: ExtDataControlManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(types: &[&str]) -> Vec<String> {
        types_to_save(types.iter().map(|name| name.to_string()).collect())
    }

    #[test]
    fn saves_one_bitmap_format_and_no_secrets() {
        assert_eq!(
            saved(&["text/html", "image/bmp", "image/png", "image/svg+xml"]),
            ["text/html", "image/png", "image/svg+xml"]
        );
        assert_eq!(saved(&["image/jpeg", "text/plain"]).len(), 2);
        assert!(saved(&["text/plain", SECRET_TYPE]).is_empty());
    }
}
