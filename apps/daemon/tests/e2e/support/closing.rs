#![cfg(test)]

use rrpc_runtime::{Pipe, Transport};
use tokio::io::AsyncReadExt as _;
use tokio::sync::{mpsc, oneshot};

/// Wait for the hub's reply, then let the test decide when to close the stream without forwarding it.
pub(crate) struct CloseBeforeReply(pub connection_iroh::Connection, pub mpsc::Sender<oneshot::Sender<()>>);

impl Transport for CloseBeforeReply {
    fn peer(&self) -> Vec<u8> {
        self.0.remote_id().as_bytes().to_vec()
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (send, mut recv) = self.0.open_bi().await.unwrap();
            let (discard, read) = tokio::io::duplex(1);
            let heard = self.1.clone();
            tokio::spawn(async move {
                recv.read_u8().await.unwrap();
                let (release, wait) = oneshot::channel();
                heard.send(release).await.unwrap();
                let _ = wait.await;
                drop(discard);
            });
            Ok(Pipe::new(send, read))
        })
    }
}
