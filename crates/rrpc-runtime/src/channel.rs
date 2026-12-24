use std::sync::Arc;

use parking_lot::Mutex;
#[cfg(feature = "testing")]
use rrpc_core::Client;
use rrpc_core::{Error, Kind, Link, Opening, Pending, Request, Result, Spec, Task};
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::drain::{CommandTicket, Outgoing};
use crate::{Limits, Transport};

#[derive(Clone)]
pub(crate) struct Wire {
    pub(crate) executor: Option<Handle>,
    pub(crate) limits: Limits,
    pub(crate) transport: Arc<dyn Transport>,
    pub(crate) calls: Arc<Semaphore>,
    pub(crate) watches: Arc<Semaphore>,
}

/// A pinned outgoing transport for hosts that provide their own framing adapter.
#[derive(Clone)]
pub struct Channel {
    pub(crate) negotiated: Option<(rrpc_core::Wire, rrpc_core::Side)>,
    #[cfg(feature = "testing")]
    adapter: Option<Client>,
    pub(crate) executor: Option<Handle>,
    pub(crate) connection: watch::Sender<Result<Option<Wire>>>,

    pub(crate) limits: Limits,
    pub(crate) calls: Arc<Semaphore>,
    #[cfg(test)]
    pub(crate) watches: Arc<Semaphore>,
    pub(crate) lanes: Arc<Mutex<crate::order::Lanes>>,
    commands: Arc<Mutex<Outgoing>>,
}

impl Channel {
    pub fn new(transport: impl Transport, limits: Limits) -> Self {
        Self::create(transport, limits, Handle::try_current().ok())
    }

    /// Supply the executor once when constructing a session outside its runtime.
    pub fn with_executor(transport: impl Transport, limits: Limits, executor: Handle) -> Self {
        Self::create(transport, limits, Some(executor))
    }

    fn create(transport: impl Transport, limits: Limits, executor: Option<Handle>) -> Self {
        Self::init(Some(Arc::new(transport)), limits, executor)
    }

    fn init(transport: Option<Arc<dyn Transport>>, limits: Limits, executor: Option<Handle>) -> Self {
        let calls = Arc::new(Semaphore::new(limits.calls));
        let watches = Arc::new(Semaphore::new(limits.watches));
        let wire = transport.map(|transport| Wire {
            transport,
            executor: executor.clone(),
            limits,
            calls: calls.clone(),
            watches: watches.clone(),
        });
        Self {
            negotiated: None,
            #[cfg(feature = "testing")]
            adapter: None,
            executor,
            connection: watch::channel(Ok(wire)).0,
            limits,
            calls,
            #[cfg(test)]
            watches,
            lanes: Arc::default(),
            commands: Arc::default(),
        }
    }

    pub(crate) fn admit_command(&self, method: &'static str) -> CommandTicket {
        self.commands.lock().admit(method)
    }

    /// Wait for the outgoing commands already admitted when this method is called.
    /// Any terminal outcome counts. Dropping the wait leaves commands running.
    pub fn drain_commands(&self) -> impl Future<Output = ()> + Send + 'static {
        self.drain_commands_except(&[])
    }

    /// Wait for already-admitted outgoing commands whose qualified method name is not in `excluded`.
    /// Any terminal outcome counts. Dropping the wait leaves commands running.
    pub fn drain_commands_except(&self, excluded: &[&str]) -> impl Future<Output = ()> + Send + 'static {
        self.commands.lock().snapshot(excluded)
    }

    pub(crate) fn reserve(&self) -> Result<OwnedSemaphorePermit> {
        self.calls.clone().try_acquire_owned().map_err(|_| Error::Overloaded)
    }

    #[cfg(feature = "testing")]
    pub fn is_adapter(&self) -> bool {
        self.adapter.is_some()
    }

    #[doc(hidden)]
    pub fn end(&self, reason: Error) {
        let mut lanes = self.lanes.lock();
        if self.connection.borrow().is_err() {
            return;
        }
        let detached = std::mem::take(&mut *lanes);
        // Swap under the admission lock, then unlock before watch wakes its readers.
        self.connection.send_modify(|connection| {
            *connection = Err(reason);
            drop(lanes);
        });
        detached.disconnect();
    }
}

// In-memory hosts can supply their own generated service adapter.
#[cfg(feature = "testing")]
impl From<Client> for Channel {
    fn from(client: Client) -> Self {
        Self { adapter: Some(client), ..Self::init(None, Limits::default(), None) }
    }
}

impl Channel {
    pub(crate) fn checked(&self, spec: &Spec) -> Result<Option<Wire>> {
        if let Some((profile, side)) = self.negotiated {
            if spec.profile != Some(profile) {
                return Err(Error::Incompatible);
            }
            if spec.caller.is_some_and(|caller| caller != side) {
                return Err(Error::Unauthorized);
            }
        }
        let wire = self.connection.borrow().clone()?;
        if let Some(wire) = &wire {
            let protocol = wire.transport.protocol();
            if let (None, Some(id)) = (self.negotiated, protocol) {
                if !spec.profile.is_some_and(|wire| wire.matches_protocol(id)) {
                    return Err(Error::Incompatible);
                }
                // A direction-specific protocol needs the side proved by a duplex handshake.
                if spec.caller.is_some() {
                    return Err(Error::Unauthorized);
                }
            }
        }
        Ok(wire)
    }

    pub(crate) fn enqueue_checked(&self, request: Request) -> Result<Pending<Vec<u8>>> {
        #[cfg(feature = "testing")]
        if let Some(client) = &self.adapter {
            client.spec().method(request.method.name)?;
            return client.enqueue(request);
        }
        self.submit(request)
    }

    pub(crate) fn exchange_checked(&self, request: Request) -> Task<'_, Opening> {
        #[cfg(feature = "testing")]
        if let Some(client) = &self.adapter {
            return client.exchange(request);
        }
        // Timers and watch readers belong to the session even when a view polls on another
        // executor. Leave the caller's context intact between polls and on cancellation.
        Box::pin(async move {
            let mut opening = std::pin::pin!(self.start(request));
            std::future::poll_fn(|cx| {
                let _entered = self.executor.as_ref().map(Handle::enter);
                opening.as_mut().poll(cx)
            })
            .await
        })
    }
}

// A host can pin startup and other connection-local operations to this wire.
#[doc(hidden)]
impl Link for Channel {
    fn connection_generation(&self) -> Option<u64> {
        self.connection.borrow().is_ok().then_some(0)
    }

    fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>> {
        let source = (request.method.kind == Kind::Query).then(|| self.connection.subscribe());
        self.checked(&request.spec)?;
        let pending = self.enqueue_checked(request)?;
        Ok(match source {
            Some(source) => pending.map(move |result| crate::session::answer(&source, result)),
            None => pending,
        })
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        Box::pin(async move {
            let source = self.connection.subscribe();
            let wire = self.checked(&request.spec)?;
            if request.watching && wire.is_some() {
                return crate::recovery::watch(source, request).await;
            }
            crate::session::answer(&source, self.exchange_checked(request).await)
        })
    }
}
