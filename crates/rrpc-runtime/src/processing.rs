use rrpc_core::{Cursor, Delivery, Error, Incoming, Kind, Request, Result, Task, encode};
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
    Ok((encode(start)?, start.through))
}

async fn apply(registration: &mut Registration, pipe: &mut Pipe, frame: Frame) -> Result<Cursor> {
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
    Ok(expected)
}

struct Progress(watch::Receiver<Result<(u64, Connection)>>);

impl Incoming for Progress {
    fn ready(&self) -> bool {
        self.0.has_changed().is_ok()
            && self.0.borrow().as_ref().is_ok_and(|(_, connection)| matches!(connection.has_changed(), Ok(false)))
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async {
            self.0.changed().await.map_err(|_| Error::Disconnected)?;
            self.0.borrow_and_update().as_ref().map(|(through, _)| Delivery::Progress(*through)).map_err(|e| *e)
        })
    }
}

pub(crate) fn follow(mut registration: Registration, mut pipe: Pipe) -> Box<dyn Incoming> {
    // Processing must continue even when the owner only waits for termination.
    let start = registration.request.minimum.unwrap_or_default();
    let (tx, rx) = watch::channel(Ok((start, registration.connection.clone())));
    tokio::spawn(async move {
        let end = ended(registration.connection.clone());
        tokio::pin!(end);
        loop {
            let result = tokio::select! {
                biased;
                () = tx.closed() => return,
                error = &mut end => Err(error),
                result = advance(&mut registration, pipe) => result,
            };
            match result {
                Ok((through, active)) => {
                    pipe = active;
                    let _ = tx.send_replace(Ok((through, registration.connection.clone())));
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

async fn advance(registration: &mut Registration, mut pipe: Pipe) -> Result<(u64, Pipe)> {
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
        Ok(cursor) => Ok((cursor.through, pipe)),
        Err(Error::Disconnected | Error::Lagged) => {
            drop(pipe);
            let (_, through, new_pipe) = registration.recover().await?;
            Ok((through, new_pipe))
        }
        Err(e) => Err(e),
    }
}
