//! Ticket admission grants a control link. Only a reconciled live run on this exact link can ask for
//! computer access. These links never enter the pool that can launch agents or deliver input.

use std::collections::HashMap;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use connection_iroh::{Connection, remote_key};
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, WorkerTicket};
use protocol::model::{InstanceId, ProviderName, RunId, SessionId, WorkspaceId};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::ToolsToken;
use protocol::worker::computer::{Computer, Permission};
use protocol::worker::connection::{StopOutcome, WorkerClient};
use protocol::worker::tool_proxy::{ListenOutcome, ToolProxyClient};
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
type Paused<T> = (tokio::sync::oneshot::Sender<T>, tokio::sync::oneshot::Receiver<()>);

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct Pause<T>(Mutex<Option<Paused<T>>>);

#[cfg(any(test, feature = "testing"))]
impl<T> Pause<T> {
    fn next(&self) -> (tokio::sync::oneshot::Receiver<T>, tokio::sync::oneshot::Sender<()>) {
        let (send, received) = tokio::sync::oneshot::channel();
        let (resume, resumed) = tokio::sync::oneshot::channel();
        *self.0.lock() = Some((send, resumed));
        (received, resume)
    }

    async fn hold(&self, value: T) {
        let pause = self.0.lock().take();
        if let Some((send, resume)) = pause {
            let _ = send.send(value);
            let _ = resume.await;
        }
    }
}

struct Peer {
    hub: Arc<Hub>,
    instance: InstanceId,
    key: String,
    id: WorkerLinkId,
    #[cfg(any(test, feature = "testing"))]
    pause: Pause<bool>,
    #[cfg(any(test, feature = "testing"))]
    listen: Pause<u16>,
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
            pause: Pause::default(),
            #[cfg(any(test, feature = "testing"))]
            listen: Pause::default(),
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
        self.connected()?;
        Ok(scope)
    }

    fn connected(&self) -> rrpc::Result<()> {
        let links = self.hub.worker_v7.0.lock();
        let Some(Generation { id, wire: Some(wire) }) = links.get(&self.instance) else {
            return Err(Error::Disconnected);
        };
        if *id != self.id || wire.close_reason().is_some() || self.hub.shutting_down.load(Ordering::SeqCst) {
            return Err(Error::Disconnected);
        }
        Ok(())
    }
}

struct Service(Arc<Peer>);

impl Computer for Service {
    async fn allowed(&self, cx: Context, chat: SessionId, run: RunId) -> HandlerResult<Permission> {
        let (_, scope) = self.0.current(cx.deadline(), Some(chat.clone())).await?;
        let permission = self.0.hub.computer_permission(scope, self.0.id, &chat, run);
        #[cfg(any(test, feature = "testing"))]
        self.0.pause.hold(permission == Permission::Allowed).await;
        cx.reply(permission)
    }
}

impl WorkerLinkV7 {
    /// Hold the decision before sending it so a test can lose the reply or replace the agent.
    #[cfg(any(test, feature = "testing"))]
    pub fn pause_computer_reply(&self) -> (tokio::sync::oneshot::Receiver<bool>, tokio::sync::oneshot::Sender<()>) {
        self.peer.pause.next()
    }

    /// Hold a delivered reply while the test replaces the link or closes the chat.
    #[cfg(any(test, feature = "testing"))]
    pub fn pause_listen_reply(&self) -> (tokio::sync::oneshot::Receiver<u16>, tokio::sync::oneshot::Sender<()>) {
        self.peer.listen.next()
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

    /// Ask this link's worker to listen. Remember the workspace port and chat token across redials
    /// for resumed MCP tasks. Computer access still needs a separate token for one launch.
    pub async fn tools_for(&self, workspace: &WorkspaceId, chat: &SessionId) -> rrpc::Result<(NonZeroU16, ToolsToken)> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        let hub = &self.peer.hub;
        tokio::time::timeout_at(deadline.into(), async {
            let id = workspace.clone();
            let port = hub.blocking(move |store| store.tools_port(&id)).await.map_err(|_| Error::Internal)?;
            let (_, scope) = self.peer.current(deadline, Some(chat.clone())).await?;
            if !matches!(scope, WorkerScope::Workspace(id) if &id == workspace) {
                return Err(Error::Unauthorized);
            }
            let client = ToolProxyClient::new(self.rpc.client::<HubToWorker>()?.until(deadline));
            let port = match client.listen(port.and_then(NonZeroU16::new)).await? {
                ListenOutcome::Listening(port) => port,
                ListenOutcome::Stopping | ListenOutcome::Unavailable => return Err(Error::Unavailable),
            };
            #[cfg(any(test, feature = "testing"))]
            self.peer.listen.hold(port.get()).await;
            let (peer, workspace, chat) = (self.peer.clone(), workspace.clone(), chat.clone());
            let token = hub
                .blocking(move |store| {
                    let made = ToolsToken::new(super::new_id());
                    store.record_tools_if((&peer.instance, &peer.key), &chat, port.get(), &made, deadline, |owner| {
                        *owner == workspace && peer.connected().is_ok()
                    })
                })
                .await
                .map_err(|_| Error::Internal)?;
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            self.peer.connected()?;
            Ok((port, token.ok_or(Error::Unauthorized)?))
        })
        .await
        .map_err(|_| Error::Timeout)?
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
