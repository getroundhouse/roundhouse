use std::sync::Arc;

use protocol::client::HubNotice;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
#[cfg(test)]
use tokio::sync::broadcast::error::TryRecvError;

/// Every level's notices. What a subscription is sent is filtered by its level where it's sent.
pub(crate) struct Notices(pub(super) broadcast::Receiver<Arc<HubNotice>>);

impl Notices {
    pub(crate) async fn recv(&mut self) -> Result<Arc<HubNotice>, RecvError> {
        self.0.recv().await
    }

    #[cfg(test)]
    pub(crate) fn try_recv(&mut self) -> Result<Arc<HubNotice>, TryRecvError> {
        self.0.try_recv()
    }
}

#[cfg(test)]
impl From<broadcast::Receiver<Arc<HubNotice>>> for Notices {
    fn from(receiver: broadcast::Receiver<Arc<HubNotice>>) -> Self {
        Self(receiver)
    }
}
