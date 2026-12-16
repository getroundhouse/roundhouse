use iroh::endpoint::{Connection, RecvStream, SendStream};
use rrpc_core::{Error, Result, Task};
use rrpc_runtime::{Compression, Pipe, Server, Transport};
use tokio::io::AsyncWriteExt;

/// Sent only after explicit agreement. The connection owner reads this discriminator.
pub const PREFIX: [u8; 4] = *b"rrp\x01";

pub struct Iroh {
    connection: Connection,
    compression: Compression,
}

impl Iroh {
    pub fn new(connection: Connection) -> Self {
        Self { connection, compression: Compression::Plain }
    }

    /// Use the framing negotiated for this connection on every stream it opens.
    #[must_use]
    pub fn with_compression(mut self, compression: Compression) -> Self {
        self.compression = compression;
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
            let (mut send, recv) = self.connection.open_bi().await.map_err(|_| Error::Disconnected)?;
            AsyncWriteExt::write_all(&mut send, &PREFIX).await.map_err(|_| Error::Disconnected)?;
            Ok(Pipe::new(send, recv).with_compression(self.compression))
        })
    }
}

/// The caller has already consumed PREFIX in its single stream accept loop.
pub async fn serve_stream(server: Server, send: SendStream, recv: RecvStream, compression: Compression) -> Result<()> {
    server.serve(Pipe::new(send, recv).with_compression(compression)).await
}

impl rrpc_runtime::Duplex for Iroh {
    fn side(&self) -> rrpc_core::Side {
        if self.connection.side().is_client() { rrpc_core::Side::Initiator } else { rrpc_core::Side::Responder }
    }

    fn accept(&self) -> Task<'_, rrpc_runtime::IncomingPipe> {
        Box::pin(async {
            let (send, mut recv) = self.connection.accept_bi().await.map_err(|_| Error::Disconnected)?;
            // Checking the prefix belongs to this stream. The next stream may already have a complete request.
            let incoming: rrpc_runtime::IncomingPipe = Box::pin(async move {
                let mut prefix = [0; PREFIX.len()];
                recv.read_exact(&mut prefix).await.map_err(|_| Error::Disconnected)?;
                if prefix != PREFIX {
                    return Err(Error::Incompatible);
                }
                Ok(Pipe::new(send, recv))
            });
            Ok(incoming)
        })
    }

    fn close(&self) {
        self.connection.close(0u32.into(), b"closed");
    }
}
