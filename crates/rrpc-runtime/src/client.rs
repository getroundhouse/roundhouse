use std::sync::Arc;

use parking_lot::Mutex;
use rrpc_core::{Delivery, Error, Generation, Incoming, Kind, Opening, Pending, Request, Result, Task};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot, watch};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::frame::{Frame, Start};
use crate::limits::within;
use crate::{Limits, Pipe, Session, Transport};

pub(crate) type Connection = watch::Receiver<Result<Arc<dyn Transport>>>;

struct Budget {
    open: Instant,
    read: Instant,
}

impl Budget {
    fn new(request: &Request) -> Result<Self> {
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

impl Session {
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
            let permit = self.reserve()?;
            let transport = self.connection.borrow().clone()?;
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
        let budget = Budget::new(&request)?;
        let _permit = self.reserve()?;
        let mut connection = self.connection.subscribe();
        let watch = if request.watching {
            Some(self.watches.clone().try_acquire_owned().map_err(|_| Error::Overloaded)?)
        } else {
            None
        };
        let (mut opening, pipe) = open(&mut connection, &mut request, &budget, self.limits).await?;
        if let (Some(slot), Opening::Accepted { next, .. }) = (watch, &mut opening) {
            request.deadline = None;
            *next = Some(if request.processing.is_some() {
                crate::processing::follow(self.clone(), connection, request, pipe, slot)
            } else {
                Box::new(Reader::start(self.clone(), connection, request, pipe, slot))
            });
        }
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

async fn open(conn: &mut Connection, r: &mut Request, budget: &Budget, limits: Limits) -> Result<(Opening, Pipe)> {
    loop {
        let transport = conn.borrow_and_update().clone()?;
        let result = tokio::select! {
            biased;
            changed = conn.changed(), if r.watching => {
                changed.map_err(|_| Error::Disconnected)?;
                continue;
            }
            result = attempt(transport, r, budget, limits) => result,
        };
        match result {
            Err(Error::Disconnected) if r.watching => {
                within(budget.read, async { conn.changed().await.map_err(|_| Error::Disconnected) }).await?;
            }
            other => return other,
        }
    }
}

async fn attempt(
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
            // Carry even a partially received baseline's lower bound into the next registration.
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

struct Baseline {
    connection: Connection,
    recovery: watch::Receiver<()>,
}

impl Generation for Baseline {
    fn current(&self) -> bool {
        matches!(self.connection.has_changed(), Ok(false)) && matches!(self.recovery.has_changed(), Ok(false))
    }

    fn ended(&self) -> Task<'_, ()> {
        Box::pin(async {
            let mut connection = self.connection.clone();
            let mut recovery = self.recovery.clone();
            tokio::select! {
                _ = connection.changed() => Ok(()),
                _ = recovery.changed() => Ok(()),
            }
        })
    }
}

struct Reader {
    rx: mpsc::Receiver<(Result<Delivery>, Option<Arc<Baseline>>)>,
    current: Arc<Baseline>,
}

impl Reader {
    fn start(
        session: Session,
        mut connection: Connection,
        mut r: Request,
        mut pipe: Pipe,
        slot: OwnedSemaphorePermit,
    ) -> Self {
        // A cancelled next() cannot leave a length prefix half read.
        let (tx, rx) = mpsc::channel(1);
        let (recovering, recovery) = watch::channel(());
        let current = Arc::new(Baseline { connection: connection.clone(), recovery });
        let reader = Self { rx, current };
        tokio::spawn(async move {
            let _slot = slot;
            let limits = session.limits;
            let _session = session;
            loop {
                let next = tokio::select! {
                    biased;
                    () = tx.closed() => return,
                    _ = connection.changed() => Err(Error::Lagged),
                    frame = pipe.watch(limits) => update(frame,&mut r),
                };
                if next.is_err() {
                    recovering.send_replace(());
                }
                let item = match next {
                    Err(Error::Lagged | Error::Disconnected) => {
                        let recovery = tokio::select! {
                            () = tx.closed() => return,
                            result = recover(&mut connection, &mut r, limits) => result,
                        };
                        match recovery {
                            Ok((replacement, new_pipe)) => {
                                pipe = new_pipe;
                                Ok(replacement)
                            }
                            Err(error) => Err(error),
                        }
                    }
                    other => other,
                };
                let failed = item.is_err();
                let epoch = matches!(&item, Ok(Delivery::Replace(..)))
                    .then(|| Arc::new(Baseline { connection: connection.clone(), recovery: recovering.subscribe() }));
                if tx.send((item, epoch)).await.is_err() || failed {
                    return;
                }
            }
        });
        reader
    }
}

impl Incoming for Reader {
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Ok(self.current.clone())
    }

    fn ready(&self) -> bool {
        self.current.current()
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async {
            let (item, epoch) = self.rx.recv().await.ok_or(Error::Disconnected)?;
            if let Some(epoch) = epoch {
                self.current = epoch;
            }
            item
        })
    }
}

fn update(frame: Result<Frame>, request: &mut Request) -> Result<Delivery> {
    let (item, through) = match frame? {
        Frame::Failed(e) => return Err(e),
        Frame::Value(bytes, n) => (Delivery::Value(bytes, n), n),
        Frame::Progress(n) => (Delivery::Progress(n), n),
        Frame::Registered | Frame::Accepted { .. } | Frame::Reply(_) | Frame::Refused(_) | Frame::Page(_) => {
            return Err(Error::Malformed);
        }
    };
    if request.minimum.is_some_and(|n| through < n) {
        return Err(Error::Lagged);
    }
    request.minimum = Some(through);
    Ok(item)
}

pub(crate) async fn recover(conn: &mut Connection, r: &mut Request, limits: Limits) -> Result<(Delivery, Pipe)> {
    let (opening, pipe) = open(conn, r, &Budget::new(r)?, limits).await?;
    match opening {
        Opening::Accepted { initial, through, .. } => Ok((Delivery::Replace(initial, through), pipe)),
        Opening::Refused(_) => Err(Error::Unavailable),
        Opening::Reply(_) => Err(Error::Malformed),
    }
}
