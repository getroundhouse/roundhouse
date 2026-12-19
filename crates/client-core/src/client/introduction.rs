use std::time::Instant;

use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, Hello, HelloReply, HubRefusing};
use protocol::model::ClientDevice;
use protocol::versions::Versions;

use super::{Connection, Result};

/// The caller's connection requirements and what to say if the connection needs Hello.
/// The device ID comes from the authenticated key. The CLI supplies no device name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Introduction {
    pub client: String,
    pub device_name: Option<String>,
    /// Used locally by the dialer. Never sent in Hello.
    pub control: ControlConnection,
}

/// Goes at client protocol 7 when every caller can use the application connection alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlConnection {
    /// Keep a control connection for JSON operations even after negotiating 7.
    Required,
    /// Use control only when negotiation selects the earlier protocol.
    OnlyOnSix,
}

impl Introduction {
    pub fn on(client: impl Into<String>, device_name: impl Into<String>) -> Self {
        Self { client: client.into(), device_name: Some(device_name.into()), control: ControlConnection::Required }
    }
}

impl From<&str> for Introduction {
    fn from(client: &str) -> Self {
        Self { client: client.to_string(), device_name: None, control: ControlConnection::Required }
    }
}

// Goes at client protocol 7. Clients on 6 must start with Hello. Keep the device ID from the admitted key.
impl Connection {
    /// Introduce this client before making requests on a control stream.
    pub fn hello(&self, introduction: Introduction) -> Result<()> {
        self.hello_until(introduction, None)
    }

    /// Says hello as [`Connection::hello`] does, giving up on the connection if the hub's reply hasn't come by
    /// `deadline`.
    pub fn hello_until(&self, introduction: Introduction, deadline: Option<Instant>) -> Result<()> {
        let Introduction { client, device_name, .. } = introduction;
        let device = self.closer.client_key().zip(device_name).map(|(key, name)| ClientDevice { id: key.into(), name });
        // Remembered as the device this connection is on, which the hub's records of a conversation name, so what
        // follows them knows which records are this device's.
        let companion = self.application_client().is_some();
        if !companion && let Some(device) = &device {
            let _ = self.inner.control_device.set(device.id.clone());
        }
        let HelloReply { client_7_companion, durable_retries_v1, streams, protocol_version, hub_version } = self
            .call_until(
                Hello {
                    client_7_companion: companion,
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
        if companion && !client_7_companion {
            return Err(rrpc::Error::Incompatible.into());
        }
        if durable_retries_v1 {
            let _ = self.inner.durable.set(());
        }
        if streams && let Some(transport) = self.closer.streams() {
            let inner = std::sync::Arc::downgrade(&self.inner);
            transport.follow(Box::new(move |frame| {
                inner.upgrade().is_some_and(|inner| super::frames::feed(&inner, frame))
            }))?;
            let _ = self.inner.streams.set(());
        }
        let _ = self.inner.hub_version.set(hub_version);
        Ok(())
    }
}
