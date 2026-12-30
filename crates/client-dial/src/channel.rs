use std::time::Instant;

use client_core::{Connection, ControlConnection, Introduction, Result, Transport};
use client_endpoint::{Closer, Negotiated, Selected, not_listed};
use rrpc_runtime::Compression;
use tokio::runtime::Handle;

use crate::paired::{not_paired, refused_by_key, refused_or_unreached};
use crate::{block_on, v7, wire};

/// Keep the connection and its endpoint together until the selected protocol takes ownership.
pub struct Channel {
    negotiated: Selected,
    endpoint: Closer,
    runtime: Handle,
    hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>,
}

impl Channel {
    pub fn new(negotiated: Negotiated, runtime: Handle, hub_runs: Option<Box<dyn Fn() -> bool + Send + Sync>>) -> Self {
        let (negotiated, endpoint) = negotiated.into_parts();
        Self { negotiated, endpoint, runtime, hub_runs }
    }

    /// Admit 7 with a status read before opening any required control stream. A hub that's still starting is waited
    /// for, however long past `deadline` that takes.
    pub fn connect(self, introduction: Introduction, deadline: Instant) -> Result<Connection> {
        // Admission can fail before a Link owns the endpoint. Give the last endpoint time to
        // deliver the close, even when nothing else holds it after this dial.
        let (endpoint, runtime) = (self.endpoint.clone(), self.runtime.clone());
        self.open(introduction, deadline).inspect_err(|_| wire::close(&runtime, endpoint))
    }

    fn open(self, introduction: Introduction, deadline: Instant) -> Result<Connection> {
        let Selected::Application { connection: wire, companion } = self.negotiated else {
            return Err(rrpc::Error::Incompatible.into());
        };
        let send = if self.hub_runs.is_some() { Compression::Plain } else { Compression::Zstd };
        let serves = introduction.serves.as_ref().map(|serves| serves.on(self.endpoint.key().into()));
        let app = v7::Application::start(&self.runtime, wire.clone(), send, serves)?;
        let channel = app.channel();
        let gone = |reason: &_| if not_listed(reason) { not_paired() } else { rrpc::Error::Disconnected.into() };
        let admitted = block_on(&self.runtime, async {
            tokio::select! {
                biased;
                admitted = v7::admit(&channel, introduction.starting.as_ref(), deadline) => admitted,
                // Nothing else ends the calls when the connection does until `app` is watched, once it's admitted.
                reason = wire.closed() => Err(gone(&reason)),
            }
        })?;
        let (status, deadline) = admitted.map_err(|error| {
            if error.is_disconnected() && refused_by_key(&self.runtime, &wire) { not_paired() } else { error }
        })?;
        let version = status.reading.hub_version;

        if introduction.control == ControlConnection::Omit {
            let connection = app.standalone(channel, self.endpoint, self.hub_runs, Some(version))?;
            if let Some(reason) = wire.close_reason() {
                return Err(gone(&reason));
            }
            return Ok(connection);
        }

        // The records feed uses the JSON companion, which shares this dial's deadline.
        let companion = block_on(&self.runtime, async {
            tokio::select! {
                biased;
                reason = wire.closed() => Err(gone(&reason)),
                result = tokio::time::timeout_at(deadline.into(), companion.dial()) => {
                    result.map_err(|_| rrpc::Error::Timeout)?.map_err(refused_or_unreached)
                }
            }
        })??;
        let control = companion.connection.clone();
        if control.remote_id() != wire.remote_id() {
            return Err(not_paired());
        }
        let transport =
            wire::with_application(&self.runtime, companion, self.endpoint, self.hub_runs, Some(app.clone()));
        let (connection, ended) = Connection::with_control(channel, transport, self.runtime.clone())?;
        app.watch(None, ended);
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
            return Err(rrpc::Error::Disconnected.into());
        }
        Ok(connection)
    }

    pub fn control(self) -> Result<Transport> {
        match self.negotiated {
            Selected::Application { .. } => Err(rrpc::Error::Incompatible.into()),
            Selected::Client(dialed) => Ok(wire::wire(&self.runtime, dialed, self.endpoint, self.hub_runs)),
        }
    }
}
