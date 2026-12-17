use std::sync::Arc;

use client_core::Result;
use client_endpoint::{ClientKey, Closer, DiscoveryKey, PairedEndpoint, Route, not_listed};
use protocol::client::hub::{HubClient, Nearby, NearbyOffer};
use protocol::client::v7::{ClientToHub, ClientV7};
use rrpc::Error;
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, Connection};

use crate::discovery::Discovery;
use crate::paired::{PairedHub, refused_or_unreached};
use crate::wire::{block_on, runtime};

/// Start one negotiated connection without opening a stream. The host opens a fresh
/// session on redial, so watches on this one should never wait for a replacement.
pub fn start_v7(
    wire: connection_iroh::Connection,
    endpoint: Closer,
    send: Compression,
) -> Result<Arc<Connection<ClientV7>>> {
    let executor = runtime()?;
    let rpc =
        Connection::builder(Iroh::new(wire.clone())).with_compression(send).start_on(executor.handle().clone())?;
    let rpc = Arc::new(rpc);
    let owner = Arc::downgrade(&rpc);
    executor.spawn(async move {
        let reason = wire.closed().await;
        if let Some(rpc) = owner.upgrade() {
            rpc.close(if not_listed(&reason) { Error::Unauthorized } else { Error::Disconnected });
        }
        endpoint.close().await;
    });
    Ok(rpc)
}

/// The first application calls can start immediately. The host observes the discovery
/// result separately so a credential error reaches the user without delaying those calls.
pub struct PairedV7 {
    pub rpc: Arc<Connection<ClientV7>>,
    pub nearby: tokio::task::JoinHandle<Result<Nearby>>,
}

/// Explicit Client 7 dial. The production application still offers Client 6.
pub fn connect_v7(hub: &PairedHub, key: &ClientKey, route: Route) -> Result<PairedV7> {
    let discovery = Discovery::for_hub(key, &hub.hub_key)?;
    let saved = discovery.read()?;
    let address = hub.address();
    let (wire, endpoint) = block_on(async {
        let endpoint = PairedEndpoint::of(key, route, &address).await?;
        let result = endpoint.dial_v7(&address, saved.clone()).await.map(|wire| (wire, endpoint.closer()));
        endpoint.let_go().await;
        result
    })?
    .map_err(refused_or_unreached)?;
    discovery.check_current()?;
    let rpc = start_v7(wire.clone(), endpoint, Compression::Zstd)?;
    let client = HubClient::new(rpc.client::<ClientToHub>()?);
    let nearby = runtime()?.spawn(async move {
        let offer = match saved {
            Some(secret) => NearbyOffer::Check(secret.check(&wire).map_err(|_| Error::Internal)?),
            None if discovery.enabled() => NearbyOffer::Enroll,
            None => NearbyOffer::MethodsOnly,
        };
        let reply = client.nearby(offer).await?;
        if reply.enrolled && discovery.enabled() {
            let secret = DiscoveryKey::derive(&wire).map_err(|_| Error::Internal)?;
            tokio::task::spawn_blocking(move || discovery.enrolled(&secret)).await.map_err(std::io::Error::other)??;
        } else {
            discovery.check_current()?;
        }
        Ok(reply)
    });
    Ok(PairedV7 { rpc, nearby })
}
