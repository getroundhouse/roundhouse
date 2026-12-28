use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use connection_iroh::Connection;
use hub_endpoint::HubEndpoint;
use protocol::dialing::{ClientProtocol, HubProtocol, WorkerProtocol};
use tokio::sync::mpsc;
use tracing::warn;

use super::workers::Workers;
use super::{Endpoint, clients, pairing};
use crate::hub::Hub;
use crate::store::Store;

/// Kept separate so pairing never reaches a service that expects a listed key.
pub(super) enum Arrived {
    Pair(Connection),
    Listed { connection: Connection, endpoint: Endpoint, protocol: ClientProtocol },
}

pub(super) const REFUSED: u32 = 1;

/// Give the peer time to read the last response before closing QUIC.
pub(super) const CLOSED_WITHIN: Duration = Duration::from_secs(1);

/// The accept tasks can run before the hub finishes recovery. Holding the hub here would also keep it alive.
pub(super) struct Routes {
    pub(super) workers: Workers,
    workers_v7: mpsc::UnboundedSender<Connection>,
    clients: mpsc::UnboundedSender<Arrived>,
    stopping: AtomicBool,
}

impl Routes {
    pub(super) fn new(
        store: Arc<Store>,
        workers_v7: mpsc::UnboundedSender<Connection>,
        clients: mpsc::UnboundedSender<Arrived>,
    ) -> Self {
        Self { workers: Workers::new(store), workers_v7, clients, stopping: AtomicBool::new(false) }
    }

    pub(super) fn refuse_more(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    pub(super) async fn accept(self: Arc<Self>, bound: Arc<HubEndpoint>, endpoint: Endpoint) {
        while let Some(incoming) = bound.accept().await {
            if self.stopping.load(Ordering::SeqCst) {
                // Refuse before the handshake so a returning worker can retry with the next hub.
                incoming.refuse();
                continue;
            }
            let routes = self.clone();
            tokio::spawn(async move { routes.route(incoming, endpoint).await });
        }
    }

    async fn route(&self, incoming: connection_iroh::Incoming, endpoint: Endpoint) {
        let connection = match incoming.await {
            Ok(connection) => connection,
            Err(error) => {
                warn!(name: "dialed.failed", %error, "A connection to the hub failed");
                return;
            }
        };
        let arrived = match HubProtocol::selected(connection.alpn()) {
            Some(HubProtocol::Worker(WorkerProtocol::Legacy)) => {
                if let Err(e) = self.workers.admit_older(connection, &self.stopping).await {
                    warn!(name: "dialed.failed", error = e.message, "A worker's connection to the hub failed");
                }
                return;
            }
            Some(HubProtocol::Worker(WorkerProtocol::V7)) => {
                if let Err(unserved) = self.workers_v7.send(connection) {
                    unserved.0.close(REFUSED.into(), b"the hub is no longer admitting workers");
                }
                return;
            }
            Some(HubProtocol::Pair) if endpoint == Endpoint::Relayed => Arrived::Pair(connection.clone()),
            Some(HubProtocol::Listed(protocol)) => {
                Arrived::Listed { connection: connection.clone(), endpoint, protocol }
            }
            Some(HubProtocol::Pair) | None => {
                connection.close(REFUSED.into(), b"protocol unavailable");
                return;
            }
        };
        if self.clients.send(arrived).is_err() {
            connection.close(REFUSED.into(), b"the hub is no longer serving clients");
        }
    }
}

/// Runs from before recovery, which waits for the workers an earlier hub left.
pub(super) async fn admit_workers_v7(hub: Arc<Hub>, mut dialed: mpsc::UnboundedReceiver<Connection>) {
    while let Some(connection) = dialed.recv().await {
        let hub = hub.clone();
        tokio::spawn(async move {
            match hub.admit_worker_v7(connection).await {
                Ok(Some(link)) => hub.accept_worker_v7(link),
                Ok(None) => {}
                Err(e) => {
                    warn!(name: "dialed.failed", error = e.message, "A Worker 7 connection to the hub failed");
                }
            }
        });
    }
}

/// Only the hub that finished recovery takes this receiver. Workers reach their instances independently.
pub(super) async fn serve_clients(hub: Arc<Hub>, mut arrived: mpsc::UnboundedReceiver<Arrived>) {
    while let Some(arrival) = arrived.recv().await {
        match arrival {
            Arrived::Pair(connection) => tokio::spawn(pairing::pair(hub.clone(), connection)),
            Arrived::Listed { connection, endpoint, protocol } => {
                tokio::spawn(clients::serve(hub.clone(), connection, endpoint, protocol))
            }
        };
    }
}
