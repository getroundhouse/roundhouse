use std::sync::atomic::{AtomicU64, Ordering};

use rrpc_core::{Error, Profile, Result, Side, Task};
use rrpc_runtime::{Duplex, Limits, Pipe, Transport};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::time::timeout;

use crate::bridge::Bridge;
use crate::packet::{self, Packet};
use crate::preface::{confirm, parity};

pub struct Stdio {
    peer: Vec<u8>,
    profile: &'static str,
    side: Side,
    next: AtomicU64,
    bridge: Bridge,
    incoming: Mutex<mpsc::Receiver<Pipe>>,
    stop: watch::Sender<bool>,
    ended: watch::Receiver<Option<Error>>,
}

impl Transport for Stdio {
    fn peer(&self) -> Vec<u8> {
        self.peer.clone()
    }

    fn protocol(&self) -> Option<&[u8]> {
        Some(self.profile.as_bytes())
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

impl Duplex for Stdio {
    fn side(&self) -> Side {
        self.side
    }

    fn accept(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let mut incoming = self.incoming.lock().await;
            let mut ended = self.ended.clone();
            tokio::select! {
                biased;
                reason = ended.wait_for(Option::is_some) => {
                    Err(reason.ok().and_then(|v| *v).unwrap_or(Error::Disconnected))
                }
                next = incoming.recv() => next.ok_or(Error::Disconnected),
            }
        })
    }

    fn close(&self) {
        self.stop.send_replace(true);
    }
}

/// The host authenticates the process and chooses this preface before writing any bytes.
pub async fn negotiate_profile<P: Profile>(
    mut rx: impl AsyncRead + Unpin + Send + 'static,
    mut tx: impl AsyncWrite + Unpin + Send + 'static,
    side: Side,
    peer: Vec<u8>,
    limits: Limits,
) -> Result<Stdio> {
    let profile = rrpc_core::protocol_id::<P>();
    confirm(&mut rx, &mut tx, side, profile, limits.io_timeout).await?;
    let max = (limits.calls + limits.watches) * 2;
    let (outgoing, mut packets) = mpsc::channel(max.max(1));
    let (arrivals, incoming) = mpsc::channel(max.max(1));
    let bridge = Bridge::new(outgoing, max, limits.io_timeout);
    let driver = bridge.clone();
    let (stop, mut closing) = watch::channel(false);
    let (done, ended) = watch::channel(None);
    tokio::spawn(async move {
        let writer = async {
            while let Some(packet) = packets.recv().await {
                timeout(limits.io_timeout, packet::write(&mut tx, packet))
                    .await
                    .map_err(|_| Error::Timeout)?
                    .map_err(|_| Error::Disconnected)?;
            }
            Ok(())
        };
        let reader = receive(rx, &driver, parity(side), arrivals, limits);
        let result = tokio::select! {
            result = writer => result,
            result = reader => result,
            _ = closing.changed() => Ok(()),
        };
        driver.close();
        done.send_replace(Some(result.err().unwrap_or(Error::Disconnected)));
    });
    Ok(Stdio {
        peer,
        profile,
        side,
        next: AtomicU64::new(u64::from(parity(side))),
        bridge,
        incoming: Mutex::new(incoming),
        stop,
        ended,
    })
}

async fn receive<R: AsyncRead + Unpin>(
    mut rx: R,
    bridge: &Bridge,
    parity: u8,
    arrivals: mpsc::Sender<Pipe>,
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
                    // Dropping an excess pipe closes just its route. Never block data or credits for other routes.
                    let _ = arrivals.try_send(pipe);
                }
                Err(Error::Overloaded) => bridge.tx.send(Packet::Close(id)).await.map_err(|_| Error::Disconnected)?,
                Err(e) => return Err(e),
            }
        } else {
            bridge.deliver(packet)?;
        }
    }
}
