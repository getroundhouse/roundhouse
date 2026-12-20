use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::client::subscriptions::Subject;
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{Terminal, TerminalId};
use protocol::terminal::{KeyPress, TerminalSize, TerminalText, TerminalUpdate, Typed};

use super::asking::{self, Waiting};
use super::given::{Given, Queue};
use super::window::{Ask, Pointer, Replied, SelectBy, Window};
use crate::Hub;
use crate::client::follow::{Carried, Following, Reach, Source};
use crate::client::{ClientError, Connection, FollowError, Reply, Result, Subscription, SubscriptionItem};
use crate::drawn::{Frame, Rgb};

/// Long enough that going between a chat and its terminal costs nothing, and short enough that a terminal left behind
/// soon stops costing the link what its program writes.
const LET_GO_AFTER: Duration = Duration::from_secs(30);

/// Bounds the wait for earlier input to leave the view, even if its subscription never opens.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

/// Followed until every clone has gone. One view takes its frames, since taking one empties what's held.
#[derive(Clone)]
pub struct OpenTerminal {
    id: TerminalId,
    pub(super) follow: Following<Held>,
}

#[derive(Default)]
pub(super) struct Held {
    frame: Option<Arc<Frame>>,
    /// Whether the view has taken the last frame. The next is built only then, so frames never queue.
    wanted: bool,
    pub(super) given: Queue,
    ended: bool,
    hidden_since: Option<Instant>,
}

impl OpenTerminal {
    /// Follows on its own thread, on `connection` or the first it's carried on to. It's taken to be shown
    /// until [`OpenTerminal::set_shown`] says otherwise.
    pub(crate) fn start(connection: Option<&Connection>, id: &TerminalId) -> Self {
        Self::letting_go_after(connection, id, LET_GO_AFTER)
    }

    pub(super) fn letting_go_after(connection: Option<&Connection>, id: &TerminalId, after: Duration) -> Self {
        let (waiting, replies) = flume::unbounded();
        let unstarted = Following::unstarted(Held::default());
        let source = TerminalSource {
            id: id.clone(),
            window: Window::new(),
            follow: unstarted.reach(),
            waiting,
            copies: Vec::new(),
            let_go_after: after,
        };
        let follow = unstarted.start(connection, move || source);
        asking::start(replies, follow.giver());
        Self { id: id.clone(), follow }
    }

    pub fn id(&self) -> &TerminalId {
        &self.id
    }

    /// It holds one signal at a time, so what comes while a view is busy gathers into one.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.follow.changed
    }

    /// `None` unless a frame has come since the last was taken.
    pub fn take_frame(&self) -> Option<Arc<Frame>> {
        let (frame, was_wanted) =
            self.follow.quietly(|held| (held.frame.take(), std::mem::replace(&mut held.wanted, true)));
        if !was_wanted {
            self.follow.wake();
        }
        frame
    }

    /// Once no view has shown it for 30 seconds, it's let go, and the hub sends it nothing. Shown again, it draws the
    /// rows it had until a new picture comes.
    pub fn set_shown(&self, shown: bool) {
        let changed = self.follow.quietly(|held| {
            let changed = held.hidden_since.is_none() != shown;
            if changed {
                held.hidden_since = (!shown).then(Instant::now);
            }
            changed
        });
        if changed {
            self.follow.wake();
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown(&self) -> bool {
        self.follow.read(|held| held.hidden_since.is_none())
    }

    pub fn ended(&self) -> bool {
        self.follow.read(|held| held.ended)
    }

    /// Sends a key press, and takes the view back to the screen from wherever the history is scrolled to. Nothing is
    /// sent before the first picture.
    pub fn key(&self, press: KeyPress) {
        self.give(Given::Key(press));
    }

    /// Sent marked as pasted, for a program that asks.
    pub fn paste(&self, text: String) {
        self.give(Given::Paste(text));
    }

    /// Sends `text` as it is, whatever modes the program set, for a key a client gives its own meaning, such as
    /// Command-Left on a Mac.
    pub fn send_text(&self, text: String) {
        self.give(Given::Text(text));
    }

    /// Negative is up. It scrolls through the history, or is sent to a full-screen program.
    pub fn wheel(&self, lines: isize) {
        self.give(Given::Wheel(lines));
    }

    /// The terminal is asked to take `size`, and again on each new connection. A size another client gives it is
    /// kept until the room changes. The view's top and what's selected stay on their rows through a size it asked
    /// for, and go to the bottom with nothing selected through one another client gave.
    pub fn fit(&self, size: TerminalSize) {
        self.give(Given::Fit(size));
    }

    /// Asks the hub to stop this shell after the view has sent or dropped earlier input and resizes.
    /// As with [`Hub::ask`], the call stays on the connection ready now, even if the view moves to another.
    pub fn close_shell(&self, hub: &Hub) -> Reply<Terminal> {
        self.close_shell_until(hub, Instant::now() + CLOSE_WAIT)
    }

    pub(super) fn close_shell_until(&self, hub: &Hub, deadline: Instant) -> Reply<Terminal> {
        let connection = match hub.ready() {
            Ok(connection) => connection,
            Err(error) => return Reply::now(Err(error)),
        };
        let id = self.id.clone();
        let (sent, earlier) = flume::bounded(1);
        self.give(Given::BeforeClose(sent));
        connection.start(move |connection| match earlier.recv_deadline(deadline) {
            Ok(()) if Instant::now() < deadline => connection.terminal_close(&id),
            Err(flume::RecvTimeoutError::Disconnected) => Err(ClientError::Disconnected),
            Ok(()) | Err(flume::RecvTimeoutError::Timeout) => Err(ClientError::Io(std::io::ErrorKind::TimedOut.into())),
        })
    }

    /// Sets the colours of a cell that sets none, unless the program set its colours. Ghostty's are used until then.
    pub fn set_colors(&self, foreground: Rgb, background: Rgb) {
        self.give(Given::Colors(foreground, background));
    }

    /// Starts a selection, or selects the word or the line there, as `by` says.
    pub fn press(&self, at: Pointer, by: SelectBy) {
        self.give(Given::Press(at, by));
    }

    pub fn drag(&self, at: Pointer) {
        self.give(Given::Drag(at));
    }

    pub fn release(&self) {
        self.give(Given::Release);
    }

    pub fn select_all(&self) {
        self.give(Given::SelectAll);
    }

    /// A complete copy can be empty. With no selection or a failed read, the sender drops without sending text.
    pub fn selected_text(&self) -> flume::Receiver<String> {
        let (reply, selected) = flume::bounded(1);
        self.give(Given::SelectedText(reply));
        selected
    }

    fn give(&self, given: Given) {
        self.follow.quietly(|held| held.given.give(given));
        self.follow.wake();
    }

    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(self.follow.giver())
    }

    /// True once it has caught up on a connection, until that one goes.
    pub fn connected(&self) -> bool {
        self.follow.connected()
    }

    pub fn take_errors(&self) -> Vec<FollowError> {
        self.follow.take_errors()
    }
}

struct TerminalSource {
    id: TerminalId,
    window: Window,
    follow: Reach<Held>,
    waiting: flume::Sender<(Connection, Waiting)>,
    /// Asked for while the selection was still coming, and sent once it has.
    copies: Vec<flume::Sender<String>>,
    let_go_after: Duration,
}

impl Source for TerminalSource {
    type Held = Held;

    fn resume(&mut self, connection: &Connection, held: &Mutex<Held>) -> Result<Subscription> {
        let watched = connection.follow(Subject::Terminal { id: self.id.clone() });
        // Its record has gone with its shell, which may have ended while there was no connection to hear it. The
        // window keeps what it showed.
        if watched.as_ref().is_err_and(ClientError::is_not_found) {
            held.lock().ended = true;
        }
        watched
    }

    fn apply(&mut self, connection: &Connection, held: &Mutex<Held>, item: SubscriptionItem) -> Result<bool> {
        let ended = match item {
            SubscriptionItem::TerminalPicture(picture) => {
                let asks = self
                    .window
                    .take(*picture)
                    .map_err(|_| ClientError::Unexpected("a picture lacked rows the client didn't hold".to_string()))?;
                self.send(Some(connection), asks);
                false
            }
            SubscriptionItem::Terminal(TerminalUpdate::Exited(_)) => true,
            // What's sent of a terminal that isn't watched, and what a newer hub sends, change nothing.
            SubscriptionItem::Terminal(_)
            | SubscriptionItem::Event(_)
            | SubscriptionItem::Tail(_)
            | SubscriptionItem::Delta(_)
            | SubscriptionItem::Notice(_)
            | SubscriptionItem::Listed(_) => return Ok(false),
        };
        if ended {
            held.lock().ended = true;
        }
        Ok(self.settle(Some(connection), held) || ended)
    }

    /// What's given changes the window with or without a connection. What it would ask of the hub is dropped while
    /// there's none.
    fn asked(&mut self, connection: Option<&Connection>, held: &Mutex<Held>, _: &dyn Fn()) -> Result<bool> {
        Ok(self.settle(connection, held))
    }

    fn wanted_until(&self, held: &Mutex<Held>) -> Option<Instant> {
        held.lock().hidden_since.map(|since| since + self.let_go_after)
    }

    fn reconnected(&mut self) {
        self.window.disconnected();
        // Nothing is copied without a connection.
        self.copies.clear();
    }
}

impl TerminalSource {
    /// Returns whether it built a frame.
    fn settle(&mut self, connection: Option<&Connection>, held: &Mutex<Held>) -> bool {
        // Under one lock, so a view that gives something, then takes a frame, as it gives its colours, gets one with
        // what it gave in.
        let (given, wanted, connection) = {
            let mut held = held.lock();
            let mut given = held.given.take();
            // The last frame can outlive its shell. Even on this connection the ID could now name another shell.
            if held.ended {
                self.copies.clear();
                given.retain(|item| !matches!(item, Given::SelectedText(_) | Given::Replied(..)));
            }
            // A wake or picture can reach here on the old connection after a handoff has been queued. Check after
            // taking the input, before releasing the lock, so input queued at the handoff is processed offline.
            let connection = connection.filter(|_| !self.follow.reconnect_pending());
            (given, held.wanted, connection)
        };
        for given in given {
            let asks = self.answer(connection, given);
            self.send(connection, asks);
        }
        if !self.window.selection_coming() {
            for reply in std::mem::take(&mut self.copies) {
                self.copy(connection, reply);
            }
        }
        if !wanted {
            return false;
        }
        let Some(frame) = self.window.frame() else { return false };
        let mut held = held.lock();
        held.frame = Some(frame);
        held.wanted = false;
        true
    }

    fn answer(&mut self, connection: Option<&Connection>, given: Given) -> Vec<Ask> {
        let window = &mut self.window;
        match given {
            Given::Key(press) => window.typed(Typed::Key(press)),
            Given::Paste(text) => window.typed(Typed::Paste { text }),
            Given::Text(text) => window.typed(Typed::Text { text }),
            Given::Wheel(lines) => window.wheel(lines),
            Given::Fit(room) => window.fit(room),
            Given::BeforeClose(sent) => {
                let _ = sent.send(());
                Vec::new()
            }
            Given::Colors(foreground, background) => {
                window.set_colors(foreground, background);
                Vec::new()
            }
            Given::Press(at, by) => window.press(at, by),
            Given::Drag(at) => window.drag(at),
            Given::Release => {
                window.release();
                Vec::new()
            }
            Given::SelectAll => {
                window.select_all();
                Vec::new()
            }
            Given::SelectedText(reply) => {
                if window.selection_coming() {
                    self.copies.push(reply);
                } else {
                    self.copy(connection, reply);
                }
                Vec::new()
            }
            Given::Fitted(fit) => window.replied(fit),
            Given::Replied(origin, replied) => {
                // The replacement can show the same numbering. Only accept answers from the connection in view.
                if connection.is_some_and(|c| origin.matches(c)) { window.replied(replied) } else { Vec::new() }
            }
        }
    }

    fn copy(&self, connection: Option<&Connection>, reply: flume::Sender<String>) {
        if let (Some(connection), Some((numbering, range))) = (connection, self.window.selected()) {
            let request = TerminalText { id: self.id.clone(), numbering, range, rectangle: false };
            let copy = Waiting::Copy { deadline: Instant::now() + RPC_TIMEOUT, request, reply };
            let _ = self.waiting.send((connection.clone(), copy));
        }
    }

    /// What can't be sent is dropped, and the window is told, so it asks again for what it still lacks.
    fn send(&mut self, connection: Option<&Connection>, asks: Vec<Ask>) {
        for ask in asks {
            let sent = connection.map(|connection| (connection, asking::send(connection, &self.id, ask)));
            match sent {
                Some((connection, Ok(Some(waiting)))) => {
                    let _ = self.waiting.send((connection.clone(), waiting));
                }
                Some((_, Ok(None))) => {}
                Some((_, Err(_))) | None => {
                    let asks = self.window.replied(Replied::Failed);
                    debug_assert!(asks.is_empty(), "a failure asks for nothing more");
                }
            }
        }
    }
}
