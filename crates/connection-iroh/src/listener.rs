//! Listening endpoint that recovers proactively when its local iroh driver stops.
//!
//! One `accept_lock` serializes `accept`/rebind while `close` and `live_endpoint_within` stay lock-free against it.
//! `ListenerState` has only `Bound`, `NeedsBind`, and absorbing `Closed`: cancelling `accept` during retirement keeps
//! the stopped `Bound` endpoint in place until shutdown completes, while cancelling during binding leaves `NeedsBind`
//! so the next `accept` resumes recovery cleanly.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use iroh::endpoint::{EndpointHooks, Incoming};
use tokio::sync::{Mutex, watch};

use crate::endpoint::{AcceptOutcome, build_spec};
use crate::{Endpoint, EndpointSpec, TransportError};

const FIRST_REBIND_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_REBIND_PAUSE: Duration = Duration::from_secs(1);

/// Scoped capability passed only to [`BindEndpoint::bind`] inside [`RecoveringListener`] so listeners cannot be bound
/// outside a recovery owner.
pub struct EndpointBinder(());

impl EndpointBinder {
    pub async fn bind(&self, spec: EndpointSpec) -> Result<Endpoint, TransportError> {
        Endpoint::bind(build_spec(spec)?).await
    }

    pub async fn bind_with_hooks(
        &self,
        spec: EndpointSpec,
        hooks: impl EndpointHooks + 'static,
    ) -> Result<Endpoint, TransportError> {
        Endpoint::bind(build_spec(spec)?.hooks(hooks)).await
    }
}

/// Binds a fresh [`Endpoint`] using the scoped [`EndpointBinder`] supplied by [`RecoveringListener`].
pub trait BindEndpoint: Send + Sync {
    type Error: Send;

    fn bind(&self, binder: &EndpointBinder) -> impl Future<Output = Result<Endpoint, Self::Error>> + Send;
}

/// Runs right before a rebound listener becomes live (e.g., rewriting an address file or restarting LAN discovery).
/// Keep this fast so accepting resumes promptly.
pub trait OnListenerRebound: Send + Sync {
    fn on_rebound(&self, endpoint: &Endpoint) -> impl Future<Output = ()> + Send;
}

/// Result of a bounded lookup for a listener's active endpoint.
pub enum LiveEndpoint {
    Ready(Arc<Endpoint>),
    /// The listener is still rebinding past the caller's time bound.
    Unavailable,
    /// [`RecoveringListener::close`] was called intentionally.
    Closed,
}

#[derive(Clone)]
enum ListenerState {
    Bound(Arc<Endpoint>),
    NeedsBind,
    Closed,
}

/// Owns a listening `iroh::Endpoint` and rebinds it proactively whenever `accept` observes a terminal local stop.
/// `accept` returns `None` only after [`Self::close`].
pub struct RecoveringListener<B, H> {
    accept_lock: Mutex<()>,
    state: watch::Sender<ListenerState>,
    binder: B,
    on_rebound: H,
}

impl<B: BindEndpoint, H: OnListenerRebound> RecoveringListener<B, H> {
    pub async fn bind(binder: B, on_rebound: H) -> Result<Self, B::Error> {
        let endpoint = binder.bind(&EndpointBinder(())).await?;
        let (state, _) = watch::channel(ListenerState::Bound(Arc::new(endpoint)));
        Ok(Self { accept_lock: Mutex::new(()), state, binder, on_rebound })
    }

    pub fn binder(&self) -> &B {
        &self.binder
    }

    pub fn hooks(&self) -> &H {
        &self.on_rebound
    }

    /// Waits up to `within` for a live read-only handle to the active endpoint. Never hangs through prolonged rebinds
    /// and never returns a stale endpoint once closed or stopped.
    pub async fn live_endpoint_within(&self, within: Duration) -> LiveEndpoint {
        let mut rx = self.state.subscribe();
        let ready = rx.wait_for(|state| match state {
            ListenerState::Bound(endpoint) => endpoint.is_usable(),
            ListenerState::Closed => true,
            ListenerState::NeedsBind => false,
        });
        match tokio::time::timeout(within, ready).await {
            Ok(Ok(guard)) => match &*guard {
                ListenerState::Bound(endpoint) => LiveEndpoint::Ready(endpoint.clone()),
                ListenerState::Closed => LiveEndpoint::Closed,
                ListenerState::NeedsBind => LiveEndpoint::Unavailable,
            },
            Ok(Err(_)) => LiveEndpoint::Closed,
            Err(_) => LiveEndpoint::Unavailable,
        }
    }

    /// Returns a read-only handle to the currently bound endpoint without waiting, or `None` while binding or closed.
    /// The returned handle may still be retiring; use [`Self::live_endpoint_within`] when you need a usable endpoint.
    #[must_use]
    pub fn current_endpoint(&self) -> Option<Arc<Endpoint>> {
        match &*self.state.borrow() {
            ListenerState::Bound(endpoint) => Some(endpoint.clone()),
            ListenerState::NeedsBind | ListenerState::Closed => None,
        }
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        matches!(*self.state.borrow(), ListenerState::Closed)
    }

    /// Accepts the next incoming connection, rebinding proactively if the local endpoint stops unexpectedly. Returns
    /// `None` only once [`Self::close`] has been called.
    pub async fn accept(&self) -> Option<Incoming> {
        let accept = self.accept_lock.lock().await;
        let mut rx = self.state.subscribe();
        let incoming = loop {
            let state = self.state.borrow().clone();
            let current = match state {
                ListenerState::Closed => break None,
                ListenerState::Bound(endpoint) if endpoint.is_usable() => endpoint,
                ListenerState::Bound(dead) => {
                    if !self.retire_bound(dead, &mut rx).await {
                        break None;
                    }
                    continue;
                }
                ListenerState::NeedsBind => match Box::pin(self.rebind(&mut rx)).await {
                    Some(fresh) => fresh,
                    None => break None,
                },
            };
            match current.accept().await {
                AcceptOutcome::Incoming(incoming) => break Some(*incoming),
                AcceptOutcome::Closed => break None,
                AcceptOutcome::EndpointStopped => {
                    if !self.retire_bound(current, &mut rx).await {
                        break None;
                    }
                }
            }
        };
        drop(accept);
        incoming
    }

    /// Retires a stopped endpoint while keeping `Bound(dead)` in `state` so a cancelled `accept` cannot let the next
    /// `accept` skip waiting for shutdown. Moves `Bound -> NeedsBind` (never overwriting `Closed`) once retired.
    async fn retire_bound(&self, dead: Arc<Endpoint>, rx: &mut watch::Receiver<ListenerState>) -> bool {
        tokio::select! {
            biased;
            () = wait_closed(rx) => return false,
            () = dead.retire() => {}
        }
        drop(dead);
        let mut closed = false;
        self.state.send_if_modified(|current| match current {
            ListenerState::Closed => {
                closed = true;
                false
            }
            ListenerState::Bound(_) => {
                *current = ListenerState::NeedsBind;
                true
            }
            ListenerState::NeedsBind => false,
        });
        !closed
    }

    #[expect(clippy::disallowed_methods, reason = "bounded exponential backoff between failed rebinds")]
    async fn rebind(&self, rx: &mut watch::Receiver<ListenerState>) -> Option<Arc<Endpoint>> {
        let mut pause = FIRST_REBIND_PAUSE;
        let binder = EndpointBinder(());
        loop {
            let bound = tokio::select! {
                biased;
                () = wait_closed(rx) => return None,
                result = self.binder.bind(&binder) => result,
            };
            if let Ok(fresh) = bound {
                let fresh = Arc::new(fresh);
                if self.is_closed() {
                    fresh.close().await;
                    return None;
                }
                self.on_rebound.on_rebound(&fresh).await;
                let installed = self.state.send_if_modified(|current| {
                    if matches!(current, ListenerState::NeedsBind) {
                        *current = ListenerState::Bound(fresh.clone());
                        true
                    } else {
                        false
                    }
                });
                if !installed {
                    fresh.close().await;
                    return None;
                }
                return Some(fresh);
            }
            tokio::select! {
                biased;
                () = wait_closed(rx) => return None,
                () = tokio::time::sleep(pause) => {}
            }
            pause = (pause * 2).min(LONGEST_REBIND_PAUSE);
        }
    }

    /// Closes the listener intentionally. Atomically transitions into the absorbing `Closed` state, interrupting any
    /// in-flight recovery or backoff and closing the active endpoint.
    pub async fn close(&self) {
        let mut old = None;
        self.state.send_if_modified(|current| {
            if matches!(current, ListenerState::Closed) {
                return false;
            }
            if let ListenerState::Bound(endpoint) = std::mem::replace(current, ListenerState::Closed) {
                old = Some(endpoint);
            }
            true
        });
        if let Some(endpoint) = old {
            endpoint.close().await;
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub async fn simulate_driver_stop(&self) {
        if let Some(endpoint) = self.current_endpoint() {
            endpoint.simulate_driver_stop().await;
        }
    }
}

async fn wait_closed(rx: &mut watch::Receiver<ListenerState>) {
    let _ = rx.wait_for(|state| matches!(state, ListenerState::Closed)).await;
}
