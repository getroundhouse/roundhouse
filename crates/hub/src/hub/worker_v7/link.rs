use std::future::ready;
use std::num::NonZeroU16;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use protocol::client::ApiError;
use protocol::dialing::{HubAddress, WorkerTicket};
use protocol::model::{InstanceId, ProviderName, RunId, SessionId, WorkspaceId};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::ToolsToken;
use protocol::worker::aws::{SignedForAws, WorkloadIdentity};
use protocol::worker::computer::{Computer, Permission};
use protocol::worker::connection::{StopOutcome, WorkerClient};
use protocol::worker::held_files::{HeldBytes, HeldFiles, NotHeld};
use protocol::worker::metrics::{Batch, Metrics, Receipt};
use protocol::worker::preflight::{ModelDiscovery, ModelDiscoveryRequest, ModelDiscoverySubmission, PreflightClient};
use protocol::worker::sessions::SessionsClient;
use protocol::worker::tool_proxy::{ListenOutcome, ToolProxyClient};
use protocol::worker::v7::{HubToWorker, RPC_TIMEOUT, WorkerToHub, WorkerV7};
use rrpc::{Admission, Context, Error, Feed, HandlerResult};
use rrpc_jobs::{Cancellation, Job, JobsClient, Refusal, Run, StatusWatch};
use rrpc_runtime::{ConnectionBuilder, Limits};

use super::super::Hub;
#[cfg(any(test, feature = "testing"))]
use super::super::pause::Pause;
use crate::scheduling::{Lost, SessionHandle};
use crate::store::WorkerScope;
use crate::worker_link::{LinkState, Serves, WorkerLinkId};

/// An archive's bundle or a batch of tool files can be 128 MiB.
const LARGEST_SNAPSHOT: usize = 160 << 20;

pub(in crate::hub) struct Peer {
    pub(in crate::hub) hub: Arc<Hub>,
    pub(super) instance: InstanceId,
    pub(super) key: String,
    pub(in crate::hub) id: WorkerLinkId,
    pub(super) state: LinkState,
    #[cfg(any(test, feature = "testing"))]
    pub(super) pause: Pause<bool>,
    #[cfg(any(test, feature = "testing"))]
    pub(super) listen: Pause<u16>,
}

/// Lets a chat check the dial it attached to without keeping the worker or the hub alive.
pub(crate) struct WorkerDial(Weak<Peer>);

impl WorkerDial {
    pub(crate) fn is_open(&self) -> bool {
        self.0.upgrade().is_some_and(|peer| peer.is_open())
    }
}

pub struct WorkerLinkV7 {
    peer: Arc<Peer>,
    pub(super) rpc: Arc<rrpc_runtime::Connection<WorkerV7>>,
    session: Arc<rrpc_runtime::Session>,
}

impl Hub {
    pub async fn worker_ticket_v7(&self, instance: &InstanceId, address: HubAddress) -> Result<WorkerTicket, ApiError> {
        self.incoming.workers().ticket(instance, address).await
    }

    pub fn accept_worker_v7(&self, link: WorkerLinkV7) {
        self.worker_v7.arrive(link);
    }

    pub(crate) async fn take_worker_v7(&self, instance: &InstanceId, within: Duration) -> Option<WorkerLinkV7> {
        self.worker_v7.take(instance, within).await
    }

    pub(crate) fn retire_worker_v7(&self, instance: &InstanceId) {
        self.worker_v7.retire(instance);
    }
}

impl Peer {
    fn is_open(&self) -> bool {
        !self.state.ending() && self.connected().is_ok()
    }

    pub(in crate::hub) async fn current(
        &self,
        deadline: Instant,
        chat: Option<SessionId>,
    ) -> rrpc::Result<(ProviderName, WorkerScope)> {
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

    pub(in crate::hub) fn connected(&self) -> rrpc::Result<()> {
        if self.hub.worker_v7.is_connected(&self.instance, self.id) { Ok(()) } else { Err(Error::Disconnected) }
    }
}

pub(in crate::hub) struct Service(pub(in crate::hub) Arc<Peer>);

impl Computer for Service {
    async fn allowed(&self, cx: Context, chat: SessionId, run: RunId) -> HandlerResult<Permission> {
        let (_, scope) = self.0.current(cx.deadline(), Some(chat.clone())).await?;
        let permission = self.0.hub.computer_permission(scope, self.0.id, &chat, run).await;
        self.0.connected()?;
        #[cfg(any(test, feature = "testing"))]
        self.0.pause.hold(permission == Permission::Allowed).await;
        cx.reply(permission)
    }
}

impl HeldFiles for Service {
    fn read(
        &self,
        _cx: Context,
        id: u64,
    ) -> impl Future<Output = rrpc::Result<Admission<Feed<HeldBytes, ()>, NotHeld>>> {
        ready(self.0.connected().map(|()| self.0.state.held.read(id)))
    }
}

impl Metrics for Service {
    async fn record(&self, cx: Context, batch: Batch) -> HandlerResult<Receipt> {
        let Peer { hub, instance, key, state, .. } = &*self.0;
        self.0.connected()?;
        cx.reply(hub.record_worker_metrics(state, instance, key, batch).await)
    }
}

impl WorkloadIdentity for Service {
    /// Whatever the workspace's stage, since its setup and archive scripts run while its agents can ask for nothing.
    async fn sign_for_aws(&self, cx: Context) -> HandlerResult<Result<SignedForAws, ApiError>> {
        self.0.connected()?;
        let workspace = self.0.state.serves().and_then(Serves::workspace).ok_or(Error::Unauthorized)?;
        cx.reply(self.0.hub.sign_for_aws(workspace).await)
    }
}

impl WorkerLinkV7 {
    pub(super) fn start(peer: Arc<Peer>, transport: ConnectionBuilder<WorkerV7>) -> rrpc::Result<Self> {
        let rpc = transport
            .with_limits(Limits { snapshot_bytes: LARGEST_SNAPSHOT, ..Limits::default() })
            .serve(WorkerToHub::server(Service(peer.clone())))
            .start()?;
        let mut session = rrpc_runtime::Session::new(HubToWorker::spec());
        session.authenticated(rpc.channel())?;
        let link = Self { peer, rpc: Arc::new(rpc), session: Arc::new(session) };
        // A job watch can outlive the connection. A new dial always gets a separate session.
        let (rpc, session) = (link.rpc.clone(), link.session.clone());
        tokio::spawn(async move { session.end(rpc.closed().await) });
        Ok(link)
    }

    /// Hold the decision before sending it so a test can drop the link or replace the agent.
    #[cfg(any(test, feature = "testing"))]
    pub fn pause_computer_reply(&self) -> (tokio::sync::oneshot::Receiver<bool>, tokio::sync::oneshot::Sender<()>) {
        self.peer.pause.next()
    }

    /// Hold a delivered reply while the test replaces the link or closes the chat.
    #[cfg(any(test, feature = "testing"))]
    pub fn pause_listen_reply(&self) -> (tokio::sync::oneshot::Receiver<u16>, tokio::sync::oneshot::Sender<()>) {
        self.peer.listen.next()
    }

    /// Connect the scheduler to the admitted worker for this chat. Even a closed chat can have a Stop
    /// to finish. The store checks whether the chat can take new prompts separately.
    /// The receiver reports a lost connection. It closes silently if another caller already watches
    /// this link or a newer one, or if a newer link replaces this one.
    pub(in crate::hub) async fn connect_chat(
        &self,
        id: &SessionId,
    ) -> rrpc::Result<(SessionHandle, tokio::sync::oneshot::Receiver<Lost>)> {
        let hub = &self.peer.hub;
        let (instance, key, chat) = (self.peer.instance.clone(), self.peer.key.clone(), id.clone());
        let check = hub.blocking(move |store| store.can_observe_chat(&instance, &key, &chat));
        if !tokio::time::timeout(RPC_TIMEOUT, check).await.map_err(|_| Error::Timeout)?.map_err(|_| Error::Internal)? {
            return Err(Error::Unauthorized);
        }
        self.connected()?;
        let owner = hub.scheduled_session(id).await.map_err(|_| Error::Unavailable)?;
        self.connected()?;
        let client = SessionsClient::new(self.session.client());
        let lost = owner.connect_worker(self, client).await.map_err(|_| Error::Unavailable)?;
        Ok((owner, lost))
    }

    #[cfg(test)]
    pub(in crate::hub) fn connection(&self) -> std::sync::Weak<rrpc_runtime::Connection<WorkerV7>> {
        Arc::downgrade(&self.rpc)
    }

    #[cfg(test)]
    pub(in crate::hub) fn sessions(&self) -> SessionsClient {
        SessionsClient::new(self.session.client())
    }

    pub(crate) fn dial(&self) -> WorkerDial {
        WorkerDial(Arc::downgrade(&self.peer))
    }

    pub(crate) fn is_open(&self) -> bool {
        self.peer.is_open()
    }

    pub(crate) fn id(&self) -> WorkerLinkId {
        self.peer.id
    }

    pub(crate) fn key(&self) -> &str {
        &self.peer.key
    }

    pub fn instance(&self) -> &InstanceId {
        &self.peer.instance
    }

    pub(crate) fn state(&self) -> &LinkState {
        &self.peer.state
    }

    /// Synchronous, so calls are admitted in the order they're made. Each method sets its own time limit.
    pub(crate) fn rpc(&self) -> rrpc::Result<rrpc::Client> {
        self.connected()?;
        Ok(self.session.client())
    }

    async fn client<C: From<rrpc::Client>>(&self) -> rrpc::Result<(C, ProviderName)> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        let (provider, _) = self.peer.current(deadline, None).await?;
        Ok((C::from(self.session.client().until(deadline)), provider))
    }

    /// Fails once the worker has dialed again, even while this wire is still open.
    pub(in crate::hub) fn connected(&self) -> rrpc::Result<()> {
        self.peer.connected()
    }

    pub async fn build(&self) -> rrpc::Result<String> {
        let (client, _) = self.client::<WorkerClient>().await?;
        client.build().await
    }

    /// Ask this link's worker to listen. Remember the workspace port and chat token across redials
    /// for resumed MCP tasks. Computer access still needs a separate token for one launch. `Unavailable` if it can't
    /// serve them.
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
            let client = ToolProxyClient::new(self.session.client().until(deadline));
            let port = match client.listen(port.and_then(NonZeroU16::new)).await? {
                ListenOutcome::Listening(port) => port,
                ListenOutcome::Stopping => return Err(Error::Disconnected),
                ListenOutcome::Unavailable => return Err(Error::Unavailable),
            };
            #[cfg(any(test, feature = "testing"))]
            self.peer.listen.hold(port.get()).await;
            let (peer, workspace, chat) = (self.peer.clone(), workspace.clone(), chat.clone());
            let token = hub
                .blocking(move |store| {
                    let made = ToolsToken::new(crate::hub::new_id());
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
        let (client, provider) = self.client::<WorkerClient>().await?;
        let source = self.peer.hub.providers().github_credentials(&provider).ok_or(Error::Unavailable)?;
        client.bind_github(source).await?;
        Ok(source)
    }

    /// Admit a model-discovery job on this worker. Follow progress and outcome with [`Self::watch_models_job`].
    pub async fn start_models(
        &self,
        job: Job<ModelDiscovery>,
        request: ModelDiscoveryRequest,
    ) -> rrpc::Result<ModelDiscoverySubmission> {
        let (client, _) = self.client::<PreflightClient>().await?;
        client.start_models(job, request).await
    }

    pub async fn watch_models_job(
        &self,
        job: Job<ModelDiscovery>,
    ) -> rrpc::Result<Admission<StatusWatch<ModelDiscovery>, Refusal>> {
        let _ = self.peer.current(Instant::now() + RPC_TIMEOUT, None).await?;
        job.status(&JobsClient::new(self.session.client())).watch().await
    }

    pub async fn cancel_job(&self, run: Run) -> rrpc::Result<Cancellation> {
        let (jobs, _) = self.client::<JobsClient>().await?;
        jobs.cancel(run).await
    }

    /// A preflight worker answers before its jobs are gone. Give it until the end of the connection to finish them.
    pub(in crate::hub) async fn end_preflight(&self) {
        if self.request_shutdown().await.is_ok() {
            self.closed().await;
        }
    }

    async fn request_shutdown(&self) -> rrpc::Result<StopOutcome> {
        let (client, _) = self.client::<WorkerClient>().await?;
        client.shutdown().await
    }

    /// Asks the worker at the other end of this connection to stop, which it can only while the hub shuts down, when
    /// every other call is refused. A worker that has dialed again since isn't at the other end, so it isn't asked.
    pub(in crate::hub) async fn stop(&self, deadline: Instant) -> rrpc::Result<StopOutcome> {
        WorkerClient::from(self.session.client().until(deadline)).shutdown().await
    }

    /// Consume this link even without an answer. A replacement must never inherit a stop.
    pub async fn shutdown(self) -> rrpc::Result<StopOutcome> {
        self.request_shutdown().await
    }

    /// Has the worker dial again, for when what became of something sent on this connection can't be told.
    pub(in crate::hub) fn close(&self) {
        self.rpc.close(Error::Disconnected);
    }

    pub async fn closed(&self) -> Error {
        self.rpc.closed().await
    }
}

impl Drop for WorkerLinkV7 {
    fn drop(&mut self) {
        self.session.end(Error::Disconnected);
        // The task that ends the session shares it.
        self.rpc.close(Error::Disconnected);
    }
}
