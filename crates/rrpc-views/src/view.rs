use std::sync::{Arc, Weak};
use std::time::Instant;

use flume::{Receiver, Sender};
use parking_lot::{Condvar, Mutex};
use rrpc::{Error, Generation, Result};

/// A single observation. Only a fresh value can establish local visibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published<S> {
    pub value: Arc<S>,
    pub through: u64,
    pub fresh: bool,
}

/// Clones observe one publication independently. Dropping the last one stops the driver.
pub struct View<S> {
    shared: Arc<Shared<S>>,
    changed: Receiver<()>,
}

struct Shared<S> {
    state: Mutex<State<S>>,
    ready: Condvar,
}

struct State<S> {
    value: Option<(Arc<S>, u64)>,
    source: Option<Arc<dyn Generation>>,
    error: Option<Error>,
    scope: u64,
    driver: u64,
    stop: Option<Sender<()>>,
    observers: Vec<Sender<()>>,
}

impl<S> View<S> {
    /// A host can install readers before it has an authenticated connection.
    pub fn new() -> Self {
        Self::initial(None)
    }

    pub(crate) fn initial(error: Option<Error>) -> Self {
        let state = State { value: None, source: None, error, scope: 0, driver: 0, stop: None, observers: vec![] };
        Self::observe(Arc::new(Shared { state: Mutex::new(state), ready: Condvar::new() }))
    }

    fn observe(shared: Arc<Shared<S>>) -> Self {
        let (signal, changed) = flume::bounded(1);
        shared.state.lock().observers().push(signal);
        Self { shared, changed }
    }

    /// Coalesced notification. Read current after subscribing and after each wake.
    pub fn changed(&self) -> &Receiver<()> {
        &self.changed
    }

    /// None before the first publication. A failed change leaves the last complete
    /// value available for display until the host invalidates the scope.
    pub fn current(&self) -> Result<Option<Published<S>>> {
        let state = self.shared.state.lock();
        let Some((value, through)) = &state.value else {
            return state.error.map_or(Ok(None), Err);
        };
        Ok(Some(Published { value: value.clone(), through: *through, fresh: state.fresh() }))
    }

    /// Consumers that require a live value need to know when recovery has stopped.
    pub fn fresh(&self) -> Result<Option<Arc<S>>> {
        let state = self.shared.state.lock();
        if let Some(error) = state.error {
            return Err(error);
        }
        Ok(state.value.as_ref().filter(|_| state.fresh()).map(|(value, _)| value.clone()))
    }

    pub fn following(&self) -> bool {
        let state = self.shared.state.lock();
        state.stop.is_some() && state.error.is_none()
    }

    /// Block a consumer thread until local application. Timing out here says nothing
    /// about the outcome of the write that supplied the revision.
    pub fn wait_through(&self, revision: u64, deadline: Instant) -> Result<Arc<S>> {
        let mut state = self.shared.state.lock();
        let scope = state.scope;
        loop {
            if let Some(error) = state.error {
                return Err(error);
            }
            if state.scope != scope {
                return Err(Error::Unauthorized);
            }
            if let Some((value, through)) = &state.value
                && *through >= revision
                && state.fresh()
            {
                return Ok(value.clone());
            }
            if self.shared.ready.wait_until(&mut state, deadline).timed_out() {
                return Err(Error::Timeout);
            }
        }
    }

    /// Retain a stale picture while the same authorized scope reconnects.
    pub fn disconnect(&self) {
        self.replace(None, None);
    }

    /// Call before switching authenticated peers, callers or access scopes.
    pub fn invalidate(&self, error: Error) {
        self.replace(None, Some(error));
    }

    pub(crate) fn begin(&self) -> (Publisher<S>, Receiver<()>) {
        let (stop, stopped) = flume::bounded(0);
        let driver = self.replace(Some(stop), None);
        (Publisher { shared: Arc::downgrade(&self.shared), driver, error: Error::Disconnected }, stopped)
    }

    fn replace(&self, stop: Option<Sender<()>>, error: Option<Error>) -> u64 {
        let mut state = self.shared.state.lock();
        state.driver += 1;
        let driver = state.driver;
        state.source = None;
        state.error = error;
        if error.is_some() {
            state.forget();
        }
        let previous = std::mem::replace(&mut state.stop, stop);
        drop(state);
        drop(previous);
        self.shared.notify();
        driver
    }
}

impl<S> Default for View<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> Clone for View<S> {
    fn clone(&self) -> Self {
        Self::observe(self.shared.clone())
    }
}

impl<S> State<S> {
    fn observers(&mut self) -> &mut Vec<Sender<()>> {
        self.observers.retain(|tx| !tx.is_disconnected());
        &mut self.observers
    }

    fn fresh(&self) -> bool {
        self.source.as_ref().is_some_and(|source| source.current())
    }

    fn forget(&mut self) {
        self.scope += 1;
        self.value = None;
    }
}

impl<S> Shared<S> {
    fn notify(&self) {
        self.ready.notify_all();
        // Waking an observer can run its executor and read the view immediately.
        let observers = self.state.lock().observers().clone();
        for tx in observers {
            let _ = tx.try_send(());
        }
    }
}

pub(crate) struct Publisher<S> {
    shared: Weak<Shared<S>>,
    driver: u64,
    error: Error,
}

impl<S> Publisher<S> {
    pub(crate) fn fail(&mut self, error: Error) {
        self.error = error;
    }

    fn update(&self, change: impl FnOnce(&mut State<S>)) {
        let Some(shared) = self.shared.upgrade() else { return };
        let mut state = shared.state.lock();
        if self.driver == state.driver {
            change(&mut state);
            drop(state);
            shared.notify();
        }
    }

    pub(crate) fn publish(&self, value: Arc<S>, through: u64, source: &Arc<dyn Generation>) {
        self.update(|state| {
            if source.current() {
                state.value = Some((value, through));
                state.source = Some(source.clone());
            }
        });
    }

    pub(crate) fn stale(&self) {
        self.update(|state| state.source = None);
    }
}

impl<S> Drop for Publisher<S> {
    fn drop(&mut self) {
        self.update(|state| {
            state.source = None;
            state.error = Some(self.error);
            if matches!(self.error, Error::Unauthorized | Error::Unavailable | Error::Unsupported | Error::Incompatible)
            {
                state.forget();
            }
        });
    }
}
