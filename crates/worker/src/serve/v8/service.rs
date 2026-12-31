//! Worker 8 serves chats, tools, worktree reads and preflight jobs on an admitted Iroh link.

use std::future::ready;
use std::io;
use std::num::NonZeroU16;
use std::ops::ControlFlow;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use protocol::model::InstanceId;
use protocol::provider::machines::GithubCredentials;
use protocol::worker::connection::{StopOutcome, Worker as Control};
use protocol::worker::metrics::MetricsClient;
use protocol::worker::preflight::{ModelDiscovery, ModelDiscoveryRequest, ModelDiscoverySubmission, Preflight};
use protocol::worker::tool_proxy::{ListenOutcome, ToolProxy};
use protocol::worker::v8::{HubToWorker, WorkerToHub, WorkerV8};
use protocol::worker::{ReadToolFiles, ToolFiles};
use rrpc::{Admission, Context, Error, EventFeed, HandlerResult};
use rrpc_iroh::Iroh;
use rrpc_jobs::{Cancellation, Job, Jobs, Refusal, Run};
use rrpc_runtime::{Limits, ServerDrain};
use tokio::sync::watch;
use tokio::task::JoinSet;
use worker_execution::{ConnectedExecutions, OpenExecutions};

use super::super::{Config, DialFailed, State, dialing, usage};
use super::link::HubLinkV8;
use super::preflight::{PreflightJobs, StatusFeed};
use super::preparing::Revisions;
use super::stopping::Shutdown;
use super::worktree_reads::{Read, read};
use crate::InstanceClaim;
use crate::tools::ServeError;

/// Room for the largest archived bundle, which the worker reads from the hub in pages.
const SNAPSHOT_BYTES: usize = 160 << 20;

/// What the worker keeps across its connections.
pub struct WorkerToolsV8 {
    connected: watch::Sender<Option<HubLinkV8>>,
    pub(super) state: Arc<State>,
    pub(super) preflight: Arc<PreflightJobs>,
    pub(super) executions: Arc<OpenExecutions>,
    #[cfg(test)]
    pub(super) hold_reply: Option<Arc<tokio::sync::Notify>>,
}

impl WorkerToolsV8 {
    pub fn new(config: Config) -> Self {
        let (connected, links) = watch::channel(None);
        let state = Arc::new(State::new(config, links));
        Self {
            connected,
            preflight: Arc::new(PreflightJobs::new(state.clone())),
            state,
            executions: Arc::default(),
            #[cfg(test)]
            hold_reply: None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn executions(&self) -> Arc<OpenExecutions> {
        self.executions.clone()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn subscribe(&self) -> watch::Receiver<Option<HubLinkV8>> {
        self.connected.subscribe()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn tools_for_test(&self) -> crate::TestToolsV8 {
        crate::TestToolsV8(self.state.tools.clone())
    }
}

impl Drop for WorkerToolsV8 {
    fn drop(&mut self) {
        self.connected.send_replace(None);
        drop(self.state.tools.stop_accepting());
    }
}

/// One connection's view of the worker.
pub(super) struct Service {
    pub(super) state: Arc<State>,
    /// Calls back on the same connection.
    pub(super) hub: rrpc::Client,
    preflight: Arc<PreflightJobs>,
    pub(super) executions: Arc<OpenExecutions>,
    pub(super) chats: ConnectedExecutions,
    pub(super) revisions: Revisions,
    #[cfg(test)]
    pub(super) hold_reply: Option<Arc<tokio::sync::Notify>>,
    github: Arc<OnceLock<GithubCredentials>>,
    pub(super) stop: Arc<Shutdown>,
}

impl Control for Service {
    fn build(&self, cx: Context) -> impl Future<Output = HandlerResult<String>> {
        ready(cx.reply(self.state.config.build.version().to_owned()))
    }

    fn bind_github(&self, cx: Context, source: GithubCredentials) -> impl Future<Output = HandlerResult<()>> {
        ready(if *self.github.get_or_init(|| source) == source { cx.reply(()) } else { Err(Error::Unauthorized) })
    }

    /// Refuses new work before it replies. [`serve`] then ends the rest, which can take longer than a call may.
    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<StopOutcome>> {
        self.executions.close();
        self.preflight.refuse();
        self.stop.ask();
        ready(cx.reply(StopOutcome::Stopping))
    }
}

impl ToolProxy for Service {
    async fn listen(&self, cx: Context, preferred: Option<NonZeroU16>) -> HandlerResult<ListenOutcome> {
        let answer = match self.state.tools.serve(preferred.map(NonZeroU16::get)).await {
            Ok(port) => NonZeroU16::new(port).map_or(ListenOutcome::Unavailable, ListenOutcome::Listening),
            Err(ServeError::Stopping) => ListenOutcome::Stopping,
            Err(ServeError::Bind(error)) => {
                tracing::warn!(name: "tools.bind_failed", %error, "The worker couldn't serve its tools");
                ListenOutcome::Unavailable
            }
        };
        #[cfg(any(test, feature = "testing"))]
        if let (ListenOutcome::Listening(port), Some(send)) = (&answer, self.stop.close_at_listen.lock().take()) {
            self.stop.wire.close(0u32.into(), b"disconnect before listen reply");
            let _ = send.send(port.get());
        }
        cx.reply(answer)
    }

    fn files(&self, _cx: Context, request: ReadToolFiles) -> impl Future<Output = rrpc::Result<Read<ToolFiles>>> {
        let tools = self.state.tools.clone();
        read(async move { tools.read_files(request).await })
    }
}

impl Preflight for Service {
    fn start_models(
        &self,
        cx: Context,
        job: Job<ModelDiscovery>,
        request: ModelDiscoveryRequest,
    ) -> impl Future<Output = HandlerResult<ModelDiscoverySubmission>> {
        ready(self.preflight.start_models(job, request).and_then(|outcome| cx.reply(outcome)))
    }
}

impl Jobs for Service {
    fn status(&self, _cx: Context, run: Run) -> impl Future<Output = rrpc::Result<StatusFeed>> {
        ready(self.preflight.status_feed(&run))
    }

    fn output(
        &self,
        _cx: Context,
        _run: Run,
    ) -> impl Future<Output = rrpc::Result<Admission<EventFeed<Vec<u8>, u64>, Refusal>>> {
        ready(Ok(Admission::Refused(Refusal::UnknownOrExpired)))
    }

    fn cancel(&self, cx: Context, run: Run) -> impl Future<Output = HandlerResult<Cancellation>> {
        ready(self.preflight.cancel(&run).and_then(|outcome| cx.reply(outcome)))
    }
}

/// Serves Worker 8 connections while the caller holds the instance claim for the entire loop.
pub async fn serve_dialing_v8<F>(
    dial: impl FnMut() -> F,
    _claim: &InstanceClaim,
    owner: WorkerToolsV8,
    idle_limit: Duration,
    stops_with: impl Future<Output = ()>,
) -> io::Result<()>
where
    F: Future<Output = Result<(InstanceId, connection_iroh::Connection), DialFailed>>,
{
    let mut instance = None;
    let github = Arc::new(OnceLock::new());
    let result = dialing::run(dial, idle_limit, stops_with, |(id, wire)| {
        let same = *instance.get_or_insert_with(|| id.clone()) == id;
        let github = github.clone();
        let owner = &owner;
        async move {
            if !same {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the worker's instance changed"));
            }
            serve(owner, github, wire).await
        }
    })
    .await;
    if !matches!(result, Ok(Some(()))) {
        // Dialing ended without a shutdown request. No hub is left to record the last events.
        owner.end(ready(())).await;
    }
    result.map(drop)
}

async fn serve(
    owner: &WorkerToolsV8,
    github: Arc<OnceLock<GithubCredentials>>,
    wire: connection_iroh::Connection,
) -> io::Result<ControlFlow<()>> {
    let stop = Arc::new(Shutdown::on(wire.clone()));
    let mut session = rrpc_runtime::Session::new(WorkerToHub::spec());
    let service = Service {
        state: owner.state.clone(),
        hub: session.client(),
        preflight: owner.preflight.clone(),
        executions: owner.executions.clone(),
        chats: owner.executions.connect(),
        revisions: Revisions::default(),
        #[cfg(test)]
        hold_reply: owner.hold_reply.clone(),
        github,
        stop: stop.clone(),
    };
    let drain = ServerDrain::default();
    let rpc = rrpc_runtime::Connection::<WorkerV8>::builder(Iroh::new(wire))
        .serve(HubToWorker::server(service))
        .with_server_drain(drain.clone())
        .with_limits(Limits { snapshot_bytes: SNAPSHOT_BYTES, ..Limits::default() })
        .start()
        .map_err(io::Error::other)?;
    session.authenticated(rpc.channel()).map_err(io::Error::other)?;
    owner.connected.send_replace(Some(link_on(session.client(), &stop)));
    let metrics = deliver_metrics(&owner.state, session.client());
    tokio::select! {
        _ = rpc.closed() => {}
        () = stop.asked() => {}
    }
    let stopping = stop.requested();
    if stopping {
        owner.end_and_close(&rpc, &drain).await;
    }
    session.end(rpc.closed().await);
    drop(metrics);
    owner.state.tools.catalog.send_replace(None);
    owner.connected.send_replace(None);
    Ok(if stopping { ControlFlow::Break(()) } else { ControlFlow::Continue(()) })
}

fn link_on(hub: rrpc::Client, stop: &Arc<Shutdown>) -> HubLinkV8 {
    let shutdown = stop.clone();
    let link = HubLinkV8::new(hub, move || shutdown.connected());
    #[cfg(any(test, feature = "testing"))]
    let link = link.dialed_with(stop.clone());
    link
}

/// Until it's dropped. What's still queued goes on the next connection.
fn deliver_metrics(state: &Arc<State>, hub: rrpc::Client) -> JoinSet<()> {
    let mut delivering = JoinSet::new();
    if let Some(metrics) = &state.config.metrics {
        metrics.start(|| usage::observe(state));
        delivering.spawn(metrics.clone().deliver(MetricsClient::new(hub)));
    }
    delivering
}
