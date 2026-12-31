//! The wire a connection's rRPC calls go out on.

use protocol::client::hub::{HubClient, HubStatus};
use protocol::client::startup::{HubStartupClient, Startup};
use rrpc::{Client, Error, Read};
use rrpc_runtime::Channel;
#[cfg(any(test, feature = "testing"))]
use rrpc_views::Work;

#[cfg(any(test, feature = "testing"))]
type Drain = Box<dyn Fn(&[&str]) -> Work + Send + Sync>;

/// Startup and connection-specific calls stay on this wire even when the hub reconnects.
pub struct ApplicationChannel {
    pub(super) channel: Channel,
    pub(super) client: Client,
    #[cfg(any(test, feature = "testing"))]
    pub(super) drain: Option<Drain>,
}

impl ApplicationChannel {
    pub fn new(channel: Channel) -> Self {
        Self {
            client: Client::new(protocol::client::v7::ClientToHub::spec(), channel.clone()),
            channel,
            #[cfg(any(test, feature = "testing"))]
            drain: None,
        }
    }

    pub fn status(&self) -> Read<HubStatus, HubStatus> {
        HubClient::new(self.client.clone()).status()
    }

    pub fn startup(&self) -> Read<Startup, Startup> {
        HubStartupClient::new(self.client.clone()).current()
    }

    /// An in-memory adapter admits commands on its own channel.
    #[cfg(any(test, feature = "testing"))]
    pub fn with_drain(client: Client, drain: impl Fn(&[&str]) -> Work + Send + Sync + 'static) -> Self {
        let mut rpc = Self::new(client.into());
        rpc.drain = Some(Box::new(drain));
        rpc
    }
}

impl Drop for ApplicationChannel {
    fn drop(&mut self) {
        self.channel.end(Error::Disconnected);
    }
}
