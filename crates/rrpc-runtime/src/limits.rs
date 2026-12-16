use std::time::Duration;

use rrpc_core::{Error, Method, Reply, Result, encode};
use tokio::time::{Instant, timeout_at};

use crate::frame::Frame;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub calls: usize,
    pub watches: usize,
    pub frame_bytes: usize,
    pub page_bytes: usize,
    pub snapshot_bytes: usize,
    pub io_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            calls: 32,
            watches: 64,
            frame_bytes: 8 << 20,
            page_bytes: 64 << 10,
            snapshot_bytes: 32 << 20,
            // Bound a partial frame or blocked write. An idle watch has no deadline.
            io_timeout: Duration::from_secs(5),
        }
    }
}

pub(crate) async fn within<T>(deadline: Instant, work: impl Future<Output = Result<T>>) -> Result<T> {
    if deadline <= Instant::now() {
        return Err(Error::Timeout);
    }
    let result = timeout_at(deadline, work).await.map_err(|_| Error::Timeout)??;
    if deadline <= Instant::now() {
        return Err(Error::Timeout);
    }
    Ok(result)
}

impl Limits {
    // Even a full burst leaves room for another key when there are at least two slots.
    pub(crate) fn per_key(self) -> usize {
        self.calls.saturating_sub(1).max(1)
    }

    /// Use before committing an outcome that has to fit its original and replayed envelopes.
    pub fn check_reply<T: minicbor::Encode<()>>(&self, method: Method, reply: &Reply<T>) -> Result<()> {
        let frame = Frame::Reply(encode(reply)?);
        if method.ordered {
            crate::frame::bounded((u64::MAX, frame), self.frame_bytes).map(drop)
        } else {
            crate::frame::bounded(frame, self.frame_bytes).map(drop)
        }
    }
}
