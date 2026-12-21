use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use rrpc_core::{Error, Link, Opening, Pending, Request, Result, Task};
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::{Limits, Transport};

#[derive(Clone)]
pub struct Session {
    pub(crate) executor: Option<Handle>,
    pub(crate) connection: watch::Sender<Result<Arc<dyn Transport>>>,
    pub(crate) limits: Limits,
    pub(crate) calls: Arc<Semaphore>,
    pub(crate) watches: Arc<Semaphore>,
    pub(crate) lanes: Arc<Mutex<crate::order::Lanes>>,
    commands: Arc<Mutex<HashMap<&'static str, Commands>>>,
}

// Each command holds a receiver until its attempt ends. Grouping by method lets callers drain
// everything or skip specific methods. Only the current batch admits new commands. Earlier
// batches stay visible to overlapping drains until their last receiver drops.
#[derive(Default)]
struct Commands {
    current: watch::Sender<()>,
    earlier: Vec<watch::Sender<()>>,
}

impl Commands {
    fn admit(&mut self) -> CommandTicket {
        self.current.subscribe()
    }

    fn take(&mut self) -> Vec<watch::Sender<()>> {
        self.earlier.retain(|batch| !batch.is_closed());
        if !self.current.is_closed() {
            let batch = std::mem::take(&mut self.current);
            self.earlier.push(batch);
        }
        self.earlier.clone()
    }

    fn is_idle(&self) -> bool {
        self.current.is_closed() && self.earlier.is_empty()
    }
}

pub(crate) type CommandTicket = watch::Receiver<()>;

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
            commands: Arc::default(),
        }
    }

    pub(crate) fn admit_command(&self, method: &'static str) -> CommandTicket {
        self.commands.lock().entry(method).or_default().admit()
    }

    /// Wait for the outgoing commands already admitted when this method is called.
    /// Any terminal outcome counts. Dropping the wait leaves commands running.
    pub fn drain_commands(&self) -> impl Future<Output = ()> + Send + 'static {
        self.drain_commands_except(&[])
    }

    /// Wait for already-admitted outgoing commands whose qualified method name is not in `excluded`.
    /// Any terminal outcome counts. Dropping the wait leaves commands running.
    pub fn drain_commands_except(&self, excluded: &[&str]) -> impl Future<Output = ()> + Send + 'static {
        let batches = {
            let mut commands = self.commands.lock();
            let mut batches = Vec::new();
            commands.retain(|name, group| {
                if excluded.contains(name) {
                    group.earlier.retain(|batch| !batch.is_closed());
                } else {
                    batches.extend(group.take());
                }
                !group.is_idle()
            });
            batches
        };
        async move {
            for batch in batches {
                batch.closed().await;
            }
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
