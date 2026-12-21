use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::Mutex;

use super::thread::Follower;
use crate::client::{ClientError, Connection, Result, Subscription, SubscriptionItem};

/// It's made on the thread that follows it, so it needn't be sent between threads.
pub(in crate::client) trait Source: 'static {
    type Held: Send + 'static;

    /// Subscribes, and catches up on what the subscription won't send, such as a list of records. Runs to start with,
    /// after falling behind, and on each new connection.
    fn resume(&mut self, connection: &Connection, held: &Mutex<Self::Held>) -> Result<Subscription>;

    /// Returns whether it changed what's held.
    fn apply(&mut self, connection: &Connection, held: &Mutex<Self::Held>, item: SubscriptionItem) -> Result<bool>;

    /// `connection` is `None` while there's none. Returns whether it changed what's held. `tell` tells readers of a
    /// change made part way, such as a page put in place before the next is fetched.
    fn asked(&mut self, connection: Option<&Connection>, held: &Mutex<Self::Held>, tell: &dyn Fn()) -> Result<bool>;

    /// The new connection may be to another hub. Runs just before [`Source::resume`] does for it, or before it's let
    /// go on it.
    fn reconnected(&mut self) {}

    /// Its subscription is let go after this, until this says it's wanted again. `None` is for as long as there's a
    /// connection. What readers ask is still done while it's let go.
    fn wanted_until(&self, _held: &Mutex<Self::Held>) -> Option<Instant> {
        None
    }
}

/// A connection going isn't one of these, since following carries on over the next connection.
#[derive(Debug, thiserror::Error)]
pub enum FollowError {
    #[error("couldn't follow the hub: {0}")]
    Following(ClientError),
    #[error("couldn't load what was asked for: {0}")]
    Asked(ClientError),
}

pub(in crate::client) struct Shared<H> {
    pub(in crate::client) held: Mutex<H>,
    pub(in crate::client) reconnect: Mutex<Option<Connection>>,
    pub(in crate::client) connected: AtomicBool,
    errors: Mutex<Vec<FollowError>>,
    signal: flume::Sender<()>,
}

/// A handle on something followed. Its thread stops once every clone of this has gone.
pub(in crate::client) struct Following<H> {
    shared: Arc<Shared<H>>,
    pub(in crate::client) changed: flume::Receiver<()>,
    wake: flume::Sender<()>,
}

/// Tells readers of something followed that it changed, without keeping it followed.
#[derive(Clone)]
pub(in crate::client) struct Teller(flume::Sender<()>);

impl Teller {
    pub(in crate::client) fn tell(&self) {
        let _ = self.0.try_send(());
    }
}

impl<H> Clone for Following<H> {
    fn clone(&self) -> Self {
        Self { shared: self.shared.clone(), changed: self.changed.clone(), wake: self.wake.clone() }
    }
}

/// A handle that doesn't keep what's followed, for changing it from outside while it's there.
pub(in crate::client) struct Reach<H>(Weak<Shared<H>>);

impl<H> Clone for Reach<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<H> Reach<H> {
    pub(in crate::client) fn reconnect_pending(&self) -> bool {
        self.0.upgrade().is_some_and(|shared| shared.reconnect.lock().is_some())
    }

    /// Readers are told when `change` returns true. Returns false once every handle on it and its thread have gone.
    pub(in crate::client) fn change(&self, change: impl FnOnce(&mut H) -> bool) -> bool {
        let Some(shared) = self.0.upgrade() else { return false };
        if change(&mut shared.held.lock()) {
            shared.changed();
        }
        true
    }

    /// `None` once every handle on it and its thread have gone.
    #[cfg(test)]
    pub(in crate::client) fn read<T>(&self, read: impl FnOnce(&H) -> T) -> Option<T> {
        let shared = self.0.upgrade()?;
        Some(read(&shared.held.lock()))
    }

    pub(in crate::client) fn reaches(&self, follow: &Following<H>) -> bool {
        std::ptr::eq(self.0.as_ptr(), Arc::as_ptr(&follow.shared))
    }
}

/// Gives what's followed something from another thread and wakes its thread, without keeping it followed.
pub(in crate::client) struct Giver<H> {
    shared: Weak<Shared<H>>,
    wake: flume::WeakSender<()>,
}

/// Carried on to each new connection, without being kept followed by what gives it them.
pub(crate) trait Carried: Send {
    /// Returns false, doing nothing, once every handle on it has gone.
    fn carry_on(&self, connection: &Connection) -> bool;

    fn gone(&self) -> bool;
}

impl<H: Send + 'static> Carried for Giver<H> {
    fn carry_on(&self, connection: &Connection) -> bool {
        let (Some(shared), Some(wake)) = (self.shared.upgrade(), self.wake.upgrade()) else { return false };
        shared.reconnect_on(connection);
        let _ = wake.try_send(());
        true
    }

    fn gone(&self) -> bool {
        self.shared.strong_count() == 0
    }
}

impl<H> Giver<H> {
    /// Doesn't tell readers. Returns false, changing nothing, once every handle on it has gone.
    pub(in crate::client) fn give(&self, change: impl FnOnce(&mut H)) -> bool {
        let (Some(shared), Some(wake)) = (self.shared.upgrade(), self.wake.upgrade()) else { return false };
        change(&mut shared.held.lock());
        let _ = wake.try_send(());
        true
    }
}

impl<H: Send + 'static> Following<H> {
    /// Starts following on its own thread, on `connection`, or on the first given to [`Following::reconnect`] if
    /// there's none.
    pub(in crate::client) fn start<S: Source<Held = H>>(
        connection: Option<&Connection>,
        held: H,
        source: impl FnOnce() -> S + Send + 'static,
    ) -> Self {
        Following::unstarted(held).start(connection, source)
    }

    /// Makes a follow without starting its thread, so what its source needs can be given a handle on it first.
    pub(in crate::client) fn unstarted(held: H) -> Unstarted<H> {
        let (signal, changed) = flume::bounded(1);
        let (wake, woken) = flume::bounded(1);
        let shared = Arc::new(Shared {
            held: Mutex::new(held),
            reconnect: Mutex::new(None),
            connected: AtomicBool::new(false),
            errors: Mutex::new(Vec::new()),
            signal,
        });
        Unstarted { follow: Following { shared, changed, wake }, woken }
    }

    pub(in crate::client) fn read<T>(&self, read: impl FnOnce(&H) -> T) -> T {
        read(&self.shared.held.lock())
    }

    pub(in crate::client) fn update<T>(&self, update: impl FnOnce(&mut H) -> T) -> T {
        let result = update(&mut self.shared.held.lock());
        self.shared.changed();
        result
    }

    /// Changes what's held without telling readers, for a change only the reader making it cares about.
    pub(in crate::client) fn quietly<T>(&self, change: impl FnOnce(&mut H) -> T) -> T {
        change(&mut self.shared.held.lock())
    }

    pub(in crate::client) fn teller(&self) -> Teller {
        Teller(self.shared.signal.clone())
    }

    pub(in crate::client) fn reach(&self) -> Reach<H> {
        Reach(Arc::downgrade(&self.shared))
    }

    pub(in crate::client) fn giver(&self) -> Giver<H> {
        Giver { shared: Arc::downgrade(&self.shared), wake: self.wake.downgrade() }
    }

    pub(in crate::client) fn wake(&self) {
        let _ = self.wake.try_send(());
    }

    pub(in crate::client) fn reconnect(&self, connection: &Connection) {
        self.shared.reconnect_on(connection);
        self.wake();
    }

    pub(in crate::client) fn connected(&self) -> bool {
        self.shared.connected.load(Ordering::SeqCst)
    }

    pub(in crate::client) fn take_errors(&self) -> Vec<FollowError> {
        std::mem::take(&mut self.shared.errors.lock())
    }
}

pub(in crate::client) struct Unstarted<H> {
    follow: Following<H>,
    woken: flume::Receiver<()>,
}

impl<H: Send + 'static> Unstarted<H> {
    pub(in crate::client) fn wake_handle(&self) -> flume::WeakSender<()> {
        self.follow.wake.downgrade()
    }

    pub(in crate::client) fn reach(&self) -> Reach<H> {
        self.follow.reach()
    }

    #[cfg(test)]
    pub(in crate::client) fn changed(&self) -> &flume::Receiver<()> {
        &self.follow.changed
    }

    pub(in crate::client) fn start<S: Source<Held = H>>(
        self,
        connection: Option<&Connection>,
        source: impl FnOnce() -> S + Send + 'static,
    ) -> Following<H> {
        self.start_thread(connection, move |connection, shared, woken| {
            Follower { source: source(), connection, shared, woken, subscription: None, let_go: false }.run();
        })
    }

    pub(in crate::client) fn start_thread(
        self,
        connection: Option<&Connection>,
        run: impl FnOnce(Option<Connection>, Arc<Shared<H>>, flume::Receiver<()>) + Send + 'static,
    ) -> Following<H> {
        let Unstarted { follow, woken } = self;
        let (connection, shared) = (connection.cloned(), follow.shared.clone());
        let thread = move || run(connection, shared, woken);
        if let Err(e) = std::thread::Builder::new().name("follow hub".to_string()).spawn(thread) {
            follow.shared.failed(FollowError::Following(ClientError::Io(e)));
        }
        follow
    }
}

impl<H> Shared<H> {
    /// Sets the connection to resume on, under the lock [`Shared::caught_up_unless_newer`] decides under, so a resume
    /// on the connection before can't say it has caught up after this.
    fn reconnect_on(&self, connection: &Connection) {
        let mut next = self.reconnect.lock();
        *next = Some(connection.clone());
        self.connected.store(false, Ordering::SeqCst);
    }

    pub(in crate::client) fn changed(&self) {
        let _ = self.signal.try_send(());
    }

    pub(in crate::client) fn failed(&self, error: FollowError) {
        let (FollowError::Following(cause) | FollowError::Asked(cause)) = &error;
        if !matches!(cause, ClientError::Disconnected) {
            self.errors.lock().push(error);
        }
        self.changed();
    }

    /// Says it has caught up, unless a newer connection has been handed over since. Returns whether it said so.
    pub(in crate::client) fn caught_up_unless_newer(&self) -> bool {
        let next = self.reconnect.lock();
        if next.is_some() {
            return false;
        }
        self.connected.store(true, Ordering::SeqCst);
        drop(next);
        self.changed();
        true
    }
}
