use std::sync::Arc;

use parking_lot::Mutex;
use rrpc_core::{Error, Kind, Opening, Pending, Request, Result};
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::frame::{Frame, Start};
use crate::limits::within;
use crate::{Channel, Limits, Pipe, Transport};

pub(crate) struct Budget {
    open: Instant,
    pub(crate) read: Instant,
}

impl Budget {
    pub(crate) fn new(request: &Request) -> Result<Self> {
        let now = Instant::now();
        let duration = request.method.timeout.unwrap_or(request.spec.read_timeout);
        let mut read = now.checked_add(duration).ok_or(Error::Malformed)?;
        if let Some(deadline) = request.deadline {
            read = read.min(deadline.into());
        }
        let open = if matches!(request.method.kind, Kind::Command | Kind::Query) {
            read
        } else {
            read.min(now + request.spec.open_timeout)
        };
        Ok(Self { open, read })
    }
}

impl Channel {
    pub(crate) fn submit(&self, mut request: Request) -> Result<Pending<Vec<u8>>> {
        if !matches!(request.method.kind, Kind::Query | Kind::Command) || request.watching {
            return Err(Error::Unsupported);
        }
        let executor =
            self.executor.clone().or_else(|| tokio::runtime::Handle::try_current().ok()).ok_or(Error::Unavailable)?;
        let _entered = executor.enter();
        let budget = Budget::new(&request)?;
        let deadline = budget.read;
        if deadline <= Instant::now() {
            return Err(Error::Timeout);
        }
        if request.input.len() > self.limits.frame_bytes {
            return Err(Error::TooLarge);
        }
        let (tx, rx) = oneshot::channel();
        let cancel = if let Some(key) = request.order.take() {
            self.ordered(&executor, key, &request, deadline, tx)?;
            None
        } else {
            let transport = self.connection.borrow().clone()?.ok_or(Error::Disconnected)?.transport;
            let permit = self.reserve()?;
            let limits = self.limits;
            if request.method.kind == Kind::Query {
                let permit = Arc::new(Mutex::new(Some(permit)));
                let task_permit = permit.clone();
                let handle = executor.spawn(async move {
                    let result = unary(transport, &mut request, &budget, limits).await;
                    drop(task_permit.lock().take());
                    let _ = tx.send(result);
                });
                Some(CancelOnDrop { task: handle.abort_handle(), permit })
            } else {
                let ticket = self.admit_command(request.method.name);
                executor.spawn(async move {
                    let result = unary(transport, &mut request, &budget, limits).await;
                    drop(permit);
                    drop(ticket);
                    let _ = tx.send(result);
                });
                None
            }
        };
        let result = Box::pin(async move {
            let _cancel = cancel;
            rx.await.map_err(|_| Error::Disconnected)?
        });
        Ok(Pending::new(deadline.into_std(), result))
    }

    pub(crate) async fn start(&self, mut request: Request) -> Result<Opening> {
        if matches!(request.method.kind, Kind::Query | Kind::Command) {
            return self.submit(request)?.await.map(Opening::Reply);
        }
        let transport = self.connection.borrow().clone()?.ok_or(Error::Disconnected)?.transport;
        let budget = Budget::new(&request)?;
        let _permit = self.reserve()?;
        let (opening, _) = attempt(transport, &mut request, &budget, self.limits).await?;
        Ok(opening)
    }
}

// Aborting a task can take another poll on another thread. The caller can reuse the slot
// immediately, even when the task hasn't started. A completed task releases it before replying.
struct CancelOnDrop {
    task: AbortHandle,
    permit: Arc<Mutex<Option<OwnedSemaphorePermit>>>,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.task.abort();
        drop(self.permit.lock().take());
    }
}

async fn unary(
    transport: Arc<dyn Transport>,
    request: &mut Request,
    budget: &Budget,
    limits: Limits,
) -> Result<Vec<u8>> {
    let (Opening::Reply(bytes), _) = attempt(transport, request, budget, limits).await? else {
        return Err(Error::Malformed);
    };
    Ok(bytes)
}

pub(crate) async fn attempt(
    transport: Arc<dyn Transport>,
    r: &mut Request,
    b: &Budget,
    limits: Limits,
) -> Result<(Opening, Pipe)> {
    let limit = limits.frame_bytes;
    let (mut pipe, mut frame) = within(b.open, async {
        let mut pipe = transport.open().await?;
        let start = Start::new(r, b.read.saturating_duration_since(Instant::now()));
        pipe.write(start, limit).await?;
        let frame = pipe.read(limit).await?;
        Ok((pipe, frame))
    })
    .await?;
    if matches!(frame, Frame::Registered) {
        if matches!(r.method.kind, Kind::Command | Kind::Query) {
            return Err(Error::Malformed);
        }
        frame = within(b.read, pipe.read(limit)).await?;
        if !matches!(frame, Frame::Accepted { .. } | Frame::Failed(_)) {
            return Err(Error::Malformed);
        }
    }
    let opening = match frame {
        Frame::Failed(e) => return Err(e),
        Frame::Reply(bytes) => Opening::Reply(bytes),
        Frame::Refused(bytes) => Opening::Refused(bytes),
        Frame::Accepted { through, size } => {
            if r.minimum.is_some_and(|n| through < n) {
                return Err(Error::Lagged);
            }
            // Even a partial baseline sets a floor for the rest of this history.
            if !matches!(r.method.kind, Kind::Events(_)) {
                r.minimum = Some(through);
            }
            let size = usize::try_from(size).map_err(|_| Error::TooLarge)?;
            if size > limits.snapshot_bytes {
                return Err(Error::TooLarge);
            }
            let initial = within(b.read, pages(&mut pipe, size, limits)).await?;
            // A processing watch resumes at the validated cursor, even when the publisher is ahead.
            let (initial, through) = if r.processing.is_some() {
                within(b.read, crate::processing::initial(r, &mut pipe, limits, &initial, through)).await?
            } else {
                (initial, through)
            };
            r.minimum = Some(through);
            Opening::Accepted { initial, through, next: None }
        }
        Frame::Registered | Frame::Page(_) | Frame::Value(_, _) | Frame::Progress(_) => return Err(Error::Malformed),
    };
    Ok((opening, pipe))
}

async fn pages(pipe: &mut Pipe, size: usize, limits: Limits) -> Result<Vec<u8>> {
    let mut initial = Vec::with_capacity(size);
    while initial.len() < size {
        match pipe.read(limits.frame_bytes).await? {
            Frame::Page(chunk) if !chunk.is_empty() && chunk.len() <= size - initial.len() => initial.extend(chunk),
            Frame::Failed(e) => return Err(e),
            Frame::Page(_)
            | Frame::Registered
            | Frame::Reply(_)
            | Frame::Refused(_)
            | Frame::Accepted { .. }
            | Frame::Value(_, _)
            | Frame::Progress(_) => return Err(Error::Malformed),
        }
    }
    Ok(initial)
}
