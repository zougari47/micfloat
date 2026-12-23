//! The clipboard process on a desktop without layer-shell. It does what
//! `linux::clipboard_server` does, and answers the dictation in the same
//! words, but owns X11 selections. On a Wayland desktop that runs XWayland
//! the desktop passes these on to its Wayland programs.
//!
//! `Board` decides what is offered and when. `Server` does what it says on
//! the X11 display.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    self, Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property,
    SelectionNotifyEvent, SelectionRequestEvent, Timestamp, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

use super::{Display, Failure};
use crate::linux::clipboard::{Request, answer};
use crate::linux::clipboard_server::{
    READ_QUIET, READ_TIMEOUT, SAVE_BYTES, SAVE_TIME, TEXT_TYPES, plain_text, poll, poll_in, say,
    secret_text, types_to_save,
};
use crate::linux::wait_for;

/// What an owner of a selection answers about the selection itself. None
/// of it is content to keep.
const NOT_CONTENT: [&str; 7] = [
    "TARGETS",
    "MULTIPLE",
    "TIMESTAMP",
    "SAVE_TARGETS",
    "DELETE",
    "INSERT_SELECTION",
    "INSERT_PROPERTY",
];
/// How long the display may take to tell the time.
const CLOCK_TIME: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Selection {
    Clipboard = 0,
    Primary = 1,
}

const BOTH: [Selection; 2] = [Selection::Clipboard, Selection::Primary];

/// One form of what is on a selection.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    /// What an app asks for to get this form.
    name: String,
    data: Arc<[u8]>,
    /// How many bits one unit of the data has: 8, 16 or 32.
    format: u8,
    /// What the data is, as its owner said. Nothing for text of this
    /// program, which is what it was asked for.
    kind: Option<Atom>,
}

type Content = Vec<Item>;

/// Text of this program in the forms that apps ask for.
fn items(content: crate::linux::clipboard_server::Content) -> Content {
    let item = |(name, data)| Item {
        name,
        data,
        format: 8,
        kind: None,
    };
    content.into_iter().map(item).collect()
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

/// What the two selections should hold, from what the dictation asks and
/// what the apps do. It knows nothing of X11.
struct Board {
    phase: Phase,
    /// What to put back after a paste.
    saved: [Option<Content>; 2],
    /// What this process offers. Nothing if the selection is not its own.
    offered: [Option<Content>; 2],
    /// The selections whose owner the display has to be told again.
    stale: Vec<Selection>,
    /// What to answer the dictation.
    answers: Vec<&'static str>,
    finished: bool,
}

impl Board {
    fn new() -> Self {
        Self {
            phase: Phase::Watching,
            saved: [None, None],
            offered: [None, None],
            stale: Vec::new(),
            answers: Vec::new(),
            finished: false,
        }
    }

    fn is_done(&self) -> bool {
        self.finished
            || matches!(self.phase, Phase::Serving) && self.offered.iter().all(Option::is_none)
    }

    fn is_watching(&self) -> bool {
        matches!(self.phase, Phase::Watching)
    }

    /// Whether a request is answered at once. After the paste keys the
    /// answer is that an app has read the text, or that none did.
    fn answers_at_once(&self) -> bool {
        !matches!(self.phase, Phase::Pasting { typed: Some(_), .. })
    }

    fn handle(&mut self, request: Request, now: Instant) {
        match request {
            Request::Paste(text) => {
                for selection in BOTH {
                    self.offer(selection, Some(items(secret_text(&text))));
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
                    *typed = Some(now);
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
    fn advance(&mut self, now: Instant) {
        if self.deadline().is_none_or(|deadline| now < deadline) {
            return;
        }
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
                if self.offered[Selection::Clipboard as usize].is_some() {
                    self.keep(&text);
                } else {
                    self.put_back(Selection::Primary);
                    self.phase = Phase::Serving;
                }
                self.answers.push(answer::UNREAD);
            }
        }
    }

    /// Offers the text like any copied text.
    fn keep(&mut self, text: &str) {
        self.offer(Selection::Clipboard, Some(items(plain_text(text))));
        self.put_back(Selection::Primary);
        self.phase = Phase::Serving;
    }

    /// Restores what the user had, unless something was copied since.
    fn put_back(&mut self, selection: Selection) {
        if self.offered[selection as usize].is_some() {
            let content = self.saved[selection as usize].take();
            self.offer(selection, content);
        }
    }

    /// None empties the selection.
    fn offer(&mut self, selection: Selection, content: Option<Content>) {
        self.offered[selection as usize] = content;
        self.stale.push(selection);
    }

    /// Another program has copied something, or the display did not give
    /// the selection to this one.
    fn lost(&mut self, selection: Selection) {
        self.offered[selection as usize] = None;
    }

    /// Keeps what the user has copied, as long as no text is being offered.
    fn save(&mut self, selection: Selection, content: Option<Content>) {
        if self.is_watching() {
            self.saved[selection as usize] = content;
        }
    }

    /// What an app gets that asks for one form of a selection.
    fn read(&mut self, selection: Selection, name: &str, now: Instant) -> Option<Item> {
        let content = self.offered[selection as usize].as_ref()?;
        let item = content.iter().find(|item| item.name == name)?.clone();
        if TEXT_TYPES.contains(&name)
            && let Phase::Pasting {
                typed: Some(_),
                last_read,
                ..
            } = &mut self.phase
            && last_read.replace(now).is_none()
        {
            self.answers.push(answer::READ);
        }
        Some(item)
    }
}

/// Runs until the clipboard process is no longer needed.
pub fn serve() -> Result<(), Failure> {
    let mut server = Server::start()?;
    // What the user has copied before the dictation.
    for selection in BOTH {
        server.save(selection)?;
    }

    // Unlike `Stdin` this has no buffer, in which the rest of a long text
    // would wait unnoticed.
    let mut stdin = Some(File::from(io::stdin().as_fd().try_clone_to_owned()?));
    let mut received = Vec::new();
    while !server.board.is_done() {
        server.take_events()?;
        if server
            .board
            .deadline()
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            // Learn about anything that was copied until now, and leave
            // that alone.
            server.catch_up()?;
            server.board.advance(Instant::now());
        }
        server.apply()?;
        if server.board.is_done() {
            break;
        }

        let connection = &server.display.connection;
        connection.flush()?;
        // Something may have arrived while the display answered a question.
        if let Some(event) = connection.poll_for_event()? {
            server.waiting.push_back(event);
            continue;
        }
        let timeout = server.board.deadline().map_or(-1, |deadline| {
            // Rounded up, so that the deadline has passed afterwards.
            deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as i32
                + 1
        });
        let mut fds = [
            poll_in(server.display.descriptor()),
            // Negative descriptors are ignored.
            poll_in(if stdin.is_some() { libc::STDIN_FILENO } else { -1 }),
        ];
        poll(&mut fds, timeout)?;
        if let Some(input) = &mut stdin
            && fds[1].revents != 0
        {
            let mut chunk = [0; 4096];
            match input.read(&mut chunk)? {
                0 => {
                    stdin = None;
                    server.board.dictation_ended();
                }
                length => received.extend(&chunk[..length]),
            }
        }
        while let Some(request) = Request::take(&mut received) {
            // Learn about anything copied until now first.
            server.catch_up()?;
            server.board.handle(request, Instant::now());
            server.apply()?;
            server.display.connection.sync()?;
            if server.board.answers_at_once() {
                say(answer::READY);
            }
        }
    }
    Ok(())
}

/// The names that the display has numbers for, and that this process uses
/// all the time.
struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    incr: Atom,
    utf8: Atom,
    /// Where content that is asked of another program arrives.
    arrival: Atom,
    /// Written to learn the time of the display.
    clock: Atom,
}

struct Server {
    display: Display,
    /// The window that owns the selections. It is never shown.
    window: xproto::Window,
    atoms: Atoms,
    names: HashMap<Atom, String>,
    numbers: HashMap<String, Atom>,
    /// What the display has sent and nobody has looked at yet.
    waiting: VecDeque<Event>,
    board: Board,
    /// When each selection became this window's, in the time of the display.
    taken: [Timestamp; 2],
    /// The most bytes that fit in one request to the display.
    limit: usize,
}

impl Server {
    fn start() -> Result<Self, Failure> {
        let display = Display::open()?;
        let connection = &display.connection;
        let window = connection.generate_id()?;
        connection.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            display.root(),
            -10,
            -10,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        let atoms = Atoms {
            clipboard: display.atom("CLIPBOARD")?,
            targets: display.atom("TARGETS")?,
            timestamp: display.atom("TIMESTAMP")?,
            incr: display.atom("INCR")?,
            utf8: display.atom("UTF8_STRING")?,
            arrival: display.atom("MICFLOAT_ARRIVAL")?,
            clock: display.atom("MICFLOAT_CLOCK")?,
        };
        // Tells when another program copies something. A display without
        // this extension tells nothing, and only what was copied before
        // the dictation is put back.
        if connection.xfixes_query_version(5, 0)?.reply().is_ok() {
            let about = SelectionEventMask::SET_SELECTION_OWNER
                | SelectionEventMask::SELECTION_WINDOW_DESTROY
                | SelectionEventMask::SELECTION_CLIENT_CLOSE;
            for selection in [atoms.clipboard, AtomEnum::PRIMARY.into()] {
                connection.xfixes_select_selection_input(window, selection, about)?;
            }
        }
        let limit = connection.maximum_request_bytes().saturating_sub(1024);
        Ok(Self {
            display,
            window,
            atoms,
            names: HashMap::new(),
            numbers: HashMap::new(),
            waiting: VecDeque::new(),
            board: Board::new(),
            taken: [x11rb::CURRENT_TIME; 2],
            limit,
        })
    }

    fn atom_of(&self, selection: Selection) -> Atom {
        match selection {
            Selection::Clipboard => self.atoms.clipboard,
            Selection::Primary => AtomEnum::PRIMARY.into(),
        }
    }

    fn selection_of(&self, atom: Atom) -> Option<Selection> {
        BOTH.into_iter()
            .find(|selection| self.atom_of(*selection) == atom)
    }

    fn number(&mut self, name: &str) -> Result<Atom, Failure> {
        if let Some(atom) = self.numbers.get(name) {
            return Ok(*atom);
        }
        let atom = self.display.atom(name)?;
        self.numbers.insert(name.to_owned(), atom);
        Ok(atom)
    }

    fn name(&mut self, atom: Atom) -> Result<String, Failure> {
        if let Some(name) = self.names.get(&atom) {
            return Ok(name.clone());
        }
        let reply = self.display.connection.get_atom_name(atom)?.reply()?;
        let name = String::from_utf8_lossy(&reply.name).into_owned();
        self.names.insert(atom, name.clone());
        Ok(name)
    }

    fn owner(&self, selection: Selection) -> Result<xproto::Window, Failure> {
        let asked = self
            .display
            .connection
            .get_selection_owner(self.atom_of(selection))?;
        Ok(asked.reply()?.owner)
    }

    /// Waits for something that the display sends and `wanted` takes. All
    /// else is kept for `take_events`. Nothing if it does not come in time.
    fn wait(
        &mut self,
        deadline: Instant,
        wanted: impl Fn(&Event) -> bool,
    ) -> Result<Option<Event>, Failure> {
        self.display.connection.flush()?;
        loop {
            while let Some(event) = self.display.connection.poll_for_event()? {
                if wanted(&event) {
                    return Ok(Some(event));
                }
                self.waiting.push_back(event);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            wait_for(&[self.display.descriptor()], Some(left));
        }
    }

    /// The time of the display, which a new owner of a selection has to
    /// tell. Learned by writing nothing to a property of the own window.
    fn time(&mut self) -> Result<Timestamp, Failure> {
        let (window, clock) = (self.window, self.atoms.clock);
        self.display.connection.change_property(
            PropMode::APPEND,
            window,
            clock,
            AtomEnum::STRING,
            8,
            0,
            &[],
        )?;
        let written = |event: &Event| {
            matches!(event, Event::PropertyNotify(change)
                if change.window == window && change.atom == clock)
        };
        match self.wait(Instant::now() + CLOCK_TIME, written)? {
            Some(Event::PropertyNotify(change)) => Ok(change.time),
            _ => Ok(x11rb::CURRENT_TIME),
        }
    }

    /// Handles what the display has sent.
    fn take_events(&mut self) -> Result<(), Failure> {
        loop {
            let event = match self.waiting.pop_front() {
                Some(event) => event,
                None => match self.display.connection.poll_for_event()? {
                    Some(event) => event,
                    None => return Ok(()),
                },
            };
            match event {
                Event::SelectionRequest(request) => self.answer(request)?,
                Event::SelectionClear(cleared) => {
                    if let Some(selection) = self.selection_of(cleared.selection) {
                        self.check(selection)?;
                    }
                }
                Event::XfixesSelectionNotify(change) => {
                    let Some(selection) = self.selection_of(change.selection) else {
                        continue;
                    };
                    if change.owner != self.window {
                        self.check(selection)?;
                        self.save(selection)?;
                    }
                }
                // An app that went away before it got its answer, or
                // something that needs none.
                _ => {}
            }
        }
    }

    /// Everything that happened until now, also what the display has not
    /// sent yet.
    fn catch_up(&mut self) -> Result<(), Failure> {
        self.display.connection.sync()?;
        self.take_events()
    }

    /// Notices that a selection is no longer this window's. The display is
    /// asked, because what it sent can be older than the last change.
    fn check(&mut self, selection: Selection) -> Result<(), Failure> {
        if self.owner(selection)? != self.window {
            self.board.lost(selection);
        }
        Ok(())
    }

    /// Does on the display what the board has decided, and tells the
    /// dictation what the board answers.
    fn apply(&mut self) -> Result<(), Failure> {
        for selection in std::mem::take(&mut self.board.stale) {
            let atom = self.atom_of(selection);
            if self.board.offered[selection as usize].is_some() {
                // Set again also for new content of the same owner: that
                // is how others learn that the content has changed.
                let time = self.time()?;
                self.display
                    .connection
                    .set_selection_owner(self.window, atom, time)?;
                self.taken[selection as usize] = time;
                self.check(selection)?;
            } else if self.owner(selection)? == self.window {
                self.display.connection.set_selection_owner(
                    x11rb::NONE,
                    atom,
                    x11rb::CURRENT_TIME,
                )?;
            }
        }
        for answer in std::mem::take(&mut self.board.answers) {
            say(answer);
        }
        self.display.connection.flush()?;
        Ok(())
    }

    /// Gives an app the form that it asks for, or tells it that there is
    /// none.
    fn answer(&mut self, request: SelectionRequestEvent) -> Result<(), Failure> {
        // Very old apps name no property, and mean the one called as the
        // form.
        let property = match request.property {
            x11rb::NONE => request.target,
            property => property,
        };
        let given = self.give(&request, property)?;
        let done = SelectionNotifyEvent {
            response_type: xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if given { property } else { x11rb::NONE },
        };
        let connection = &self.display.connection;
        connection.send_event(false, request.requestor, EventMask::NO_EVENT, done)?;
        connection.flush()?;
        for answer in std::mem::take(&mut self.board.answers) {
            say(answer);
        }
        Ok(())
    }

    /// Writes what was asked for to the property of the app's window.
    /// False if this process has nothing like it.
    fn give(&mut self, request: &SelectionRequestEvent, property: Atom) -> Result<bool, Failure> {
        let Some(selection) = self.selection_of(request.selection) else {
            return Ok(false);
        };
        let Some(content) = &self.board.offered[selection as usize] else {
            return Ok(false);
        };
        let to = request.requestor;
        if request.target == self.atoms.targets {
            let names: Vec<String> = content.iter().map(|item| item.name.clone()).collect();
            let mut forms = vec![self.atoms.targets, self.atoms.timestamp];
            for name in names {
                forms.push(self.number(&name)?);
            }
            let connection = &self.display.connection;
            connection.change_property32(PropMode::REPLACE, to, property, AtomEnum::ATOM, &forms)?;
            return Ok(true);
        }
        if request.target == self.atoms.timestamp {
            let taken = [self.taken[selection as usize]];
            let (connection, whole) = (&self.display.connection, AtomEnum::INTEGER);
            connection.change_property32(PropMode::REPLACE, to, property, whole, &taken)?;
            return Ok(true);
        }
        let name = self.name(request.target)?;
        let Some(item) = self.board.read(selection, &name, Instant::now()) else {
            return Ok(false);
        };
        let kind = match item.kind {
            Some(kind) => kind,
            // Text in whatever form the owner likes is text in UTF-8.
            None if name == "TEXT" => self.atoms.utf8,
            None => request.target,
        };
        let units = item.data.len() / usize::from(item.format / 8).max(1);
        self.display.connection.change_property(
            PropMode::REPLACE,
            to,
            property,
            kind,
            item.format,
            units as u32,
            &item.data,
        )?;
        Ok(true)
    }

    /// Reads what another program has on a selection, so that it can be
    /// put back after the paste. Only while no text is being offered.
    fn save(&mut self, selection: Selection) -> Result<(), Failure> {
        if !self.board.is_watching() {
            return Ok(());
        }
        let owner = self.owner(selection)?;
        if owner == self.window {
            return Ok(());
        }
        let content = if owner == x11rb::NONE {
            None
        } else {
            self.read(selection)?
        };
        self.board.save(selection, content);
        Ok(())
    }

    fn read(&mut self, selection: Selection) -> Result<Option<Content>, Failure> {
        let deadline = Instant::now() + SAVE_TIME;
        let targets = self.atoms.targets;
        let Some(forms) = self.ask(selection, targets, self.limit, deadline)? else {
            return Ok(None);
        };
        let mut names = Vec::new();
        for form in atoms_in(&forms.data) {
            names.push(self.name(form)?);
        }
        let mut space = SAVE_BYTES;
        let mut content = Content::new();
        for name in types_to_save(worth_keeping(names)) {
            let form = self.number(&name)?;
            // What does not fit is left out, the rest is still worth
            // keeping. So is what is too big to give back in one request.
            let room = space.min(self.limit);
            if let Some(got) = self.ask(selection, form, room, deadline)? {
                space -= got.data.len();
                content.push(Item {
                    name,
                    data: got.data.into(),
                    format: got.format,
                    kind: Some(got.kind),
                });
            }
        }
        Ok((!content.is_empty()).then_some(content))
    }

    /// Asks the owner of a selection for one form of it. Nothing if the
    /// owner has no such form, if it is more than `room` bytes, or if it
    /// takes too long.
    fn ask(
        &mut self,
        selection: Selection,
        form: Atom,
        room: usize,
        deadline: Instant,
    ) -> Result<Option<Got>, Failure> {
        let (window, arrival) = (self.window, self.atoms.arrival);
        let selection = self.atom_of(selection);
        let connection = &self.display.connection;
        connection.delete_property(window, arrival)?;
        connection.convert_selection(window, selection, form, arrival, x11rb::CURRENT_TIME)?;
        let answered = |event: &Event| {
            matches!(event, Event::SelectionNotify(done)
                if done.requestor == window && done.selection == selection && done.target == form)
        };
        match self.wait(deadline, answered)? {
            Some(Event::SelectionNotify(done)) if done.property != x11rb::NONE => {}
            _ => return Ok(None),
        }
        let connection = &self.display.connection;
        let any = AtomEnum::ANY;
        let first = connection.get_property(false, window, arrival, any, 0, 0)?.reply()?;
        if first.type_ != self.atoms.incr {
            if first.bytes_after as usize > room {
                connection.delete_property(window, arrival)?;
                return Ok(None);
            }
            let all = first.bytes_after.div_ceil(4);
            let whole = connection.get_property(true, window, arrival, any, 0, all)?.reply()?;
            return Ok(Some(Got {
                kind: whole.type_,
                format: whole.format,
                data: whole.value,
            }));
        }
        // Too much for one answer: the owner sends it in pieces, each
        // after the piece before it was taken away.
        connection.delete_property(window, arrival)?;
        let piece = |event: &Event| {
            matches!(event, Event::PropertyNotify(change)
                if change.window == window
                    && change.atom == arrival
                    && change.state == Property::NEW_VALUE)
        };
        let mut got = Got {
            kind: x11rb::NONE,
            format: 8,
            data: Vec::new(),
        };
        loop {
            if self.wait(deadline, piece)?.is_none() {
                return Ok(None);
            }
            let connection = &self.display.connection;
            let most = u32::MAX / 4;
            let part = connection.get_property(true, window, arrival, any, 0, most)?.reply()?;
            if part.value.is_empty() {
                return Ok(Some(got));
            }
            if got.data.len() + part.value.len() > room {
                return Ok(None);
            }
            (got.kind, got.format) = (part.type_, part.format);
            got.data.extend(part.value);
        }
    }
}

/// One form of a selection, as its owner gave it.
struct Got {
    kind: Atom,
    format: u8,
    data: Vec<u8>,
}

/// The numbers in the answer to the question which forms there are.
fn atoms_in(data: &[u8]) -> Vec<Atom> {
    let atom = |bytes: &[u8]| Atom::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    data.chunks_exact(4).map(atom).collect()
}

/// The forms that are content.
fn worth_keeping(mut names: Vec<String>) -> Vec<String> {
    names.retain(|name| !NOT_CONTENT.contains(&name.as_str()));
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIPBOARD: Selection = Selection::Clipboard;
    const PRIMARY: Selection = Selection::Primary;

    fn paste(text: &str) -> Request {
        Request::Paste(text.into())
    }

    /// Something that the user had copied before.
    fn copied(text: &str) -> Content {
        vec![Item {
            name: "UTF8_STRING".into(),
            data: text.as_bytes().into(),
            format: 8,
            kind: Some(77),
        }]
    }

    fn text_of(board: &Board, selection: Selection) -> Option<String> {
        let content = board.offered[selection as usize].as_ref()?;
        let item = content.iter().find(|item| item.name == "UTF8_STRING")?;
        Some(String::from_utf8_lossy(&item.data).into_owned())
    }

    fn is_secret(board: &Board, selection: Selection) -> bool {
        let content = board.offered[selection as usize].as_ref().unwrap();
        content.iter().any(|item| item.name == "x-kde-passwordManagerHint")
    }

    /// A board that offers "said" and has seen the paste keys at `start`.
    fn pasting(start: Instant) -> Board {
        let mut board = Board::new();
        board.save(CLIPBOARD, Some(copied("before")));
        board.handle(paste("said"), start);
        board.stale.clear();
        board.handle(Request::Typing, start);
        board
    }

    #[test]
    fn a_text_that_was_read_makes_room_for_what_was_there_before() {
        let start = Instant::now();
        let mut board = Board::new();
        board.save(CLIPBOARD, Some(copied("before")));
        board.handle(paste("said"), start);
        // Both selections, hidden from clipboard histories.
        assert_eq!(board.stale, BOTH);
        assert_eq!(text_of(&board, CLIPBOARD).as_deref(), Some("said"));
        assert_eq!(text_of(&board, PRIMARY).as_deref(), Some("said"));
        assert!(is_secret(&board, CLIPBOARD));
        assert!(board.answers_at_once());
        assert_eq!(board.deadline(), None);
        board.stale.clear();

        board.handle(Request::Typing, start);
        assert!(!board.answers_at_once());
        assert_eq!(board.deadline(), Some(start + READ_TIMEOUT));

        let read = start + Duration::from_millis(40);
        let item = board.read(CLIPBOARD, "UTF8_STRING", read).unwrap();
        assert_eq!(&*item.data, b"said");
        assert_eq!((item.format, item.kind), (8, None));
        assert_eq!(board.answers, [answer::READ]);
        // An app that reads twice is told of once.
        let again = read + Duration::from_millis(100);
        board.read(CLIPBOARD, "text/plain", again);
        assert_eq!(board.answers, [answer::READ]);
        // The quiet is counted from the last read.
        assert_eq!(board.deadline(), Some(again + READ_QUIET));

        board.advance(again + READ_QUIET - Duration::from_millis(1));
        assert!(board.stale.is_empty());
        board.advance(again + READ_QUIET);
        assert_eq!(board.stale, BOTH);
        assert_eq!(text_of(&board, CLIPBOARD).as_deref(), Some("before"));
        assert_eq!(board.offered[CLIPBOARD as usize], Some(copied("before")));
        // Nothing was selected before, so nothing is now.
        assert_eq!(board.offered[PRIMARY as usize], None);
        assert_eq!(board.deadline(), None);
        assert!(!board.is_done());
        // Until the user copies something else.
        board.lost(CLIPBOARD);
        assert!(board.is_done());
    }

    #[test]
    fn a_text_that_nobody_read_stays_on_the_clipboard() {
        let start = Instant::now();
        let mut board = pasting(start);
        board.advance(start + READ_TIMEOUT - Duration::from_millis(1));
        assert!(board.answers.is_empty());
        board.advance(start + READ_TIMEOUT);
        assert_eq!(board.answers, [answer::UNREAD]);
        assert_eq!(text_of(&board, CLIPBOARD).as_deref(), Some("said"));
        // Now like any copied text: histories may keep it.
        assert!(!is_secret(&board, CLIPBOARD));
        assert_eq!(board.offered[PRIMARY as usize], None);
        assert!(board.answers_at_once());
        assert!(!board.is_done());
    }

    #[test]
    fn what_the_user_copies_during_the_paste_is_left_alone() {
        let start = Instant::now();
        let mut board = pasting(start);
        board.lost(CLIPBOARD);
        assert_eq!(board.read(CLIPBOARD, "UTF8_STRING", start), None);
        board.advance(start + READ_TIMEOUT);
        assert_eq!(board.answers, [answer::UNREAD]);
        // Only the primary selection is still this program's to change.
        assert_eq!(board.stale, [PRIMARY]);
        assert_eq!(board.offered, [None, None]);
        assert!(board.is_done());
    }

    #[test]
    fn only_a_read_of_text_after_the_keys_counts() {
        let start = Instant::now();
        let mut board = Board::new();
        board.handle(paste("said"), start);
        // A clipboard history looks at once, before the keys.
        assert!(board.read(CLIPBOARD, "UTF8_STRING", start).is_some());
        assert!(board.answers.is_empty());
        board.handle(Request::Typing, start);
        assert!(board.read(CLIPBOARD, "x-kde-passwordManagerHint", start).is_some());
        assert_eq!(board.read(CLIPBOARD, "image/png", start), None);
        assert!(board.answers.is_empty());
        assert_eq!(board.deadline(), Some(start + READ_TIMEOUT));
        // Terminals read the primary selection.
        assert!(board.read(PRIMARY, "STRING", start).is_some());
        assert_eq!(board.answers, [answer::READ]);
    }

    #[test]
    fn a_dictation_that_ends_early_leaves_the_text_as_copied() {
        let mut board = Board::new();
        board.dictation_ended();
        assert!(board.is_done());

        let mut board = Board::new();
        board.save(PRIMARY, Some(copied("selected")));
        board.handle(paste("said"), Instant::now());
        board.dictation_ended();
        assert_eq!(text_of(&board, CLIPBOARD).as_deref(), Some("said"));
        assert!(!is_secret(&board, CLIPBOARD));
        assert_eq!(text_of(&board, PRIMARY).as_deref(), Some("selected"));
        assert!(!board.is_done());

        // After the keys it waits for the app as it would have.
        let start = Instant::now();
        let mut board = pasting(start);
        board.dictation_ended();
        assert!(is_secret(&board, CLIPBOARD));
        assert_eq!(board.deadline(), Some(start + READ_TIMEOUT));
    }

    #[test]
    fn a_copy_is_offered_until_something_else_is_copied() {
        let mut board = Board::new();
        board.handle(Request::Copy("said".into()), Instant::now());
        assert_eq!(text_of(&board, CLIPBOARD).as_deref(), Some("said"));
        assert!(!is_secret(&board, CLIPBOARD));
        // The primary selection was never taken, and is not touched.
        assert_eq!(board.stale, [CLIPBOARD]);
        assert_eq!(board.offered[PRIMARY as usize], None);
        assert!(board.answers_at_once());
        assert!(!board.is_done());
        board.lost(CLIPBOARD);
        assert!(board.is_done());
    }

    #[test]
    fn what_is_copied_is_saved_only_before_the_text_is_offered() {
        let mut board = Board::new();
        board.save(CLIPBOARD, Some(copied("first")));
        board.save(CLIPBOARD, Some(copied("second")));
        board.save(PRIMARY, Some(copied("selected")));
        board.save(PRIMARY, None);
        assert_eq!(board.saved, [Some(copied("second")), None]);
        board.handle(paste("said"), Instant::now());
        // The text itself must not become what is put back.
        board.save(CLIPBOARD, Some(copied("said")));
        assert_eq!(board.saved[CLIPBOARD as usize], Some(copied("second")));
    }

    #[test]
    fn the_forms_of_a_selection_are_read_from_the_answer() {
        let mut data = Vec::new();
        for atom in [1u32, 300, 70000] {
            data.extend(atom.to_ne_bytes());
        }
        assert_eq!(atoms_in(&data), [1, 300, 70000]);
        // Half a number at the end is not one.
        data.extend([1, 2]);
        assert_eq!(atoms_in(&data), [1, 300, 70000]);

        let names = ["TARGETS", "UTF8_STRING", "MULTIPLE", "image/png", "TIMESTAMP"];
        let kept = worth_keeping(names.map(String::from).to_vec());
        assert_eq!(kept, ["UTF8_STRING", "image/png"]);
    }
}
