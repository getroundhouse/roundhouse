use std::sync::Arc;

use protocol::model::{RunId, SessionId};
use protocol::worker::agent_calls::AgentCallsClient;
use protocol::worker::aws::WorkloadIdentityClient;
use protocol::worker::computer::{ComputerClient, Permission};
use rrpc::Error;

#[cfg(any(test, feature = "testing"))]
use super::stopping::Shutdown;

/// Each clone stays on the connection that issued it, including across a redial.
#[derive(Clone)]
pub struct HubLinkV7 {
    pub(crate) calls: AgentCallsClient,
    computer: ComputerClient,
    pub(crate) workloads: WorkloadIdentityClient,
    current: Arc<dyn Fn() -> bool + Send + Sync>,
    #[cfg(any(test, feature = "testing"))]
    stop: Option<Arc<Shutdown>>,
}

impl HubLinkV7 {
    /// `current` says whether the connection is still open, with the hub not having asked the worker to stop.
    pub(crate) fn new(hub: rrpc::Client, current: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            calls: AgentCallsClient::new(hub.clone()),
            computer: ComputerClient::new(hub.clone()),
            workloads: WorkloadIdentityClient::new(hub),
            current: Arc::new(current),
            #[cfg(any(test, feature = "testing"))]
            stop: None,
        }
    }

    /// Pass the run that originated the action. A session token alone can outlive that run.
    pub async fn computer_permission(&self, chat: SessionId, run: RunId) -> rrpc::Result<Permission> {
        if !self.is_current() {
            return Err(Error::Disconnected);
        }
        self.computer.allowed(chat, run).await
    }

    pub(crate) fn is_current(&self) -> bool {
        (self.current)()
    }
}

#[cfg(any(test, feature = "testing"))]
impl HubLinkV7 {
    pub(super) fn dialed_with(self, stop: Arc<Shutdown>) -> Self {
        Self { stop: Some(stop), ..self }
    }

    /// Cut the connection after binding so the hub has no reply to persist.
    ///
    /// # Panics
    ///
    /// If the worker didn't dial this link.
    pub fn disconnect_before_listen_reply(&self) -> tokio::sync::oneshot::Receiver<u16> {
        let (send, served) = tokio::sync::oneshot::channel();
        *self.dialed().close_at_listen.lock() = Some(send);
        served
    }

    /// A caller dropping its future could race the request itself. Cut this wire at the latch instead.
    ///
    /// # Panics
    ///
    /// If the worker didn't dial this link.
    pub fn disconnect_before_shutdown_reply(&self) {
        self.dialed().close_at_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn dialed(&self) -> &Shutdown {
        self.stop.as_deref().unwrap_or_else(|| panic!("the worker didn't dial this link"))
    }
}
