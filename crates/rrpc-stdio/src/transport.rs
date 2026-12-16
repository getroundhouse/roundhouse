use std::sync::atomic::{AtomicU64, Ordering};

use rrpc_core::{Error, Result, Task};
use rrpc_runtime::{Limits, Pipe, Server, Transport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::bridge::Bridge;
use crate::packet::{self, Packet};

#[derive(Clone, Copy)]
pub enum Side {
    Initiator,
    Responder,
}

pub struct Stdio {
    peer: Vec<u8>,
    next: AtomicU64,
    bridge: Bridge,
    _lifetime: tokio::sync::oneshot::Sender<()>,
}

impl Transport for Stdio {
    fn peer(&self) -> Vec<u8> {
        self.peer.clone()
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let permit = self.bridge.tx.reserve().await.map_err(|_| Error::Disconnected)?;
            let id = self
                .next
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(2))
                .map_err(|_| Error::Overloaded)?;
            let pipe = self.bridge.attach(id)?;
            permit.send(Packet::Open(id));
            Ok(pipe)
        })
    }
}

/// Both endpoints explicitly opt into multiplexing. The host authenticates the process
/// and supplies a stable peer identity. Pass child stdout and stdin, or their reverse.
pub async fn negotiate<R, W>(
    mut rx: R,
    mut tx: W,
    side: Side,
    peer: Vec<u8>,
    server: Server,
    limits: Limits,
) -> Result<Stdio>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let parity = match side {
        Side::Initiator => 0,
        Side::Responder => 1,
    };
    let hello = async {
        let mut header = *b"rrpc\x01\0";
        header[5] = parity;
        tx.write_all(&header).await.map_err(|_| Error::Disconnected)?;
        tx.flush().await.map_err(|_| Error::Disconnected)?;
        let mut other = [0; 6];
        rx.read_exact(&mut other).await.map_err(|_| Error::Disconnected)?;
        header[5] ^= 1;
        if other != header {
            return Err(Error::Incompatible);
        }
        Ok(())
    };
    timeout(limits.io_timeout, hello).await.map_err(|_| Error::Timeout)??;
    let max = (limits.calls + limits.watches) * 2;
    let (outgoing, mut packets) = mpsc::channel(max.max(1));
    let bridge = Bridge::new(outgoing, max, limits.io_timeout);
    let driver = bridge.clone();
    let (lifetime, ended) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let writer = async {
            while let Some(packet) = packets.recv().await {
                if !matches!(timeout(limits.io_timeout, packet::write(&mut tx, packet)).await, Ok(Ok(()))) {
                    break;
                }
            }
        };
        let reader = receive(rx, &driver, parity, server, limits);
        tokio::select! {()=writer=>(), _=reader=>(), _=ended=>()}
        driver.close();
    });
    Ok(Stdio { _lifetime: lifetime, peer, next: AtomicU64::new(u64::from(parity)), bridge })
}

async fn receive<R: AsyncRead + Unpin>(
    mut rx: R,
    bridge: &Bridge,
    parity: u8,
    server: Server,
    limits: Limits,
) -> Result<()> {
    loop {
        let packet = packet::read(&mut rx, limits.io_timeout).await?;
        if let Packet::Open(id) = packet {
            if id % 2 == u64::from(parity) {
                return Err(Error::Malformed);
            }
            match bridge.attach(id) {
                Ok(pipe) => {
                    let server = server.clone();
                    tokio::spawn(async move {
                        let _ = server.serve(pipe).await;
                    });
                }
                Err(Error::Overloaded) => bridge.tx.send(Packet::Close(id)).await.map_err(|_| Error::Disconnected)?,
                Err(e) => return Err(e),
            }
        } else {
            bridge.deliver(packet)?;
        }
    }
}
