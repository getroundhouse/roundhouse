//! What a link's handles share: the end, and what wakes whoever writes for it.

use std::collections::BTreeMap;

use delivery::{Connection, End, Numbering};
use parking_lot::Mutex;
use tokio::sync::{Notify, mpsc, oneshot};

use crate::arrivals::Arrived;
use crate::request::Failed;

/// How many frames may wait to be written, or arrivals to be taken, before whoever adds another waits.
pub(crate) const QUEUED: usize = 1024;

/// Who waits for an answer or a reply.
pub(crate) type Waiter<In> = oneshot::Sender<Result<In, Failed<In>>>;

/// What's said on each connection after what was kept.
type Picture<Out> = Box<dyn Fn() -> Vec<Out> + Send + Sync>;

pub(crate) struct Shared<Out, In> {
    pub(crate) end: Mutex<End<Out, Waiter<In>>>,
    /// Woken when there may be something to write, or the connection has been let go of.
    pub(crate) to_write: Notify,
    /// Woken when a frame has been written, or the connection has ended, for whoever waits to say something.
    pub(crate) room: Notify,
    pub(crate) arrivals: mpsc::Sender<Arrived<Out, In>>,
    /// The latest of what's held under each name, which is said first on each connection.
    pub(crate) held: Mutex<BTreeMap<String, Out>>,
    pub(crate) picture: Mutex<Option<Picture<Out>>>,
}

impl<Out, In> Shared<Out, In> {
    pub(crate) fn new(numbering: Numbering, arrivals: mpsc::Sender<Arrived<Out, In>>) -> Self {
        Self {
            end: Mutex::new(End::new(numbering)),
            to_write: Notify::new(),
            room: Notify::new(),
            arrivals,
            held: Mutex::new(BTreeMap::new()),
            picture: Mutex::new(None),
        }
    }

    pub(crate) fn disconnect(&self, connection: Connection) {
        let lost = self.end.lock().disconnected(connection);
        fail(lost, || Failed::Lost);
        self.room.notify_waiters();
    }

    pub(crate) fn gone(&self) {
        let waited = self.end.lock().gone();
        fail(waited, || Failed::Gone);
        self.to_write.notify_waiters();
        self.room.notify_waiters();
    }

    /// Whether `connection` is still the one there is.
    pub(crate) fn is_on(&self, connection: Connection) -> bool {
        self.end.lock().connection() == Some(connection)
    }
}

impl<Out: Clone, In> Shared<Out, In> {
    /// A connection has started, in place of any there was, whose calls are lost.
    pub(crate) fn connect(&self) -> Connection {
        let held = self.held.lock();
        let picture = self.picture.lock().as_ref().map_or_else(Vec::new, |picture| picture());
        let (connection, lost) = self.end.lock().connected(held.values().cloned(), picture);
        drop(held);
        fail(lost, || Failed::Lost);
        // Whoever wrote for the last one finds it let go of.
        self.to_write.notify_waiters();
        self.room.notify_waiters();
        connection
    }
}

/// Tells each who waited that no answer is coming, and why.
pub(crate) fn fail<In>(waited: Vec<Waiter<In>>, why: impl Fn() -> Failed<In>) {
    for waiter in waited {
        // Whoever asked may have stopped waiting.
        let _ = waiter.send(Err(why()));
    }
}
