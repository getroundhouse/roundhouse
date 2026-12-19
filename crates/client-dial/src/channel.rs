use std::time::Instant;

use client_core::{ClientError, Connection, ControlConnection, Introduction, Result, Transport};
use client_endpoint::{Closer, Negotiated, Selected, not_listed};
use rrpc_runtime::Compression;

use crate::paired::{not_paired, refused_by_key, refused_or_unreached};
use crate::wire::{block_on, schedule};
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
            let connection = Connection::over(self.control()?)?;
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
        let transport = self.transport(Some(app.clone()))?;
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

    pub fn control(self) -> Result<Transport> {
        self.transport(None)
    }

    fn transport(self, application: Option<v7::Application>) -> Result<Transport> {
        match self.negotiated {
            Selected::Application { .. } => Err(rrpc::Error::Incompatible.into()),
            Selected::Client(dialed) => Ok(wire::with_application(dialed, self.endpoint, self.hub_runs, application)),
        }
    }
}
