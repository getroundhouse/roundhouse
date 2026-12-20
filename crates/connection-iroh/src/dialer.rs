//! Unified outgoing dialer shared by workers, local clients, and paired clients.
//!
//! Each `Dialer` owns one authoritative `State` (`Bound | NeedsBind | Closed`). Healthy dials snapshot `Bound(ep)`
//! under a brief non-async lock and connect in parallel; only cold replacement serializes under `replace_lock`,
//! adopting any newer usable generation, retiring and dropping stopped endpoints before fixed-port rebinds, and
//! respecting absorbing `Closed`.

use std::sync::Arc;
use std::time::Duration;

use iroh::address_lookup::AddressLookup;
use iroh::endpoint::{Builder, Connection};
use iroh::{EndpointAddr, EndpointId};
use parking_lot::Mutex;

use crate::endpoint::build_spec;
use crate::{DialError, DialOptions, Endpoint, EndpointSpec, TransportError};

/// `iroh::Endpoint::close` aborts slow socket actors asynchronously, so a fixed port can take a moment to release
/// after the previous endpoint drops.
const FIXED_PORT_BIND_WITHIN: Duration = Duration::from_secs(1);
const FIXED_PORT_RETRY_EVERY: Duration = Duration::from_millis(25);

type AddLookup = Box<dyn Fn(Builder) -> Builder + Send + Sync>;

enum State {
    Bound(Arc<Endpoint>),
    NeedsBind,
    Closed,
}

/// Result of a primary dial through [`Dialer`].
pub struct Dialed {
    pub connection: Connection,
    /// Single-use companion dialer pinned to the exact endpoint and peer of this primary dial.
    pub companion: Companion,
    /// True if this dial replaced a stopped local endpoint before connecting.
    pub rebound: bool,
}

/// Single-use companion dialer returned only from a successful primary dial, pinned to that primary's exact endpoint
/// and peer address. Consuming `self` prevents reusing a dead endpoint for arbitrary dials.
pub struct Companion {
    endpoint: Arc<Endpoint>,
    peer: EndpointAddr,
}

impl Companion {
    /// Opens one companion connection on the exact same endpoint and peer as the primary dial.
    pub async fn dial(self, alpn: &[u8], options: DialOptions) -> Result<Connection, DialError> {
        self.endpoint.connect(self.peer, &[alpn], options).await
    }
}

/// Single authoritative owner of an outgoing [`Endpoint`] with automatic recovery on terminal local stops.
pub struct Dialer {
    current: Mutex<State>,
    pub(crate) replace_lock: tokio::sync::Mutex<()>,
    spec: EndpointSpec,
    add_lookup: Option<AddLookup>,
    #[cfg(test)]
    pub(crate) fail_next_bind: std::sync::atomic::AtomicUsize,
}

impl Dialer {
    /// Binds immediately with `spec`.
    pub async fn bind(spec: EndpointSpec) -> Result<Self, TransportError> {
        let dialer = Self::new_lazy(spec);
        let fresh = Arc::new(dialer.bind_once().await?);
        *dialer.current.lock() = State::Bound(fresh);
        Ok(dialer)
    }

    /// Creates a dialer in `NeedsBind` state without performing async I/O yet (used when inserting into a shared map
    /// under a brief lock before calling [`Self::ensure_live`]).
    #[must_use]
    pub fn new_lazy(spec: EndpointSpec) -> Self {
        Self::lazy_with(spec, None)
    }

    /// Like [`Self::new_lazy`], attaching `lookup` whenever `attach_lookup` is true.
    #[must_use]
    pub fn new_lazy_with_lookup<L: AddressLookup + Clone + Send + Sync + 'static>(
        spec: EndpointSpec,
        attach_lookup: bool,
        lookup: L,
    ) -> Self {
        let add_lookup: Option<AddLookup> = attach_lookup
            .then(|| Box::new(move |builder: Builder| builder.address_lookup(lookup.clone())) as AddLookup);
        Self::lazy_with(spec, add_lookup)
    }

    fn lazy_with(spec: EndpointSpec, add_lookup: Option<AddLookup>) -> Self {
        Self {
            current: Mutex::new(State::NeedsBind),
            replace_lock: tokio::sync::Mutex::new(()),
            spec,
            add_lookup,
            #[cfg(test)]
            fail_next_bind: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    #[must_use]
    pub fn id(&self) -> EndpointId {
        self.spec.key.public()
    }

    /// Ensures a usable endpoint is currently bound, retiring any stopped endpoint and binding a replacement under the
    /// per-owner replacement lock. Fast-paths without taking the async lock when already bound and usable.
    pub async fn ensure_live(&self) -> Result<(), DialError> {
        match &*self.current.lock() {
            State::Bound(endpoint) if endpoint.is_usable() => return Ok(()),
            State::Closed => return Err(DialError::Closed),
            State::Bound(_) | State::NeedsBind => {}
        }
        Box::pin(self.replace()).await.map(|_| ())
    }

    /// Dials `addr` on `alpns`, bounding the whole attempt (including any replacement lock wait, retirement, rebind,
    /// and retry) by `options.within`.
    pub async fn dial(&self, addr: EndpointAddr, alpns: &[&[u8]], options: DialOptions) -> Result<Dialed, DialError> {
        let within = options.within;
        let inner = DialOptions { within: None, silent_within: options.silent_within };
        let attempt = self.dial_attempt(addr, alpns, inner);
        match within {
            Some(within) => tokio::time::timeout(within, attempt).await.unwrap_or(Err(DialError::TimedOut(within))),
            None => attempt.await,
        }
    }

    /// Atomically transitions into absorbing `Closed` and waits for the active endpoint to finish closing.
    pub async fn close(&self) {
        if let Some(mut done) = self.start_close() {
            let _ = done.changed().await;
        }
    }

    /// Atomically transitions into absorbing `Closed`, starts detached shutdown synchronously, and waits at most
    /// `within` for completion (detached shutdown continues even when `within` is zero or expires early).
    pub async fn close_within(&self, within: Duration) {
        if let Some(mut done) = self.start_close() {
            let _ = tokio::time::timeout(within, done.changed()).await;
        }
    }

    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn current_endpoint_for_test(&self) -> Option<Arc<Endpoint>> {
        match &*self.current.lock() {
            State::Bound(endpoint) => Some(endpoint.clone()),
            State::NeedsBind | State::Closed => None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn is_closed_for_test(&self) -> bool {
        match &*self.current.lock() {
            State::Bound(endpoint) => endpoint.is_closed(),
            State::NeedsBind | State::Closed => true,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub async fn simulate_driver_stop(&self) {
        if let Some(endpoint) = self.current_endpoint_for_test() {
            endpoint.simulate_driver_stop().await;
        }
    }

    fn start_close(&self) -> Option<tokio::sync::watch::Receiver<()>> {
        let old = std::mem::replace(&mut *self.current.lock(), State::Closed);
        match old {
            State::Bound(endpoint) => Some(endpoint.start_close()),
            State::NeedsBind | State::Closed => None,
        }
    }

    async fn dial_attempt(
        &self,
        addr: EndpointAddr,
        alpns: &[&[u8]],
        options: DialOptions,
    ) -> Result<Dialed, DialError> {
        let mut rebound = false;
        let endpoint = if let Some(endpoint) = self.snapshot()? {
            endpoint
        } else {
            let (fresh, replaced) = Box::pin(self.replace()).await?;
            rebound = replaced;
            fresh
        };
        match endpoint.connect(addr.clone(), alpns, options.clone()).await {
            Ok(connection) => Ok(Dialed { connection, companion: Companion { endpoint, peer: addr }, rebound }),
            Err(DialError::Stopped(_)) if !rebound => {
                // Drop our local `Arc` before waiting on `replace_lock` so fixed-port workers hold zero extra handles.
                drop(endpoint);
                let (replacement, replaced) = Box::pin(self.replace()).await?;
                let connection = replacement.connect(addr.clone(), alpns, options).await?;
                Ok(Dialed { connection, companion: Companion { endpoint: replacement, peer: addr }, rebound: replaced })
            }
            Err(error) => Err(error),
        }
    }

    fn snapshot(&self) -> Result<Option<Arc<Endpoint>>, DialError> {
        match &*self.current.lock() {
            State::Bound(endpoint) => Ok(Some(endpoint.clone())),
            State::NeedsBind => Ok(None),
            State::Closed => Err(DialError::Closed),
        }
    }

    /// Serializes replacement under `replace_lock`. Adopts any newer usable generation installed while we waited;
    /// otherwise keeps `Bound(old)` in `current` until retirement completes so a cancelled waiter cannot let the next
    /// attempt skip shutdown, then clears to `NeedsBind` and binds fresh. Returns `(endpoint, did_rebind)`.
    pub(crate) async fn replace(&self) -> Result<(Arc<Endpoint>, bool), DialError> {
        let lock = self.replace_lock.lock().await;
        let dead = match &*self.current.lock() {
            State::Closed => return Err(DialError::Closed),
            State::Bound(active) if active.is_usable() => return Ok((active.clone(), false)),
            State::Bound(dead) => Some(dead.clone()),
            State::NeedsBind => None,
        };
        if let Some(dead) = dead {
            dead.retire().await;
            drop(dead);
            let mut guard = self.current.lock();
            if matches!(*guard, State::Closed) {
                return Err(DialError::Closed);
            }
            *guard = State::NeedsBind;
        }
        let fresh = Arc::new(self.bind_for_rebind().await.map_err(DialError::Bind)?);
        let installed = {
            let mut guard = self.current.lock();
            if matches!(*guard, State::Closed) {
                false
            } else {
                *guard = State::Bound(fresh.clone());
                true
            }
        };
        drop(lock);
        if !installed {
            fresh.close().await;
            return Err(DialError::Closed);
        }
        Ok((fresh, true))
    }

    async fn bind_once(&self) -> Result<Endpoint, TransportError> {
        #[cfg(test)]
        if self
            .fail_next_bind
            .try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(TransportError::Bind("transient bind failure".into()));
        }
        let mut builder = build_spec(self.spec.clone())?;
        if let Some(add_lookup) = &self.add_lookup {
            builder = add_lookup(builder);
        }
        Endpoint::bind(builder).await
    }

    #[expect(clippy::disallowed_methods, reason = "pace retries while an aborted iroh socket releases a fixed port")]
    async fn bind_for_rebind(&self) -> Result<Endpoint, TransportError> {
        if !self.spec.sockets.is_fixed_port() {
            return self.bind_once().await;
        }
        let deadline = tokio::time::Instant::now() + FIXED_PORT_BIND_WITHIN;
        loop {
            match self.bind_once().await {
                Ok(endpoint) => return Ok(endpoint),
                Err(error) if tokio::time::Instant::now() >= deadline => return Err(error),
                Err(_) => tokio::time::sleep(FIXED_PORT_RETRY_EVERY).await,
            }
        }
    }
}
