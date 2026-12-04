use std::path::Path;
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
    pub fn connect(socket: &Path, introduction: impl Into<Introduction>) -> Result<Connection> {
        let connection = Connection::open(socket)?;
        connection.hello(introduction.into())?;
        Ok(connection)
    }

    /// Says hello on a connection made with [`Connection::open`] or [`Connection::over`].
    pub fn hello(&self, introduction: Introduction) -> Result<()> {
        self.hello_until(introduction, None)
    }

    /// Says hello as [`Connection::hello`] does, giving up on the connection if the hub's reply hasn't come by `deadline`.
    pub fn hello_until(&self, introduction: Introduction, deadline: Option<Instant>) -> Result<()> {
        let Introduction { client, device } = introduction;
        // Remembered as the device this connection is on, which the hub's records of a conversation name, so what
        // follows them knows which records are this device's. Over iroh the hub takes it to be the device its key
        // proves, which the client names by that key in its hello.
        if let Some(device) = &device {
            let _ = self.inner.device.set(device.id.clone());
        }
        let HelloReply { protocol_version, hub_version } = self.call_until(
            Hello {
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
        let _ = self.inner.hub_version.set(hub_version);
        Ok(())
    }
}
