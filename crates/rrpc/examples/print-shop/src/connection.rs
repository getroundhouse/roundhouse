use iroh::endpoint::Connection;
use rrpc::{Error, Result};
use rrpc_iroh::{Iroh, PREFIX, serve_stream};
use rrpc_runtime::{Compression, Limits, Server, Session};

// Bound a peer that opens a stream without identifying the exchange.
const PREFIX_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// The endpoints agree on the application and framing before exchanging calls.
pub const ALPN: &[u8] = b"print-shop/rrpc/1";

pub fn connect(connection: Connection, limits: Limits) -> Result<Session> {
    if connection.alpn() != ALPN {
        return Err(Error::Incompatible);
    }
    Ok(Session::new(Iroh::new(connection), limits))
}

pub async fn accept(connection: Connection, server: Server) -> Result<()> {
    if connection.alpn() != ALPN {
        return Err(Error::Incompatible);
    }
    while let Ok((send, mut recv)) = connection.accept_bi().await {
        let server = server.clone();
        tokio::spawn(async move {
            let mut prefix = [0; PREFIX.len()];
            tokio::time::timeout(PREFIX_TIMEOUT, recv.read_exact(&mut prefix))
                .await
                .map_err(|_| Error::Timeout)?
                .map_err(|_| Error::Disconnected)?;
            if prefix != PREFIX {
                return Err(Error::Incompatible);
            }
            serve_stream(server, send, recv, Compression::Plain).await
        });
    }
    Ok(())
}
