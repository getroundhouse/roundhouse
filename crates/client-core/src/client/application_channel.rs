//! The wire a connection's rRPC calls go out on, with what its hub said of itself as it opened.

use protocol::client::hub::{HubClient, HubStatus};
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
    pub(super) takes_workspace_ids: bool,
    #[cfg(any(test, feature = "testing"))]
    pub(super) drain: Option<Drain>,
}

impl ApplicationChannel {
    pub fn new(channel: Channel) -> Self {
        Self {
            client: Client::new(protocol::client::v7::ClientToHub::spec(), channel.clone()),
            channel,
            takes_workspace_ids: false,
            #[cfg(any(test, feature = "testing"))]
            drain: None,
        }
    }

    pub fn status(&self) -> Read<HubStatus, HubStatus> {
        HubClient::new(self.client.clone()).status()
    }

    /// Keeps what the opening read of [`Self::status`] said this hub does. Until then it counts as an older one.
    #[must_use]
    pub fn admitted(mut self, status: &HubStatus) -> Self {
        self.takes_workspace_ids = status.takes_workspace_ids;
        self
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
