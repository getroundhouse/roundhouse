use std::time::Instant;

use client_core::{AdminConnection, ClientError, Connection, Ends, HubAdmin, Result, Transport};
use client_endpoint::{Closer, Negotiated};
use protocol::client::admin_v1::{AdminClient, AdminV1, FRAME_BYTES};
use protocol::client::{ApiError, HubRefusing, HubStatus};
use protocol::versions::Versions;
use rrpc_runtime::{Limits, Session};

use crate::paired::{not_paired, refused_by_key};
use crate::wire::{Link, block_on, wire};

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
            Negotiated::Client(dialed) => Ok(wire(dialed, self.endpoint, self.hub_runs)),
            Negotiated::Admin(connection) => {
                let link = Link::new(connection, self.endpoint, self.hub_runs);
                let status = Recovery::new(link, deadline).inspect()?;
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
                Ok(HubAdmin::over(Recovery::new(link, None)))
            }
        }
    }
}

struct Recovery {
    client: AdminClient,
    link: Link,
}

impl Recovery {
    fn new(link: Link, deadline: Option<Instant>) -> Self {
        let limits = Limits { frame_bytes: FRAME_BYTES, ..Limits::default() };
        let session = Session::new(rrpc_iroh::Iroh::new(link.connection.clone()), limits);
        let client = AdminV1::client(session);
        let client = if let Some(deadline) = deadline { client.until(deadline) } else { client };
        Self { client: AdminClient::new(client), link }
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
