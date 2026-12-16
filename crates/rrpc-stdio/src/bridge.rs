use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use rrpc_core::{Error, Result};
use rrpc_runtime::Pipe;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex, split};
use tokio::sync::mpsc;

use crate::packet::{CHUNK, Packet};

#[derive(Clone)]
pub(crate) struct Bridge {
    routes: Arc<Mutex<HashMap<u64, Route>>>,
    pub(crate) tx: mpsc::Sender<Packet>,
    max: usize,
    credit_timeout: Duration,
}

struct Route {
    data: mpsc::Sender<Vec<u8>>,
    credit: mpsc::Sender<()>,
}

impl Bridge {
    pub(crate) fn new(tx: mpsc::Sender<Packet>, max: usize, credit_timeout: Duration) -> Self {
        Self { routes: Arc::default(), tx, max, credit_timeout }
    }

    pub(crate) fn close(&self) {
        self.routes.lock().clear();
    }

    pub(crate) fn deliver(&self, packet: Packet) -> Result<()> {
        let mut routes = self.routes.lock();
        match packet {
            Packet::Open(_) => return Err(Error::Malformed),
            Packet::Close(id) => {
                routes.remove(&id);
            }
            Packet::Credit(id) => {
                if let Some(route) = routes.get(&id) {
                    route.credit.try_send(()).map_err(|_| Error::Malformed)?;
                }
            }
            Packet::Data(id, bytes) => {
                if let Some(route) = routes.get(&id) {
                    route.data.try_send(bytes).map_err(|_| Error::Malformed)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn attach(&self, id: u64) -> Result<Pipe> {
        let (data, mut inbound) = mpsc::channel(1);
        let (credit, mut acks) = mpsc::channel(1);
        {
            let mut routes = self.routes.lock();
            if routes.contains_key(&id) {
                return Err(Error::Malformed);
            }
            if routes.len() >= self.max {
                return Err(Error::Overloaded);
            }
            routes.insert(id, Route { data, credit });
        }
        let (local, remote) = duplex(CHUNK);
        let (mut reader, mut writer) = split(remote);
        let bridge = self.clone();
        tokio::spawn(async move {
            let tx = &bridge.tx;
            // One chunk in flight per direction. A slow consumer cannot block the shared decoder.
            let receive = async {
                while let Some(chunk) = inbound.recv().await {
                    if writer.write_all(&chunk).await.is_err() || tx.send(Packet::Credit(id)).await.is_err() {
                        break;
                    }
                }
            };
            let send = async {
                let mut buf = vec![0; CHUNK];
                while let Ok(n) = reader.read(&mut buf).await {
                    if n == 0
                        || tx.send(Packet::Data(id, buf[..n].to_vec())).await.is_err()
                        || !matches!(tokio::time::timeout(bridge.credit_timeout, acks.recv()).await, Ok(Some(())))
                    {
                        break;
                    }
                }
            };
            tokio::select! { ()=receive=>(), ()=send=>() }
            let active = bridge.routes.lock().remove(&id).is_some();
            if active {
                let _ = tx.send(Packet::Close(id)).await;
            }
        });
        let (rx, tx) = split(local);
        Ok(Pipe::new(tx, rx))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rrpc_core::{Router, Spec};
    use rrpc_runtime::{Limits, Server};
    use tokio::sync::mpsc;

    use super::{Bridge, Packet};

    #[tokio::test(start_paused = true)]
    async fn missing_credit_retires_only_the_stalled_route() {
        let limits = Limits { calls: 0, ..Limits::default() };
        let spec = Spec {
            profile: None,
            caller: None,
            direction: "Printer",
            methods: vec![],
            open_timeout: Duration::from_secs(3),
            read_timeout: Duration::from_secs(5),
        };
        let server = Server::new(Router::new(spec), limits);
        let (tx, mut packets) = mpsc::channel(4);
        let bridge = Bridge::new(tx, 2, limits.io_timeout);
        let _quiet = bridge.attach(1).unwrap();
        // A completed server error has no local reader left to cancel the credit wait.
        server.serve(bridge.attach(2).unwrap()).await.unwrap();
        assert!(matches!(packets.recv().await, Some(Packet::Data(2, _))));
        assert!(bridge.attach(3).is_err());
        let close = tokio::time::timeout(limits.io_timeout * 2, packets.recv()).await;
        assert!(matches!(close, Ok(Some(Packet::Close(2)))));
        let _next = bridge.attach(3).unwrap();
        tokio::time::advance(Duration::from_hours(1)).await;
        assert!(bridge.attach(4).is_err());
        assert!(packets.try_recv().is_err());
    }
}
