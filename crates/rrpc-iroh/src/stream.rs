use iroh::endpoint::{Connection, RecvStream, SendStream};
use rrpc_core::{Error, Result, Task};
use rrpc_runtime::{Pipe, Server, Transport};
use tokio::io::AsyncWriteExt;

/// Sent only after explicit agreement. The connection owner reads this discriminator.
pub const PREFIX: [u8; 4] = *b"rrp\x01";

pub struct Iroh(Connection);

impl Iroh {
    pub fn new(connection: Connection) -> Self {
        Self(connection)
    }
}

impl Transport for Iroh {
    fn peer(&self) -> Vec<u8> {
        self.0.remote_id().as_bytes().to_vec()
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let (mut send, recv) = self.0.open_bi().await.map_err(|_| Error::Disconnected)?;
            AsyncWriteExt::write_all(&mut send, &PREFIX).await.map_err(|_| Error::Disconnected)?;
            Ok(Pipe::new(send, recv))
        })
    }
}

/// The caller has already consumed PREFIX in its single stream accept loop.
pub async fn serve_stream(server: Server, send: SendStream, recv: RecvStream) -> Result<()> {
    server.serve(Pipe::new(send, recv)).await
}
