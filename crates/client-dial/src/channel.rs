use std::time::Instant;

use client_core::{
    AdminConnection, ClientError, Connection, ControlConnection, Ends, HubAdmin, Introduction, Result, Transport,
};
use client_endpoint::{Closer, Negotiated, Selected, not_listed};
use protocol::client::admin_v1::{AdminClient, AdminV1, RecoveryV1};
use protocol::client::{ApiError, HubRefusing, HubStatus};
use protocol::versions::Versions;
use rrpc_iroh::Iroh;
use rrpc_runtime::Compression;

use crate::paired::{not_paired, refused_by_key, refused_or_unreached};
use crate::wire::{Link, block_on, runtime, schedule};
use crate::{v7, wire};

/// Keep the connection and its endpoint together until the selected protocol takes ownership.
pub struct Channel {
    negotiated: Selected,
    endpoint: Closer,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
}

impl Channel {
    pub fn new(negotiated: Negotiated, hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>) -> Self {
        let (negotiated, endpoint) = negotiated.into_parts();
        Self { negotiated, endpoint, hub_runs }
    }

    /// Admit 7 with a status read before opening any required control stream.
    pub fn connect(self, introduction: Introduction, deadline: Instant) -> Result<Connection> {
        // Admission can fail before a Link owns the endpoint. Give the last endpoint time to
        // deliver the close, even when nothing else holds it after this dial.
        let endpoint = self.endpoint.clone();
        self.open(introduction, deadline).inspect_err(|_| wire::close(endpoint))
    }

    fn open(mut self, introduction: Introduction, deadline: Instant) -> Result<Connection> {
        let Selected::Application { connection: wire, address } = self.negotiated else {
            let control = self.negotiated.connection().clone();
            let connection = Connection::over(self.control(Some(deadline))?)?;
            connection
                .hello_until(introduction, Some(deadline))
                .map_err(|e| if refused_by_key(&control) { not_paired() } else { e })?;
            return Ok(connection);
        };
        let send = if self.hub_runs.is_some() { Compression::Plain } else { Compression::Zstd };
        let app = v7::Application::start(wire.clone(), send)?;
        let client = app.client()?;
        let version = block_on(v7::admit(&client, deadline))?.map_err(|error| {
            if error == rrpc::Error::Disconnected && refused_by_key(&wire) { not_paired() } else { error.into() }
        })?;

        if introduction.control == ControlConnection::OnlyOnSix {
            let connection = app.standalone(client, self.endpoint, self.hub_runs, Some(version))?;
            if let Some(reason) = wire.close_reason() {
                return Err(if not_listed(&reason) { not_paired() } else { ClientError::Disconnected });
            }
            return Ok(connection);
        }

        // Goes at client protocol 7. A client still needs the 6 records feed before it can be ready.
        self.negotiated = block_on(async {
            tokio::select! {
                biased;
                reason = wire.closed() => Err(if not_listed(&reason) { not_paired() } else { ClientError::Disconnected }),
                result = tokio::time::timeout_at(deadline.into(), self.endpoint.companion(&address)) => {
                    result.map_err(|_| rrpc::Error::Timeout)?.map_err(refused_or_unreached)
                }
            }
        })??;
        let control = self.negotiated.connection().clone();
        if control.remote_id() != wire.remote_id() {
            return Err(not_paired());
        }
        let transport = self.transport(Some(deadline), Some(app.clone()))?;
        let (connection, ended) = Connection::with_control(client, transport, schedule)?;
        app.watch(None, ended)?;
        let hello = connection.hello_until(introduction, Some(deadline));
        let primary = wire.close_reason();
        let secondary = control.close_reason();
        if primary.as_ref().is_some_and(not_listed) || secondary.as_ref().is_some_and(not_listed) {
            return Err(not_paired());
        }
        hello?;
        if connection.hub_version() != version
            || connection.is_disconnected()
            || primary.is_some()
            || secondary.is_some()
        {
            return Err(ClientError::Disconnected);
        }
        Ok(connection)
    }

    pub fn control(self, deadline: Option<Instant>) -> Result<Transport> {
        self.transport(deadline, None)
    }

    fn transport(self, deadline: Option<Instant>, application: Option<v7::Application>) -> Result<Transport> {
        match self.negotiated {
            Selected::Application { .. } => Err(rrpc::Error::Incompatible.into()),
            // Goes at client protocol 7. Applications on 6 open a control stream. Keep the legacy admin path below.
            Selected::Client(dialed) => Ok(wire::with_application(dialed, self.endpoint, self.hub_runs, application)),
            Selected::Admin(connection) => {
                let link = Link::new(connection, self.endpoint, self.hub_runs, None);
                let status = Recovery::new(link, deadline)?.inspect()?;
                let speaks = Versions::from_hello(status.protocol_version, status.oldest_protocol_version);
                let message = format!("Hub {} speaks {speaks}, which this client doesn't support.", status.hub_version);
                Err(ApiError::versions_differ(message, HubRefusing { version: status.hub_version, speaks }).into())
            }
        }
    }

    pub fn admin(self) -> Result<HubAdmin> {
        match self.negotiated {
            Selected::Application { .. } => Err(rrpc::Error::Incompatible.into()),
            Selected::Client(dialed) => {
                let transport = wire(dialed, self.endpoint, self.hub_runs);
                Connection::over(transport).map(HubAdmin::over)
            }
            Selected::Admin(connection) => {
                let link = Link::new(connection, self.endpoint, self.hub_runs, None);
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
