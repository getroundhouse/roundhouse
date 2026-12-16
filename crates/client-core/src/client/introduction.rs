use std::time::Instant;

use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, Hello, HelloReply, HubRefusing};
use protocol::model::ClientDevice;
use protocol::versions::Versions;

use super::{Connection, Result};

/// What a client says of itself in its hello. The command line and tests give only a name, which says no device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Introduction {
    pub client: String,
    pub device: Option<ClientDevice>,
}

impl Introduction {
    pub fn on(client: impl Into<String>, device: ClientDevice) -> Self {
        Self { client: client.into(), device: Some(device) }
    }
}

impl From<&str> for Introduction {
    fn from(client: &str) -> Self {
        Self { client: client.to_string(), device: None }
    }
}

impl Connection {
    /// Says hello on a connection made with [`Connection::over`], before which a hub only answers a little on it, as
    /// [`HubAdmin`](super::HubAdmin) says.
    pub fn hello(&self, introduction: Introduction) -> Result<()> {
        self.hello_until(introduction, None)
    }

    /// Says hello as [`Connection::hello`] does, giving up on the connection if the hub's reply hasn't come by
    /// `deadline`.
    pub fn hello_until(&self, introduction: Introduction, deadline: Option<Instant>) -> Result<()> {
        let Introduction { client, device } = introduction;
        // Remembered as the device this connection is on, which the hub's records of a conversation name, so what
        // follows them knows which records are this device's. Over iroh the hub takes it to be the device its key
        // proves, which the client names by that key in its hello.
        if let Some(device) = &device {
            let _ = self.inner.device.set(device.id.clone());
        }
        let projects = self.closer.streams().and_then(super::Streams::projects);
        let HelloReply { rrpc_projects_v1, durable_retries_v1, streams, protocol_version, hub_version } = self
            .call_until(
                Hello {
                    rrpc_projects_v1: projects.is_some(),
                    durable_retries_v1: true,
                    streams: self.closer.streams().is_some(),
                    protocol_version: CLIENT_PROTOCOL_VERSION,
                    client,
                    // A client speaks only its own version, and a hub the one before its version as well after a break.
                    oldest_protocol_version: Some(CLIENT_PROTOCOL_VERSION),
                    device,
                },
                deadline,
            )?;
        if protocol_version != CLIENT_PROTOCOL_VERSION {
            let message =
                format!("the hub chose protocol {protocol_version}, and this client speaks {CLIENT_PROTOCOL_VERSION}");
            let hub = HubRefusing { version: hub_version, speaks: Versions::only(protocol_version) };
            return Err(ApiError::versions_differ(message, hub).into());
        }
        // Goes at client protocol 7 if it requires operation IDs. An older hub can ignore the offer.
        if durable_retries_v1 {
            let _ = self.inner.durable.set(());
        }
        // Goes at client protocol 7 if it requires streams on iroh. A hub on 6 can ignore the offer.
        if streams && let Some(transport) = self.closer.streams() {
            let inner = std::sync::Arc::downgrade(&self.inner);
            transport.follow(Box::new(move |frame| {
                inner.upgrade().is_some_and(|inner| super::frames::feed(&inner, frame))
            }))?;
            let _ = self.inner.streams.set(());
            if rrpc_projects_v1
                && durable_retries_v1
                && let Some(projects) = projects
            {
                let _ = self.inner.projects.set(projects);
            }
        }
        let _ = self.inner.hub_version.set(hub_version);
        Ok(())
    }
}
