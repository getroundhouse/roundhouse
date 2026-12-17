use rrpc_core::{Cursor, Delivery, Error, Request, Result, encode};

use crate::frame::Frame;
use crate::{Limits, Pipe};

pub(crate) async fn initial(
    r: &mut Request,
    pipe: &mut Pipe,
    limits: Limits,
    bytes: Vec<u8>,
    through: u64,
) -> Result<(Vec<u8>, u64)> {
    let Some(process) = &mut r.processing else {
        return Ok((bytes, through));
    };
    let start = (process.begin)(&bytes)?;
    if let Some(cursor) = process.cursor {
        if cursor.source != start.source {
            return Err(Error::GenerationLost);
        }
        if cursor != start {
            return Err(Error::Lagged);
        }
    }
    process.cursor = Some(start);
    r.minimum = Some(start.through);
    let target = *process.target.get_or_insert(through);
    if through < target || start.through > target {
        return Err(Error::Lagged);
    }
    let mut cursor = start;
    while cursor.through < target {
        let frame = pipe.watch(limits).await?;
        cursor = apply(r, frame).await?;
    }
    Ok((encode(cursor)?, cursor.through))
}

async fn apply(r: &mut Request, frame: Frame) -> Result<Cursor> {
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
        | Frame::Progress(_) => {
            return Err(Error::Malformed);
        }
    };
    let expected = current.advance(current.source, n)?;
    let durable = (process.commit)(bytes, expected).await?;
    process.cursor = Some(durable);
    r.minimum = Some(durable.through);
    Ok(durable)
}

pub(crate) async fn apply_update(r: &mut Request, frame: Frame) -> Result<Delivery> {
    Ok(Delivery::Progress(apply(r, frame).await?.through))
}
