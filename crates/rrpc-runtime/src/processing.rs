use rrpc_core::{Cursor, Delivery, Error, Incoming, Kind, Request, Result, Task, encode};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::Instant;

use crate::client::{Connection, recover};
use crate::frame::Frame;
use crate::limits::within;
use crate::{Limits, Pipe, Session};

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

async fn apply(r: &mut Request, pipe: &mut Pipe, limits: Limits, frame: Frame) -> Result<Cursor> {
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
        within(Instant::now() + limits.io_timeout, pipe.write(expected, limits.frame_bytes)).await?;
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

pub(crate) fn follow(
    session: Session,
    mut conn: Connection,
    mut request: Request,
    mut pipe: Pipe,
    slot: OwnedSemaphorePermit,
) -> Box<dyn Incoming> {
    // Processing must continue even when the owner only waits for termination.
    let (tx, rx) = watch::channel(Ok((request.minimum.unwrap_or_default(), conn.clone())));
    tokio::spawn(async move {
        let _slot = slot;
        let limits = session.limits;
        let _session = session;
        loop {
            let result = tokio::select! {
                biased;
                () = tx.closed() => return,
                result = advance(&mut conn, &mut request, &mut pipe, limits) => result,
            };
            let _ = tx.send_replace(result.map(|n| (n, conn.clone())));
            if result.is_err() {
                return;
            }
        }
    });
    Box::new(Progress(rx))
}

async fn advance(conn: &mut Connection, r: &mut Request, pipe: &mut Pipe, limits: Limits) -> Result<u64> {
    let frame = tokio::select! {
        biased;
        _ = conn.changed() => Err(Error::Disconnected),
        frame = pipe.watch(limits) => frame,
    };
    let result = match frame {
        Ok(frame) => apply(r, pipe, limits, frame).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(cursor) => Ok(cursor.through),
        Err(Error::Disconnected | Error::Lagged) => {
            let (delivery, new_pipe) = recover(conn, r, limits).await?;
            *pipe = new_pipe;
            let Delivery::Replace(_, through) = delivery else { return Err(Error::Malformed) };
            Ok(through)
        }
        Err(e) => Err(e),
    }
}
