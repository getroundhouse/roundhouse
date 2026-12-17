#![cfg(test)]

use rrpc_runtime::{Pipe, Transport};
use tokio::io::AsyncReadExt as _;

/// Consume the start of the reply on the QUIC stream and close it without forwarding any bytes.
pub(crate) struct LoseReply(pub connection_iroh::Connection, pub tokio::sync::mpsc::Sender<u8>);

impl Transport for LoseReply {
    fn peer(&self) -> Vec<u8> {
        self.0.remote_id().as_bytes().to_vec()
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (mut send, mut recv) = self.0.open_bi().await.unwrap();
            let prefix = rrpc_iroh::PREFIX;
            send.write_all(&prefix[..1]).await.unwrap();
            tokio::task::yield_now().await;
            send.write_all(&prefix[1..]).await.unwrap();
            let (discard, read) = tokio::io::duplex(1);
            let heard = self.1.clone();
            tokio::spawn(async move {
                heard.send(recv.read_u8().await.unwrap()).await.unwrap();
                drop(discard);
            });
            Ok(Pipe::new(send, read))
        })
    }
}
