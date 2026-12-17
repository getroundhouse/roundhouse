use std::time::Instant;

use client_core::{AdminConnection, ClientError, Connection, Ends, HubAdmin, Result, Transport};
use client_endpoint::{Closer, Negotiated};
use protocol::client::admin_v1::{AdminClient, AdminV1, RecoveryV1};
use protocol::client::{ApiError, HubRefusing, HubStatus};
use protocol::versions::Versions;
use rrpc_iroh::Iroh;

use crate::paired::{not_paired, refused_by_key};
use crate::wire::{Link, block_on, runtime, wire};

/// Keep the connection and its endpoint together until the selected protocol takes ownership.
pub struct Channel {
    negotiated: Negotiated,
    endpoint: Closer,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
}

impl Channel {
    pub fn new(
        negotiated: Negotiated,
        endpoint: Closer,
        hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    ) -> Self {
        Self { negotiated, endpoint, hub_runs }
    }

    /// Only a version mismatch needs an extra round trip to learn which side is older.
    pub fn application(self, deadline: Option<Instant>) -> Result<Transport> {
        match self.negotiated {
            // Goes at client protocol 7. Applications on 6 open a control stream. Keep the legacy admin path below.
            Negotiated::Client(dialed) => Ok(wire(dialed, self.endpoint, self.hub_runs)),
            Negotiated::Admin(connection) => {
                let link = Link::new(connection, self.endpoint, self.hub_runs);
                let status = Recovery::new(link, deadline)?.inspect()?;
                let speaks = Versions::from_hello(status.protocol_version, status.oldest_protocol_version);
                let message = format!("Hub {} speaks {speaks}, which this client doesn't support.", status.hub_version);
                Err(ApiError::versions_differ(message, HubRefusing { version: status.hub_version, speaks }).into())
            }
        }
    }

    pub fn admin(self) -> Result<HubAdmin> {
        match self.negotiated {
            Negotiated::Client(dialed) => {
                let transport = wire(dialed, self.endpoint, self.hub_runs);
                Connection::over(transport).map(HubAdmin::over)
            }
            Negotiated::Admin(connection) => {
                let link = Link::new(connection, self.endpoint, self.hub_runs);
                Ok(HubAdmin::over(Recovery::new(link, None)?))
            }
        }
    }
}

struct Recovery {
    client: AdminClient,
    _connection: rrpc_runtime::Connection<RecoveryV1>,
    link: Link,
}

impl Recovery {
    fn new(link: Link, deadline: Option<Instant>) -> Result<Self> {
        // The caller may have no runtime, or one that ends before the next admin request.
        let connection = rrpc_runtime::Connection::<RecoveryV1>::builder(Iroh::new(link.connection.clone()))
            .start_on(runtime()?.handle().clone())?;
        let client = connection.client::<AdminV1>()?;
        let client = if let Some(deadline) = deadline { client.until(deadline) } else { client };
        Ok(Self { client: AdminClient::new(client), _connection: connection, link })
    }

    fn failure(&self, error: ClientError) -> ClientError {
        if !matches!(error, ClientError::Disconnected) {
            return error;
        }
        if refused_by_key(&self.link.connection) {
            return not_paired();
        }
        // A local caller can check the process lock. Losing a relay alone cannot confirm a remote stop.
        if !self.link.on_this_machine() {
            return ApiError::new(
                protocol::client::ErrorCode::Unavailable,
                "The connection closed before the hub confirmed the request.",
            )
            .into();
        }
        error
    }
}

impl AdminConnection for Recovery {
    fn inspect(&self) -> Result<HubStatus> {
        block_on(self.client.inspect().into_future())?.map_err(|e| self.failure(e.into()))
    }

    fn request_restart(&self) -> Result<()> {
        block_on(self.client.restart().into_future())?.map_err(|e| self.failure(e.into()))
    }

    fn request_shutdown(&self) -> Result<()> {
        block_on(self.client.shutdown().into_future())?.map_err(|e| self.failure(e.into()))
    }

    fn is_disconnected(&self) -> bool {
        self.link.connection.close_reason().is_some()
    }

    fn hub_has_gone(&self, deadline: Instant) -> bool {
        self.link.hub_has_gone(deadline)
    }
}
