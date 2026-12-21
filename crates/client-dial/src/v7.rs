use std::sync::Arc;
use std::time::Instant;

use client_core::Result;
use client_core::diagnostics::Network;
use client_core::runtime::spawn_owned;
use client_endpoint::{ClientKey, Closer, Route, not_listed};
use protocol::client::hub::{HubClient, Nearby};
use protocol::client::v7::{ClientToHub, ClientV7};
use rrpc::Error;
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, Connection};
use tokio::runtime::Handle;

use crate::discovery::Discovery;
use crate::paired::{PairedHub, WITHIN, reach};
use crate::wire::{Link, network};

/// Recovery can queue an authenticated connection for longer than one subscription open.
/// Repeat only the opening snapshot on this wire, and only within the original dial budget.
pub(super) async fn admit(client: &rrpc::Client, deadline: Instant) -> rrpc::Result<String> {
    let hub = HubClient::new(client.clone().until(deadline));
    let open = ClientToHub::spec().open_timeout;
    loop {
        let start = Instant::now();
        match hub.status().snapshot().await {
            Err(Error::Timeout) if start.elapsed() >= open && Instant::now() < deadline => {}
            answer => return answer.map(|status| status.reading.hub_version),
        }
    }
}

/// Start one negotiated connection without opening a stream. Redial creates a fresh session.
pub fn start_v7(
    runtime: &Handle,
    wire: connection_iroh::Connection,
    endpoint: Closer,
    send: Compression,
) -> client_core::Result<client_core::Connection> {
    let app = Application::start(runtime, wire, send)?;
    app.standalone(app.client()?, endpoint, None, None)
}

#[derive(Clone)]
pub(super) struct Application {
    rpc: Arc<Connection<ClientV7>>,
    wire: connection_iroh::Connection,
    runtime: Handle,
}

impl Application {
    pub(super) fn start(
        runtime: &Handle,
        wire: connection_iroh::Connection,
        send: Compression,
    ) -> client_core::Result<Self> {
        let rpc = Connection::<ClientV7>::builder(Iroh::new(wire.clone()))
            .with_compression(send)
            .start_on(runtime.clone())?;
        Ok(Self { rpc: Arc::new(rpc), wire, runtime: runtime.clone() })
    }

    pub(super) fn standalone(
        &self,
        client: rrpc::Client,
        endpoint: Closer,
        hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
        version: Option<String>,
    ) -> Result<client_core::Connection> {
        let owner = Link::new(self.runtime.clone(), self.wire.clone(), endpoint, hub_runs, Some(self.clone()));
        let (connection, ended) =
            client_core::Connection::application(client, version, owner, self.runtime.clone(), self.drain())?;
        self.watch(None, ended);
        Ok(connection)
    }

    pub(super) fn client(&self) -> rrpc::Result<rrpc::Client> {
        self.rpc.client::<ClientToHub>()
    }

    pub(super) fn watch(&self, close_endpoint: Option<Closer>, ended: impl FnOnce(Error) + Send + 'static) {
        let owner = Arc::downgrade(&self.rpc);
        let wire = self.wire.clone();
        // The watcher must report the disconnect even after the last client lets go.
        spawn_owned(&self.runtime, async move {
            let reason = wire.closed().await;
            let error = if not_listed(&reason) { Error::Unauthorized } else { Error::Disconnected };
            if let Some(rpc) = owner.upgrade() {
                rpc.close(error);
            }
            ended(error);
            if let Some(endpoint) = close_endpoint {
                endpoint.close().await;
            }
        })
        .detach();
    }

    pub(super) fn drain(&self) -> impl Fn(&[&str]) -> client_core::Work + Send + Sync + 'static {
        let owner = Arc::downgrade(&self.rpc);
        move |excluded| match owner.upgrade() {
            Some(rpc) => Box::pin(rpc.drain_commands_except(excluded)),
            None => Box::pin(std::future::ready(())),
        }
    }

    pub(super) fn end(&self) {
        self.rpc.close(Error::Disconnected);
    }

    pub(super) fn network(&self) -> Network {
        network(&self.wire)
    }
}

/// The first application calls can start immediately. The host observes the discovery
/// result separately so a credential error reaches the user without delaying those calls.
pub struct PairedV7 {
    pub rpc: Arc<Connection<ClientV7>>,
    pub nearby: tokio::task::JoinHandle<Result<Nearby>>,
}

/// Explicit Client 7 dial without a control stream.
pub fn connect_v7(runtime: &Handle, hub: &PairedHub, key: &ClientKey, route: Route) -> Result<PairedV7> {
    let discovery = Discovery::for_hub(key, &hub.hub_key)?;
    let saved = discovery.read()?;
    let dialed = reach(runtime, hub, key, route, WITHIN, saved.clone())?;
    let wire = dialed.connection().clone();
    let (_, endpoint) = dialed.into_parts();
    discovery.check_current()?;
    let app = Application::start(runtime, wire.clone(), Compression::Zstd)?;
    app.watch(Some(endpoint), |_| {});
    let rpc = app.rpc;
    let nearby = runtime.spawn(discovery.nearby(rpc.client::<ClientToHub>()?, wire, saved));
    Ok(PairedV7 { rpc, nearby })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use protocol::client::v7::ClientToHub;
    use rrpc::{Error, Link, Opening, Pending, Request, Result, Task};

    struct OpeningRead(Instant);

    impl Link for OpeningRead {
        fn enqueue(&self, _: Request) -> Result<Pending<Vec<u8>>> {
            panic!("admission must be a read")
        }

        fn exchange(&self, request: Request) -> Task<'_, Opening> {
            assert_eq!(request.method.name, "Hub.status");
            assert_eq!(request.deadline, Some(self.0));
            Box::pin(async { Err(Error::Unsupported) })
        }
    }

    #[tokio::test]
    async fn the_opening_read_submits_the_dial_deadline() {
        let deadline = Instant::now() + Duration::from_secs(1);
        let client = ClientToHub::client(OpeningRead(deadline));
        assert_eq!(super::admit(&client, deadline).await, Err(Error::Unsupported));
    }
}
