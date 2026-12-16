use std::sync::Arc;

use protocol::dialing::HubAddress;
use protocol::model::InstanceId;
use tokio::sync::watch;

use super::Dialed;
use super::arrivals::Arrivals;
use crate::worker_link::Carrier;

/// Where the workers of a hub that keeps everything in memory arrive: a [`Provider`](providers::Provider) holding a
/// clone hands it each worker's end of a `tokio::io::DuplexStream`, which the hub links as it does a dialed worker.
#[derive(Clone)]
pub struct InMemoryDial {
    /// Where each worker's ticket says the hub is, which a worker that arrives through this never reads.
    pub(super) hub: HubAddress,
    pub(super) arrivals: Arc<Arrivals>,
}

impl InMemoryDial {
    pub fn new(hub: HubAddress) -> Self {
        Self { hub, arrivals: Arc::default() }
    }

    /// Delivers the hub's end of the stream of `instance_id`'s worker. The worker stops once the receiver it's given
    /// turns true, as the hub stops or links another, and sends true on the sender as it ends. One that arrives once
    /// the hub has begun to stop is told to stop at once, as one that dials then is refused.
    pub fn arrive(
        &self,
        instance_id: InstanceId,
        stream: tokio::io::DuplexStream,
    ) -> (watch::Receiver<bool>, watch::Sender<bool>) {
        let (stop_tx, stop_rx) = watch::channel(false);
        let (ended_tx, ended_rx) = watch::channel(false);
        let (reader, writer) = tokio::io::split(stream);
        self.arrivals.arrive(Dialed {
            instance_id,
            carrier: Carrier::InMemory { stop: stop_tx, ended: ended_rx },
            reader: Box::new(reader),
            writer: Box::new(writer),
        });
        (stop_rx, ended_tx)
    }
}
