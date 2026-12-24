use std::sync::Arc;

use rrpc_core::{Delivery, Error, Generation, Incoming, Kind, Opening, Request, Result, Task};
use tokio::sync::{OwnedSemaphorePermit, mpsc, watch};

use crate::channel::Wire;
use crate::client::{Budget, attempt};
use crate::frame::Frame;
use crate::limits::within;
use crate::{Limits, Pipe};

pub(crate) type Connection = watch::Receiver<Result<Option<Wire>>>;
pub(crate) type Route = watch::Sender<Result<Option<Wire>>>;

pub(crate) async fn watch(mut connection: Connection, request: Request) -> Result<Opening> {
    let waiting = matches!(&*connection.borrow(), Ok(None));
    let first = async {
        connection
            .wait_for(|value| !matches!(value, Ok(None)))
            .await
            .map_err(|_| Error::Disconnected)?
            .clone()?
            .ok_or(Error::Disconnected)
    };
    let wire = match request.deadline {
        Some(deadline) if waiting => within(deadline.into(), first).await?,
        _ => first.await?,
    };
    let executor = wire.executor;
    let mut opening = std::pin::pin!(open(Registration {
        limits: wire.limits,
        slot: None,
        connection,
        explicit_minimum: request.minimum,
        request,
    }));
    std::future::poll_fn(|cx| {
        let _entered = executor.as_ref().map(tokio::runtime::Handle::enter);
        opening.as_mut().poll(cx)
    })
    .await
}

async fn open(mut registration: Registration) -> Result<Opening> {
    let (mut opening, pipe) = registration.open().await?;
    if let Opening::Accepted { next, .. } = &mut opening {
        registration.request.deadline = None;
        *next = Some(if registration.request.processing.is_some() {
            crate::processing::follow(registration, pipe)
        } else {
            Box::new(Reader::start(registration, pipe))
        });
    }
    Ok(opening)
}

pub(crate) struct Registration {
    pub(crate) limits: Limits,
    pub(crate) connection: Connection,
    pub(crate) request: Request,
    explicit_minimum: Option<u64>,
    slot: Option<OwnedSemaphorePermit>,
}

impl Registration {
    fn fresh_history(&self) -> bool {
        matches!(self.request.method.kind, Kind::State | Kind::Live)
    }

    async fn open(&mut self) -> Result<(Opening, Pipe)> {
        let mut budget = Budget::new(&self.request)?;
        loop {
            let (wire, changed) = {
                let current = self.connection.borrow_and_update();
                (current.clone()?, current.has_changed())
            };
            let Some(wire) = wire else {
                self.slot = None;
                // Only the caller's absolute deadline spans time offline.
                match self.request.deadline {
                    Some(deadline) => within(deadline.into(), change(&self.connection)).await?,
                    None => change(&self.connection).await?,
                }
                continue;
            };
            if changed {
                budget = Budget::new(&self.request)?;
                if self.fresh_history() {
                    self.request.minimum = self.explicit_minimum;
                }
            }
            if self.slot.as_ref().is_none_or(|slot| !Arc::ptr_eq(slot.semaphore(), &wire.watches)) {
                self.slot = Some(wire.watches.try_acquire_owned().map_err(|_| Error::Overloaded)?);
            }
            let _call = wire.calls.try_acquire_owned().map_err(|_| Error::Overloaded)?;
            let result = tokio::select! {
                biased;
                result = change(&self.connection) => {
                    result?;
                    continue;
                }
                result = attempt(wire.transport, &mut self.request, &budget, self.limits) => result,
            };
            if self.connection.has_changed().map_err(|_| Error::Disconnected)? {
                continue;
            }
            if !matches!(result, Err(Error::Disconnected)) {
                return result;
            }
            // A single stream can fail while the session is still connected.
            within(budget.read, change(&self.connection)).await?;
        }
    }

    pub(crate) async fn recover(&mut self) -> Result<(Vec<u8>, u64, Pipe)> {
        let (opening, pipe) = self.open().await?;
        match opening {
            Opening::Accepted { initial, through, .. } => Ok((initial, through, pipe)),
            Opening::Refused(_) => Err(Error::Unavailable),
            Opening::Reply(_) => Err(Error::Malformed),
        }
    }
}

// Leave the version unseen until open takes the transport and its version together.
pub(crate) async fn change(connection: &Connection) -> Result<()> {
    connection.clone().changed().await.map_err(|_| Error::Disconnected)
}

pub(crate) async fn ended(mut connection: Connection) -> Error {
    connection
        .wait_for(Result::is_err)
        .await
        .ok()
        .and_then(|state| state.as_ref().err().copied())
        .unwrap_or(Error::Disconnected)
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

type Item = Result<(Delivery, Arc<Baseline>)>;

struct Reader {
    rx: mpsc::Receiver<Item>,
    current: Arc<Baseline>,
    fresh_history: bool,
    restarted: bool,
}

impl Reader {
    fn start(registration: Registration, pipe: Pipe) -> Self {
        // A cancelled next() cannot leave a length prefix half read.
        let (tx, rx) = mpsc::channel(1);
        let (recovering, recovery) = watch::channel(());
        let current = Arc::new(Baseline { connection: registration.connection.clone(), recovery });
        let reader =
            Self { rx, current: current.clone(), fresh_history: registration.fresh_history(), restarted: false };
        tokio::spawn(async move {
            let connection = registration.connection.clone();
            let read = async {
                let result = follow(registration, pipe, current, recovering, &tx).await;
                if let Err(error) = result {
                    let _ = tx.send(Err(error)).await;
                }
            };
            tokio::select! {
                biased;
                () = tx.closed() => {}
                _ = ended(connection) => {}
                () = read => {}
            }
        });
        reader
    }
}

async fn follow(
    mut registration: Registration,
    mut pipe: Pipe,
    mut current: Arc<Baseline>,
    recovering: watch::Sender<()>,
    tx: &mpsc::Sender<Item>,
) -> Result<()> {
    let limits = registration.limits;
    loop {
        let next = tokio::select! {
            biased;
            _ = change(&registration.connection) => Err(Error::Disconnected),
            frame = pipe.watch(limits) => update(frame, &mut registration.request),
        };
        if next.is_err() {
            recovering.send_replace(());
        }
        let item = match next {
            Err(Error::Lagged | Error::Disconnected) => {
                drop(pipe);
                let (initial, through, new_pipe) = registration.recover().await?;
                pipe = new_pipe;
                current = Arc::new(Baseline {
                    connection: registration.connection.clone(),
                    recovery: recovering.subscribe(),
                });
                Delivery::Replace(initial, through)
            }
            other => other?,
        };
        tokio::select! {
            biased;
            _ = change(&registration.connection), if registration.fresh_history() => {},
            sent = tx.send(Ok((item, current.clone()))) => {
                if sent.is_err() {
                    return Ok(());
                }
            }
        }
    }
}

impl Incoming for Reader {
    fn generation(&self) -> Result<Arc<dyn Generation>> {
        Ok(self.current.clone())
    }

    fn ready(&self) -> bool {
        self.current.current()
    }

    fn restarted(&self) -> bool {
        self.restarted
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async {
            loop {
                let next = self.rx.recv().await;
                if let Err(error) = &*self.current.connection.borrow() {
                    return Err(*error);
                }
                let (item, baseline) = next.ok_or(Error::Disconnected)??;
                if self.fresh_history && baseline.connection.has_changed().unwrap_or(true) {
                    continue;
                }
                self.restarted = matches!(item, Delivery::Replace(..))
                    && self.fresh_history
                    && self.current.connection.has_changed().unwrap_or(false);
                self.current = baseline;
                return Ok(item);
            }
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
