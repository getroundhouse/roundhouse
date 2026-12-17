use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use rrpc_core::{Error, Link, Opening, OperationId, Pending, Request, Result, Task};
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use uuid::Uuid;

use crate::{Limits, Transport};

#[derive(Clone)]
pub struct Session {
    pub(crate) executor: Option<Handle>,
    pub(crate) connection: watch::Sender<Result<Arc<dyn Transport>>>,
    pub(crate) limits: Limits,
    pub(crate) calls: Arc<Semaphore>,
    pub(crate) watches: Arc<Semaphore>,
    pub(crate) lanes: Arc<Mutex<crate::order::Lanes>>,
}

impl Session {
    pub fn new(transport: impl Transport, limits: Limits) -> Self {
        Self::create(transport, limits, Handle::try_current().ok())
    }

    /// Supply the executor once when constructing a session outside its runtime.
    pub fn with_executor(transport: impl Transport, limits: Limits, executor: Handle) -> Self {
        Self::create(transport, limits, Some(executor))
    }

    fn create(transport: impl Transport, limits: Limits, executor: Option<Handle>) -> Self {
        Self {
            executor,
            connection: watch::channel(Ok(Arc::new(transport) as Arc<dyn Transport>)).0,
            limits,
            calls: Arc::new(Semaphore::new(limits.calls)),
            watches: Arc::new(Semaphore::new(limits.watches)),
            lanes: Arc::default(),
        }
    }

    pub(crate) fn reserve(&self) -> Result<OwnedSemaphorePermit> {
        self.calls.clone().try_acquire_owned().map_err(|_| Error::Overloaded)
    }

    /// Supply an authenticated, renegotiated link. Pending commands never follow it.
    /// Ordering is scoped to a connection. Serialize replacement with admission
    /// and reconcile pending operations before allowing dependent calls.
    pub fn replace(&self, transport: impl Transport) -> Result<()> {
        let current = self.connection.borrow().clone()?;
        if current.peer() != transport.peer() {
            return Err(Error::Unauthorized);
        }
        if current.protocol() != transport.protocol() {
            return Err(Error::Incompatible);
        }
        self.swap(Ok(Arc::new(transport)));
        Ok(())
    }

    /// End recovery as well as transport I/O. A watch may already be waiting for a replacement.
    pub(crate) fn end(&self, reason: Error) {
        self.swap(Err(reason));
    }

    fn swap(&self, mut next: Result<Arc<dyn Transport>>) {
        let mut lanes = self.lanes.lock();
        if self.connection.borrow().is_err() {
            return;
        }
        let detached = std::mem::take(&mut *lanes);
        // Swap under the admission lock, then unlock before watch wakes its readers.
        self.connection.send_modify(|connection| {
            std::mem::swap(connection, &mut next);
            drop(lanes);
        });
        detached.disconnect();
    }
}

impl Link for Session {
    fn identity(&self, key: Option<Vec<u8>>) -> Result<OperationId> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|_| Error::Internal)?;
        OperationId::new(
            key.unwrap_or_else(|| Uuid::new_v4().as_bytes().to_vec()),
            u64::try_from(now.as_millis()).map_err(|_| Error::Internal)?,
        )
    }

    fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>> {
        self.submit(request)
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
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
