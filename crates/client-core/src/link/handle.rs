use std::sync::Arc;

use parking_lot::Mutex;

use super::linker::Linker;
use super::{Connect, LinkState, Lost, Waits};
use crate::hub::Kept;
use crate::{FollowError, Hub};

/// Made again on its own thread by [the rule every client follows](crate::link). The thread stops once this has
/// gone, and with it every connection the views' [`Hub`] holds.
pub struct Link<C: Connect> {
    shared: Arc<Shared<C>>,
    changed: flume::Receiver<()>,
    asks: flume::Sender<Ask<C>>,
    #[cfg(test)]
    sync: flume::Sender<flume::Sender<()>>,
}

pub(super) struct Shared<C: Connect> {
    pub(super) state: Mutex<LinkState<C::Failure>>,
    pub(super) kept: Arc<Kept>,
    pub(super) connected: Mutex<Option<C::With>>,
    pub(super) errors: Mutex<Vec<FollowError>>,
    signal: flume::Sender<()>,
}

impl<C: Connect> Shared<C> {
    pub(super) fn tell(&self) {
        let _ = self.signal.try_send(());
    }
}

pub(super) enum Ask<C: Connect> {
    Now,
    With(C),
    After(First<C>),
}

/// Its failure is one only a person can fix.
pub(super) type First<C> = Box<dyn FnOnce(&mut C) -> Result<(), <C as Connect>::Failure> + Send>;

impl<C: Connect> Link<C> {
    pub fn start(connect: C) -> Link<C> {
        Link::start_waiting(connect, Waits::EVERY_CLIENT)
    }

    pub fn start_waiting(connect: C, waits: Waits) -> Link<C> {
        let (signal, changed) = flume::bounded(1);
        let (asks, asked) = flume::unbounded();
        #[cfg(test)]
        let (sync, synced) = flume::unbounded();
        let shared = Arc::new(Shared {
            state: Mutex::new(LinkState::Connecting(None)),
            kept: Arc::new(Kept::new()),
            connected: Mutex::new(None),
            errors: Mutex::new(Vec::new()),
            signal,
        });
        // The connector goes to the thread once it has started, so one that couldn't start can still say why.
        let (give, given) = flume::bounded::<C>(1);
        let on_thread = shared.clone();
        let spawned = std::thread::Builder::new().name("link to hub".to_string()).spawn(move || {
            if let Ok(connect) = given.recv() {
                Linker {
                    connect,
                    shared: on_thread,
                    asks: asked,
                    connection: None,
                    feed: None,
                    #[cfg(test)]
                    sync: synced,
                    #[cfg(test)]
                    pending: None,
                }
                .run(waits);
            }
        });
        match spawned {
            Ok(_) => {
                let _ = give.send(connect);
            }
            Err(e) => {
                *shared.state.lock() = LinkState::Stopped(connect.lost(&Lost::Unstarted(e)));
                shared.tell();
            }
        }
        Link {
            shared,
            changed,
            asks,
            #[cfg(test)]
            sync,
        }
    }

    /// Says that something changed: how the link stands, a new connection, the records, or an error. Changes not yet
    /// read gather into one signal, and each signal goes to one receiver, so one reader listens.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.changed
    }

    pub fn state(&self) -> LinkState<C::Failure> {
        self.shared.state.lock().clone()
    }

    pub fn hub(&self) -> Hub {
        Hub::of(self.shared.kept.clone())
    }

    /// Takes what came with the newest connection, never an older one's, since anything of one before it is out of
    /// date.
    pub fn take_connected(&self) -> Option<C::With> {
        self.shared.connected.lock().take()
    }

    /// What went wrong following the records on a connection that had caught up, which the link carries on with.
    pub fn take_errors(&self) -> Vec<FollowError> {
        std::mem::take(&mut self.shared.errors.lock())
    }

    /// Whatever the link is doing, such as when a phone comes back to the front holding a connection that may have
    /// gone without a word. The waits start again from the first.
    pub fn connect_now(&self) {
        let _ = self.asks.send(Ask::Now);
    }

    /// Reconnects now and uses this connector for every subsequent dial.
    pub fn connect_with(&self, connect: C) {
        let _ = self.asks.send(Ask::With(connect));
    }

    /// Does `first` on the link's thread, trying nothing until it's done, such as stopping a hub so another can start.
    /// If `first` fails, the link waits until it's asked to connect again.
    pub fn connect_after(&self, first: impl FnOnce(&mut C) -> Result<(), C::Failure> + Send + 'static) {
        let _ = self.asks.send(Ask::After(Box::new(first)));
    }

    /// Waits for the link thread to observe any pending feed change or elapsed deadline before replying.
    #[cfg(test)]
    pub(crate) fn sync_for_test(&self) {
        let (done, waited) = flume::bounded(1);
        self.sync.send(done).expect("link thread stopped");
        waited.recv_timeout(waiting::LIMIT).expect("link thread did not answer sync");
    }
}
