use rrpc_core::{Cursor, Delivery, Error, Incoming, Kind, Processor, Request, Result, Task, encode};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::frame::Frame;
use crate::limits::within;
use crate::recovery::{Connection, Registration, change, ended};
use crate::{Limits, Pipe};

pub(crate) async fn initial(
    r: &mut Request,
    pipe: &mut Pipe,
    limits: Limits,
    bytes: &[u8],
    through: u64,
) -> Result<(Vec<u8>, u64)> {
    let Kind::Events(mode) = r.method.kind else { return Err(Error::Malformed) };
    let process = r.processing.as_mut().ok_or(Error::Malformed)?;
    let start = (process.begin)(bytes)?;
    if start.through > through {
        return Err(Error::Lagged);
    }
    if let Some(saved) = process.cursor {
        if saved.source != start.source {
            return Err(Error::GenerationLost);
        }
        if saved.through > start.through || mode.retained() && saved != start {
            return Err(Error::Lagged);
        }
        if mode.retained() {
            pipe.write(saved, limits.frame_bytes).await?;
        }
    }
    process.cursor = Some(start);
    process.tail = Some(through);
    Ok((encode(start)?, start.through))
}

async fn apply(registration: &mut Registration, pipe: &mut Pipe, frame: Frame) -> Result<()> {
    let r = &mut registration.request;
    let process = r.processing.as_mut().ok_or(Error::Malformed)?;
    let current = process.cursor.ok_or(Error::Malformed)?;
    let (bytes, n) = match frame {
        Frame::Value(bytes, n) => (bytes, n),
        Frame::Failed(error) => return Err(error),
        Frame::Registered
        | Frame::Page(_)
        | Frame::Reply(_)
        | Frame::Accepted { .. }
        | Frame::Refused(_)
        | Frame::Progress(_) => return Err(Error::Malformed),
    };
    let Kind::Events(mode) = r.method.kind else { return Err(Error::Malformed) };
    if mode.retained() && n > current.through.saturating_add(1) {
        return Err(Error::Lagged);
    }
    (process.commit)(bytes, current, n).await?;
    let expected = Cursor { through: n.max(current.through), ..current };
    // Remember success before any fallible I/O. A replacement repeats the acknowledgement.
    process.cursor = Some(expected);
    r.minimum = Some(expected.through);
    if mode.retained() {
        let limits = registration.limits;
        let ack = within(Instant::now() + limits.io_timeout, pipe.write(expected, limits.frame_bytes));
        tokio::select! {
            biased;
            _ = change(&registration.connection) => return Err(Error::Disconnected),
            result = ack => result?,
        }
    }
    Ok(())
}

struct Position {
    through: u64,
    caught_up: bool,
    connection: Connection,
}

impl Position {
    fn of(registration: &Registration) -> Self {
        Self {
            through: registration.request.minimum.unwrap_or_default(),
            caught_up: registration.request.processing.as_ref().is_some_and(Processor::caught_up),
            connection: registration.connection.clone(),
        }
    }

    fn current(&self) -> bool {
        matches!(self.connection.has_changed(), Ok(false))
    }
}

struct Progress(watch::Receiver<Result<Position>>);

impl Incoming for Progress {
    fn ready(&self) -> bool {
        self.0.has_changed().is_ok() && self.0.borrow().as_ref().is_ok_and(Position::current)
    }

    fn caught_up(&self) -> bool {
        self.0.has_changed().is_ok()
            && self.0.borrow().as_ref().is_ok_and(|position| position.caught_up && position.current())
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async {
            self.0.changed().await.map_err(|_| Error::Disconnected)?;
            self.0.borrow_and_update().as_ref().map(|position| Delivery::Progress(position.through)).map_err(|e| *e)
        })
    }
}

pub(crate) fn follow(mut registration: Registration, mut pipe: Pipe) -> Box<dyn Incoming> {
    // Processing must continue even when the owner only waits for termination.
    let (tx, rx) = watch::channel(Ok(Position::of(&registration)));
    tokio::spawn(async move {
        let end = ended(registration.connection.clone());
        tokio::pin!(end);
        loop {
            let result = tokio::select! {
                biased;
                () = tx.closed() => return,
                error = &mut end => Err(error),
                result = advance(&mut registration, pipe, &tx) => result,
            };
            match result {
                Ok(active) => {
                    pipe = active;
                    let _ = tx.send_replace(Ok(Position::of(&registration)));
                }
                Err(error) => {
                    let _ = tx.send_replace(Err(error));
                    return;
                }
            }
        }
    });
    Box::new(Progress(rx))
}

async fn advance(
    registration: &mut Registration,
    mut pipe: Pipe,
    progress: &watch::Sender<Result<Position>>,
) -> Result<Pipe> {
    let limits = registration.limits;
    let frame = tokio::select! {
        biased;
        _ = change(&registration.connection) => Err(Error::Disconnected),
        frame = pipe.watch(limits) => frame,
    };
    let result = match frame {
        Ok(frame) => apply(registration, &mut pipe, frame).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => Ok(pipe),
        Err(Error::Disconnected | Error::Lagged) => {
            drop(pipe);
            // A stream can fail while its connection stays current. Clear without waking a reader that expects
            // progress.
            progress.send_if_modified(|position| {
                if let Ok(position) = position {
                    position.caught_up = false;
                }
                false
            });
            let (_, _, reopened) = registration.recover().await?;
            Ok(reopened)
        }
        Err(e) => Err(e),
    }
}
