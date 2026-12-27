use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::v7::HubToClient;
use protocol::computer::{AccessId, ComputerAccessClient, Offer};
use protocol::model::DeviceId;
use rrpc::Error;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::answering::Answering;
use crate::Commands;

/// Before telling the hub again after it couldn't be told.
const AGAIN: Duration = Duration::from_secs(5);

/// What one hub can do on this computer: nothing, until the person here allows it. It outlives each connection to that
/// hub, so a command can finish and its result be collected after a disconnect.
#[derive(Clone)]
pub struct Host(pub(super) Arc<Inner>);

pub(super) struct Inner {
    pub(super) access: watch::Sender<Option<AccessId>>,
    pub(super) commands: Commands,
    advertising: Mutex<Option<AbortHandle>>,
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host").field("offer", &self.offer()).finish_non_exhaustive()
    }
}

impl Host {
    pub fn new(commands: Commands) -> Self {
        Self(Arc::new(Inner { access: watch::Sender::new(None), commands, advertising: Mutex::default() }))
    }

    /// Only the person at this computer decides this. Taking access away, or giving it anew, ends everything the hub
    /// started under what it had.
    pub fn allow(&self, access: Option<AccessId>) {
        self.0.access.send_if_modified(|now| {
            if *now == access {
                return false;
            }
            // Registration reads this same switch. Cancel every job admitted under the old access before
            // allowing any under the new one.
            if now.is_some() {
                self.0.commands.jobs().cancel_all();
            }
            *now = access;
            true
        });
    }

    /// What this computer lets the hub ask of it now.
    pub fn offer(&self) -> Option<Offer> {
        let access = self.0.access.borrow().clone()?;
        Some(Offer { access })
    }

    /// Makes what answers the hub's calls over a connection that has proved this computer is `device`.
    pub fn answering(&self, device: DeviceId) -> rrpc::Router {
        HubToClient::server(Answering::new(self.clone(), device))
    }

    /// Tells the hub what it can ask for over a new connection, and again each time that changes. Every connection
    /// needs it, since an offer lasts only as long as the connection it was made on.
    pub fn advertise(&self, runtime: &Handle, hub: ComputerAccessClient) {
        let host = self.clone();
        // It ends once the hub can't be told, or as the next connection takes this one's place.
        let telling = runtime.spawn(async move { host.keep_told(&hub).await });
        if let Some(before) = self.0.advertising.lock().replace(telling.abort_handle()) {
            before.abort();
        }
    }

    async fn keep_told(&self, hub: &ComputerAccessClient) {
        let mut changes = self.0.access.subscribe();
        loop {
            changes.mark_unchanged();
            match hub.advertise(self.offer()).await {
                Ok(Ok(())) => {
                    if changes.changed().await.is_err() {
                        return;
                    }
                }
                // The hub is from before computer access, or the connection has ended.
                Err(Error::Unsupported | Error::Disconnected | Error::Unauthorized) => return,
                Ok(Err(_)) | Err(_) => {
                    let _ = tokio::time::timeout(AGAIN, changes.changed()).await;
                }
            }
        }
    }
}
