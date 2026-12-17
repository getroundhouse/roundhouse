//! Ticket admission grants a control link. Only a reconciled live run on this exact link can ask for
//! computer access. These links never enter the pool that can launch agents or deliver input.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use connection_iroh::{Connection, remote_key};
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, WorkerTicket};
use protocol::model::{InstanceId, ProviderName, RunId, SessionId};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::computer::{Computer, Permission};
use protocol::worker::connection::{StopOutcome, WorkerClient};
use protocol::worker::v7::{HubToWorker, RPC_TIMEOUT, WorkerToHub, WorkerV7};
use rrpc::{Context, Error, HandlerResult};
use rrpc_iroh::Iroh;

use super::Hub;
use crate::store::WorkerScope;
use crate::worker_link::WorkerLinkId;

// Remember the last generation even after its connection closes. An earlier dial can still be
// waiting to present its ticket. Only admitted instances get an entry, cleared when the hub leaves.
struct Generation {
    id: WorkerLinkId,
    wire: Option<Connection>,
}

#[derive(Default)]
pub(super) struct Links(Mutex<HashMap<InstanceId, Generation>>);

impl Links {
    pub(super) fn disconnect(&self) {
        let links = std::mem::take(&mut *self.0.lock());
        for wire in links.into_values().filter_map(|last| last.wire) {
            wire.close(0u32.into(), b"hub leaving");
        }
    }
}

#[cfg(any(test, feature = "testing"))]
type Pause = (tokio::sync::oneshot::Sender<bool>, tokio::sync::oneshot::Receiver<()>);

struct Peer {
    hub: Arc<Hub>,
    instance: InstanceId,
    key: String,
    id: WorkerLinkId,
    #[cfg(any(test, feature = "testing"))]
    pause: Mutex<Option<Pause>>,
}

pub struct WorkerLinkV7 {
    peer: Arc<Peer>,
    rpc: rrpc_runtime::Connection<WorkerV7>,
}

impl Hub {
    pub async fn worker_ticket_v7(&self, instance: &InstanceId, address: HubAddress) -> Result<WorkerTicket, ApiError> {
        self.incoming.workers().ticket(instance, address).await
    }

    /// Accept only on the explicit Worker 7 listener. No application handler sees an unadmitted stream.
    pub async fn admit_worker_v7(self: &Arc<Self>, wire: Connection) -> Result<Option<WorkerLinkV7>, ApiError> {
        if wire.side().is_client() || wire.alpn() != WorkerV7::ALPN {
            return Err(ApiError::new(ErrorCode::VersionMismatch, "expected Worker 7"));
        }
        let id = WorkerLinkId::next();
        let hub = self.clone();
        let admitted = self
            .incoming
            .workers()
            .authorize(&wire, &self.shutting_down, move |store, secret, key, deadline| {
                let mut previous = None;
                let links = &hub.worker_v7.0;
                let admitted = store.admit_worker_if(
                    secret,
                    key,
                    deadline,
                    |instance| {
                        !hub.shutting_down.load(Ordering::SeqCst)
                            && links.lock().get(instance).is_none_or(|last| last.id < id)
                    },
                    |instance| {
                        let generation = Generation { id, wire: None };
                        previous = links.lock().insert(instance.clone(), generation).and_then(|last| last.wire);
                    },
                )?;
                if let Some(old) = previous {
                    old.close(0u32.into(), b"worker dialed again");
                }
                Ok(admitted)
            })
            .await?;
        let Some((instance, _, _)) = admitted else { return Ok(None) };
        let peer = Arc::new(Peer {
            hub: self.clone(),
            instance,
            key: remote_key(&wire),
            id,
            #[cfg(any(test, feature = "testing"))]
            pause: Mutex::default(),
        });
        let mut links = self.worker_v7.0.lock();
        // A newer dial may have committed while this one was sending its reply.
        let Some(last) = links.get_mut(&peer.instance).filter(|last| {
            last.id == id && !self.shutting_down.load(Ordering::SeqCst) && wire.close_reason().is_none()
        }) else {
            drop(links);
            wire.close(0u32.into(), b"worker link no longer current");
            return Ok(None);
        };
        let rpc = rrpc_runtime::Connection::<WorkerV7>::builder(Iroh::new(wire.clone()))
            .serve(WorkerToHub::server(Service(peer.clone())))
            .start()
            .map_err(|e| ApiError::new(ErrorCode::Worker, e.to_string()))?;
        last.wire = Some(wire);
        Ok(Some(WorkerLinkV7 { peer, rpc }))
    }
}

impl Peer {
    async fn current(&self, deadline: Instant, chat: Option<SessionId>) -> rrpc::Result<(ProviderName, WorkerScope)> {
        let (instance, key) = (self.instance.clone(), self.key.clone());
        let scope = self.hub.blocking(move |store| store.worker_scope(&instance, &key, chat.as_ref()));
        let scope = tokio::time::timeout_at(deadline.into(), scope)
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|_| Error::Internal)?
            .ok_or(Error::Unauthorized)?;
        let links = self.hub.worker_v7.0.lock();
        let Some(Generation { id, wire: Some(wire) }) = links.get(&self.instance) else {
            return Err(Error::Disconnected);
        };
        if *id != self.id || wire.close_reason().is_some() {
            return Err(Error::Disconnected);
        }
        Ok(scope)
    }
}

struct Service(Arc<Peer>);

impl Computer for Service {
    async fn allowed(&self, cx: Context, chat: SessionId, run: RunId) -> HandlerResult<Permission> {
        let (_, scope) = self.0.current(cx.deadline(), Some(chat.clone())).await?;
        let permission = self.0.hub.computer_permission(scope, self.0.id, &chat, run);
        #[cfg(any(test, feature = "testing"))]
        {
            let pause = self.0.pause.lock().take();
            if let Some((decided, resume)) = pause {
                let _ = decided.send(permission == Permission::Allowed);
                let _ = resume.await;
            }
        }
        cx.reply(permission)
    }
}

impl WorkerLinkV7 {
    /// Hold the decision before sending it so a test can lose the reply or replace the agent.
    #[cfg(any(test, feature = "testing"))]
    pub fn pause_computer_reply(&self) -> (tokio::sync::oneshot::Receiver<bool>, tokio::sync::oneshot::Sender<()>) {
        let (decided, decision) = tokio::sync::oneshot::channel();
        let (resume, resumed) = tokio::sync::oneshot::channel();
        *self.peer.pause.lock() = Some((decided, resumed));
        (decision, resume)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn id(&self) -> WorkerLinkId {
        self.peer.id
    }

    pub fn instance(&self) -> &InstanceId {
        &self.peer.instance
    }

    async fn client(&self) -> rrpc::Result<(WorkerClient, ProviderName)> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        let (provider, _) = self.peer.current(deadline, None).await?;
        Ok((WorkerClient::new(self.rpc.client::<HubToWorker>()?.until(deadline)), provider))
    }

    pub async fn build(&self) -> rrpc::Result<String> {
        let (client, _) = self.client().await?;
        client.build().await
    }

    /// Required on each link before supplying credentials. Refusal leaves shutdown available.
    pub async fn bind_github(&self) -> rrpc::Result<GithubCredentials> {
        let (client, provider) = self.client().await?;
        let source = self.peer.hub.providers().github_credentials(&provider).ok_or(Error::Unavailable)?;
        client.bind_github(source).await?;
        Ok(source)
    }

    /// Consume this link even if the answer is lost. A replacement must never inherit a stop.
    pub async fn shutdown(self) -> rrpc::Result<StopOutcome> {
        let (client, _) = self.client().await?;
        client.shutdown().await
    }

    pub async fn closed(&self) -> Error {
        self.rpc.closed().await
    }
}

impl Drop for WorkerLinkV7 {
    fn drop(&mut self) {
        let mut links = self.peer.hub.worker_v7.0.lock();
        if let Some(last) = links.get_mut(&self.peer.instance).filter(|last| last.id == self.peer.id) {
            last.wire = None;
        }
    }
}
