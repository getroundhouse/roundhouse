//! A terminal someone has open, and the source it's followed from.

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use protocol::model::TerminalId;
use protocol::terminal::{KeyPress, TerminalSize, TerminalUpdate, Typed};

use super::asking::{self, Waiting};
use super::given::{Given, Queue};
use super::window::{Ask, Pointer, Replied, SelectBy, Window};
use crate::client::follow::{Carried, Following, Reach, Source};
use crate::client::{ClientError, Connection, FollowError, Result, Subscription, SubscriptionItem};
use crate::drawn::{Frame, Rgb};
use protocol::client::subscriptions::Follow;

/// How long a terminal goes without being shown before it's let go, as #2099 says: long enough that going between a
/// chat and its terminal costs nothing, and short enough that a terminal left behind a chat soon stops costing the
/// link what its program writes.
const LET_GO_AFTER: Duration = Duration::from_secs(30);

/// A terminal someone has open, followed until every clone of this has gone. One view takes its frames, since taking
/// one empties what's held.
#[derive(Clone)]
pub struct OpenTerminal {
    id: TerminalId,
    pub(super) follow: Following<Held>,
}

#[derive(Default)]
pub(super) struct Held {
    /// The newest frame, which the view hasn't taken yet.
    frame: Option<Arc<Frame>>,
    /// Whether the view has taken the last frame, so the next can be built. None is built until a view takes one, and
    /// then only once it has taken the one before, so frames never queue.
    wanted: bool,
    /// What views gave the window since its thread last looked, and the replies to what it asked.
    pub(super) given: Queue,
    /// Whether its shell has ended, after which nothing more comes.
    ended: bool,
    /// Since when no view has shown it, while none does.
    hidden_since: Option<Instant>,
}

impl OpenTerminal {
    /// Follows the terminal `id` on a thread of its own, so this doesn't wait for the hub, on `connection`, or on the
    /// first it's carried on to if there's none yet. It's taken to be shown until [`OpenTerminal::set_shown`] says
    /// otherwise. A view opens one from its [`Hub`](crate::Hub), which carries it on to each new connection.
    pub(crate) fn start(connection: Option<&Connection>, id: &TerminalId) -> Self {
        Self::letting_go_after(connection, id, LET_GO_AFTER)
    }

    /// As [`OpenTerminal::start`], letting it go once it hasn't been shown for `after`.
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
        asking::start(id.clone(), replies, follow.giver());
        Self { id: id.clone(), follow }
    }

    pub fn id(&self) -> &TerminalId {
        &self.id
    }

    /// Says that something a view shows may have changed: there's a new frame to take, its shell has ended, or the
    /// connection or an error has. It holds one signal at a time, so what comes while a view is busy gathers into one.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.follow.changed
    }

    /// The newest frame, if one has come since the last was taken, after which the next is built, once anything
    /// changes.
    pub fn take_frame(&self) -> Option<Arc<Frame>> {
        let (frame, was_wanted) =
            self.follow.quietly(|held| (held.frame.take(), std::mem::replace(&mut held.wanted, true)));
        if !was_wanted {
            self.follow.wake();
        }
        frame
    }

    /// Whether a view shows it. Once none has for 30 seconds, it's let go, so the hub sends it nothing, and the
    /// terminal's worker sends the hub nothing if no other client watches. Shown again, it draws the rows it had until
    /// a picture of what the terminal shows now comes. It asks for nothing when it's shown again, unless the view's
    /// room changed meanwhile, or the connection did, as [`OpenTerminal::fit`] says.
    pub fn set_shown(&self, shown: bool) {
        let changed = self.follow.quietly(|held| {
            let changed = held.hidden_since.is_none() != shown;
            if changed {
                held.hidden_since = (!shown).then(Instant::now);
            }
            changed
        });
        // So its thread waits for when it's let go, or follows it again.
        if changed {
            self.follow.wake();
        }
    }

    /// Whether a view shows it, as [`OpenTerminal::set_shown`] last said.
    #[cfg(any(test, feature = "testing"))]
    pub fn shown(&self) -> bool {
        self.follow.read(|held| held.hidden_since.is_none())
    }

    /// Whether its shell has ended.
    pub fn ended(&self) -> bool {
        self.follow.read(|held| held.ended)
    }

    /// A key, which the terminal's worker turns into what the program reads, by the modes it set, sent as
    /// [`Connection::terminal_typed`] sends it, once. It also takes the view back to the screen from wherever the
    /// history is scrolled to. Nothing is sent before the first picture.
    pub fn key(&self, press: KeyPress) {
        self.give(Given::Key(press));
    }

    /// Pastes `text`, which the worker marks as pasted for a program that asks, with the control characters that could
    /// end the marks early swapped for spaces, as `protocol::terminal::Typed::Paste` says.
    pub fn paste(&self, text: String) {
        self.give(Given::Paste(text));
    }

    /// Sends `text` as it is, whatever modes the program set, as a key a client gives a meaning of its own sends what it
    /// means, such as Command-Left on a Mac, which goes to the start of the line. Otherwise it's sent as a key is.
    pub fn send_text(&self, text: String) {
        self.give(Given::Text(text));
    }

    /// Turns the wheel by `lines`, up for fewer than none, which scrolls through the history, or is sent to a
    /// full-screen program.
    pub fn wheel(&self, lines: isize) {
        self.give(Given::Wheel(lines));
    }

    /// The view has room for `size`, which the terminal is asked to take if it isn't that size already, and again on
    /// each new connection, once it's shown there, if it's another size there. A new size another client gives it is
    /// kept until the room changes. The view's top and what's selected stay on their rows through a size it asked for,
    /// and go to the bottom with nothing selected through one another client gave.
    pub fn fit(&self, size: TerminalSize) {
        self.give(Given::Fit(size));
    }

    /// The colours a cell that sets none is drawn in, which a view takes from its own look, from now on, unless the
    /// program set its own. Ghostty's are used until then.
    pub fn set_colors(&self, foreground: Rgb, background: Rgb) {
        self.give(Given::Colors(foreground, background));
    }

    /// The pointer's button went down at `at`, which starts a selection, or selects the word or the line there, as `by`
    /// says, which is what the click of a run it was selects by.
    pub fn press(&self, at: Pointer, by: SelectBy) {
        self.give(Given::Press(at, by));
    }

    /// The pointer moved to `at` with the button down, since a press, which takes the selection there.
    pub fn drag(&self, at: Pointer) {
        self.give(Given::Drag(at));
    }

    pub fn release(&self) {
        self.give(Given::Release);
    }

    /// Selects everything, the history too.
    pub fn select_all(&self) {
        self.give(Given::SelectAll);
    }

    /// What's selected, as text, once the hub has sent it all, as the terminal's worker copies it. Nothing comes while
    /// nothing is selected, or without a connection.
    pub fn selected_text(&self) -> flume::Receiver<String> {
        let (reply, selected) = flume::bounded(1);
        self.give(Given::SelectedText(reply));
        selected
    }

    fn give(&self, given: Given) {
        self.follow.quietly(|held| held.given.give(given));
        self.follow.wake();
    }

    /// What carries it on to a new connection, which starts it again from a picture of what the terminal shows, for as
    /// long as a view has it open.
    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(self.follow.giver())
    }

    /// True once it has caught up on a connection, and false from when that goes until it has on another.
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
    /// The replies to wait for, on the thread that waits for them.
    waiting: flume::Sender<Waiting>,
    /// Where to send what's selected, asked while it was still to be settled, once it is.
    copies: Vec<flume::Sender<String>>,
    /// How long it goes without being shown before it's let go.
    let_go_after: Duration,
}

impl Source for TerminalSource {
    type Held = Held;

    fn resume(&mut self, connection: &Connection, held: &Mutex<Held>) -> Result<Subscription> {
        let watched = connection.follow(Follow::Terminal { id: self.id.clone() });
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

    /// What's given to the window changes it whether or not there's a connection, as the wheel scrolls through the
    /// rows it holds without one. What that would ask of the hub is dropped while there's none, as typing over one
    /// that's gone is.
    fn asked(&mut self, connection: Option<&Connection>, held: &Mutex<Held>, _: &dyn Fn()) -> Result<bool> {
        Ok(self.settle(connection, held))
    }

    fn wanted_until(&self, held: &Mutex<Held>) -> Option<Instant> {
        held.lock().hidden_since.map(|since| since + self.let_go_after)
    }

    fn reconnected(&mut self) {
        self.window.disconnected();
        // Nothing is copied without a connection, as `OpenTerminal::selected_text` says.
        self.copies.clear();
    }
}

impl TerminalSource {
    /// Does what views gave the window, in order, then builds the next frame if the view has taken the last, and
    /// anything has changed since. Returns whether it built one.
    fn settle(&mut self, connection: Option<&Connection>, held: &Mutex<Held>) -> bool {
        // Under one lock, so a view that gives something, then takes a frame, as it gives its colours, gets one with
        // what it gave in.
        let (given, wanted, connection) = {
            let mut held = held.lock();
            let given = held.given.take();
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
            Given::Replied(replied) => window.replied(replied),
        }
    }

    /// Asks for the text of what's selected, for `reply`, which nothing is sent to while nothing is, or without a
    /// connection.
    fn copy(&self, connection: Option<&Connection>, reply: flume::Sender<String>) {
        if let (Some(connection), Some((numbering, range))) = (connection, self.window.selected()) {
            let copy = Waiting::Copy { connection: connection.clone(), numbering, range, reply };
            let _ = self.waiting.send(copy);
        }
    }

    /// Sends what the window asked for. What can't be sent, as while there's no connection, is dropped, and the window
    /// is told, so it asks again for what it still lacks.
    fn send(&mut self, connection: Option<&Connection>, asks: Vec<Ask>) {
        for ask in asks {
            let sent = connection.map(|connection| asking::send(connection, &self.id, ask));
            match sent {
                Some(Ok(Some(waiting))) => {
                    let _ = self.waiting.send(waiting);
                }
                Some(Ok(None)) => {}
                Some(Err(_)) | None => {
                    let asks = self.window.replied(Replied::Failed);
                    debug_assert!(asks.is_empty(), "a failure asks for nothing more");
                }
            }
        }
    }
}
