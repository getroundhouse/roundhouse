use iroh::endpoint::{Connection, RecvStream, SendStream};
use parking_lot::Mutex;
use rrpc_core::{Error, Task};
use rrpc_runtime::{Pipe, Transport};

pub struct Iroh {
    connection: Connection,
    accepted: Mutex<Option<Pipe>>,
}

impl Iroh {
    pub fn new(connection: Connection) -> Self {
        let limits = rrpc_runtime::Limits::default();
        let streams = limits.watches + 2 * limits.calls;
        connection.set_max_concurrent_bi_streams(u32::try_from(streams).unwrap_or(u32::MAX).into());
        Self { connection, accepted: Mutex::new(None) }
    }

    /// The host waited for a stream before admitting this peer. Pass the entire stream to the runtime.
    #[must_use]
    pub fn with_accepted(mut self, (send, recv): (SendStream, RecvStream)) -> Self {
        *self.accepted.get_mut() = Some(Pipe::new(send, recv));
        self
    }
}

impl Transport for Iroh {
    fn peer(&self) -> Vec<u8> {
        self.connection.remote_id().as_bytes().to_vec()
    }

    fn protocol(&self) -> Option<&[u8]> {
        Some(self.connection.alpn())
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let (send, recv) = self.connection.open_bi().await.map_err(|_| Error::Disconnected)?;
            Ok(Pipe::new(send, recv))
        })
    }
}

impl rrpc_runtime::Duplex for Iroh {
    fn side(&self) -> rrpc_core::Side {
        if self.connection.side().is_client() { rrpc_core::Side::Initiator } else { rrpc_core::Side::Responder }
    }

    fn accept(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            if let Some(stream) = self.accepted.lock().take() {
                return Ok(stream);
            }
            let (send, recv) = self.connection.accept_bi().await.map_err(|_| Error::Disconnected)?;
            Ok(Pipe::new(send, recv))
        })
    }

    fn close(&self) {
        // A local close can mask the peer's application close code, such as a revoked key.
        if self.connection.close_reason().is_none() {
            self.connection.close(0u32.into(), b"closed");
        }
    }
}
