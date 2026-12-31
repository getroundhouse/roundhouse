use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use protocol::client::startup::Startup;
use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, Hello, HelloReply, HubRefusing};
use protocol::model::{ClientDevice, DeviceId};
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
    /// Answers the hub's own calls. Without it the hub can't make any.
    pub serves: Option<Serves>,
    /// Told how the start goes of a hub that can't be used yet. Connecting waits for it either way.
    pub starting: Option<HearsStart>,
}

/// Makes what answers the hub's calls over one connection, given the device that connection proves this client is.
#[derive(Clone)]
pub struct Serves(Arc<dyn Fn(DeviceId) -> rrpc::Router + Send + Sync>);

impl Serves {
    pub fn new(answers: impl Fn(DeviceId) -> rrpc::Router + Send + Sync + 'static) -> Self {
        Self(Arc::new(answers))
    }

    pub fn on(&self, device: DeviceId) -> rrpc::Router {
        (self.0)(device)
    }
}

impl fmt::Debug for Serves {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Serves(..)")
    }
}

impl PartialEq for Serves {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Serves {}

/// Hears each step of a hub's start while a client that has reached it waits. A hub that's ready says nothing.
#[derive(Clone)]
pub struct HearsStart(Arc<dyn Fn(&Startup) + Send + Sync>);

impl HearsStart {
    pub fn new(hears: impl Fn(&Startup) + Send + Sync + 'static) -> Self {
        Self(Arc::new(hears))
    }

    pub fn hear(&self, step: &Startup) {
        (self.0)(step);
    }
}

impl fmt::Debug for HearsStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HearsStart(..)")
    }
}

impl PartialEq for HearsStart {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HearsStart {}

/// Whether this caller also needs the JSON companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlConnection {
    /// Open the companion for the records feed or other JSON calls.
    Required,
    /// Use the application connection alone.
    Omit,
}

impl Introduction {
    pub fn on(client: impl Into<String>, device_name: impl Into<String>) -> Self {
        Self {
            client: client.into(),
            device_name: Some(device_name.into()),
            control: ControlConnection::Required,
            serves: None,
            starting: None,
        }
    }

    #[must_use]
    pub fn serving(self, serves: Option<Serves>) -> Self {
        Self { serves, ..self }
    }

    #[must_use]
    pub fn hearing_start(self, hears: impl Fn(&Startup) + Send + Sync + 'static) -> Self {
        Self { starting: Some(HearsStart::new(hears)), ..self }
    }
}

impl From<&str> for Introduction {
    fn from(client: &str) -> Self {
        Self {
            client: client.to_string(),
            device_name: None,
            control: ControlConnection::Required,
            serves: None,
            starting: None,
        }
    }
}

// The JSON companion still uses Hello. Keep the device ID from the admitted key.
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
        let companion = self.has_application();
        if !companion && let Some(device) = &device {
            let _ = self.inner.control_device.set(device.id.clone());
        }
        let HelloReply {
            comment_ranges,
            client_7_companion,
            durable_retries_v1,
            streams,
            protocol_version,
            hub_version,
        } = self.call_until(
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
        if comment_ranges {
            let _ = self.inner.comment_ranges.set(());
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
