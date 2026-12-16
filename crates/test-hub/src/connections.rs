use std::sync::Arc;

use client_core::{ClientError, PipeClose, Transport};
use parking_lot::Mutex;

use crate::pipe::{AsyncPipeReader, AsyncPipeWriter, closable_pipe};

/// The ends of every connection a client made to the hub, which it hangs up on as it goes, as a hub's process ending
/// does. Once it has, no client connects.
#[derive(Clone, Default)]
pub(crate) struct Connections(Arc<Mutex<Served>>);

#[derive(Default)]
struct Served {
    ends: Vec<PipeClose>,
    gone: bool,
}

impl Connections {
    /// A connection whose client dialed as `key`.
    pub(crate) fn open(&self, key: &str) -> client_core::Result<(Transport, AsyncPipeReader, AsyncPipeWriter)> {
        let mut served = self.0.lock();
        if served.gone {
            return Err(ClientError::Disconnected);
        }
        let (transport, read, write, end) = closable_pipe(key);
        served.ends.push(end);
        Ok((transport, read, write))
    }

    pub(crate) fn hang_up(&self) {
        let mut served = self.0.lock();
        served.gone = true;
        for end in served.ends.drain(..) {
            end.close();
        }
    }
}
