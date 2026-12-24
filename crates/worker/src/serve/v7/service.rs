//! Worker 7 serves tool proxy, computer checks, and one-off preflight jobs on an admitted Iroh link.

use std::future::ready;
use std::io;
use std::num::NonZeroU16;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use protocol::Build;
use protocol::model::{InstanceId, RunId, SessionId};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::computer::{ComputerClient, Permission};
use protocol::worker::connection::{StopOutcome, Worker as Control};
use protocol::worker::preflight::{ModelDiscovery, ModelDiscoveryRequest, ModelDiscoverySubmission, Preflight};
use protocol::worker::tool_proxy::{ListenOutcome, ToolProxy};
use protocol::worker::v7::{HubToWorker, WorkerToHub, WorkerV7};
use rrpc::{Admission, Context, Error, EventFeed, HandlerResult};
use rrpc_iroh::Iroh;
use rrpc_jobs::{Cancellation, Job, Jobs, Refusal, Run};
use tokio::sync::watch;

use super::super::{Config, DialFailed, dialing, worker};
use super::preflight::{PreflightJobs, StatusFeed};
use crate::InstanceClaim;
use crate::tools::{Computers, ServeError, Tools};

/// Each clone stays on the connection that issued it, including across a redial.
#[derive(Clone)]
pub struct HubLinkV7 {
    computer: ComputerClient,
    stop: Arc<Shutdown>,
}

impl HubLinkV7 {
    /// Pass the run that originated the action. A session token alone can outlive that run.
    pub async fn computer_permission(&self, chat: SessionId, run: RunId) -> rrpc::Result<Permission> {
        if !self.is_current() {
            return Err(Error::Disconnected);
        }
        self.computer.allowed(chat, run).await
    }

    pub(crate) fn is_current(&self) -> bool {
        !self.stop.requested.load(Ordering::SeqCst) && self.stop.wire.close_reason().is_none()
    }

    /// Cut the connection after binding so the hub has no reply to persist.
    #[cfg(any(test, feature = "testing"))]
    pub fn disconnect_before_listen_reply(&self) -> tokio::sync::oneshot::Receiver<u16> {
        let (send, served) = tokio::sync::oneshot::channel();
        *self.stop.close_at_listen.lock() = Some(send);
        served
    }

    /// A caller dropping its future could race the request itself. Cut this wire at the latch instead.
    #[cfg(any(test, feature = "testing"))]
    pub fn disconnect_before_shutdown_reply(&self) {
        self.stop.close_at_stop.store(true, Ordering::SeqCst);
    }
}

struct Shutdown {
    requested: AtomicBool,
    #[cfg(any(test, feature = "testing"))]
    close_at_stop: AtomicBool,
    #[cfg(any(test, feature = "testing"))]
    close_at_listen: parking_lot::Mutex<Option<tokio::sync::oneshot::Sender<u16>>>,
    wire: connection_iroh::Connection,
}

type Listener = Tools<watch::Receiver<Option<HubLinkV7>>>;

pub struct WorkerToolsV7 {
    connected: watch::Sender<Option<HubLinkV7>>,
    tools: Arc<Listener>,
    preflight: Arc<PreflightJobs>,
}

impl WorkerToolsV7 {
    pub fn new(config: Config) -> Self {
        let build = config.build;
        let computers = worker::computers(&config);
        Self::with_computers(build, computers, PreflightJobs::from_config(config))
    }

    fn with_computers(build: Build, computers: Computers, preflight: PreflightJobs) -> Self {
        let (connected, links) = watch::channel(None);
        Self { connected, tools: Arc::new(Tools::new(links, build, computers)), preflight: Arc::new(preflight) }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn subscribe(&self) -> watch::Receiver<Option<HubLinkV7>> {
        self.connected.subscribe()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn for_test(
        build: Build,
        helper: crate::ComputerHelper,
        machine: process::Environment,
        records: std::path::PathBuf,
    ) -> (Self, crate::TestToolsV7) {
        let clis = agents_managed::AgentClis::new(None, None, None, None);
        let scratch = records.join("scratch");
        let preflight = PreflightJobs::for_test(clis, scratch, records.clone(), machine.clone());
        let owner =
            Self::with_computers(build, Computers::new(helper, machine, records, computer::Limits::PRODUCT), preflight);
        let fixture = crate::TestToolsV7(owner.tools.clone());
        (owner, fixture)
    }
}

impl Drop for WorkerToolsV7 {
    fn drop(&mut self) {
        self.connected.send_replace(None);
        drop(self.tools.stop_accepting());
    }
}

struct Service {
    tools: Arc<Listener>,
    preflight: Arc<PreflightJobs>,
    github: Arc<OnceLock<GithubCredentials>>,
    stop: Arc<Shutdown>,
}

impl Control for Service {
    fn build(&self, cx: Context) -> impl Future<Output = HandlerResult<String>> {
        ready(cx.reply(self.tools.build.version().to_owned()))
    }

    fn bind_github(&self, cx: Context, source: GithubCredentials) -> impl Future<Output = HandlerResult<()>> {
        ready(if *self.github.get_or_init(|| source) == source { cx.reply(()) } else { Err(Error::Unauthorized) })
    }

    async fn shutdown(&self, cx: Context) -> HandlerResult<StopOutcome> {
        self.stop.requested.store(true, Ordering::SeqCst);
        #[cfg(any(test, feature = "testing"))]
        if self.stop.close_at_stop.load(Ordering::SeqCst) {
            self.stop.wire.close(0u32.into(), b"disconnect before shutdown reply");
        }
        // The hub can keep this connection open after the reply. Stop accepting and reap jobs before acknowledging.
        self.preflight.stop_all().await;
        self.tools.stop().await;
        cx.reply(StopOutcome::Stopping)
    }
}

impl ToolProxy for Service {
    async fn listen(&self, cx: Context, preferred: Option<NonZeroU16>) -> HandlerResult<ListenOutcome> {
        let answer = match self.tools.serve(preferred.map(NonZeroU16::get)).await {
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

/// Serves Worker 7 connections while the caller holds the instance claim for the entire loop.
pub async fn serve_dialing_v7<F>(
    dial: impl FnMut() -> F,
    _claim: &InstanceClaim,
    owner: WorkerToolsV7,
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
    .await
    .map(drop);
    owner.preflight.stop_all().await;
    owner.tools.stop().await;
    result
}

async fn serve(
    owner: &WorkerToolsV7,
    github: Arc<OnceLock<GithubCredentials>>,
    wire: connection_iroh::Connection,
) -> io::Result<ControlFlow<()>> {
    let stop = Arc::new(Shutdown {
        requested: AtomicBool::new(false),
        #[cfg(any(test, feature = "testing"))]
        close_at_stop: AtomicBool::new(false),
        #[cfg(any(test, feature = "testing"))]
        close_at_listen: parking_lot::Mutex::default(),
        wire: wire.clone(),
    });
    let service =
        Service { tools: owner.tools.clone(), preflight: owner.preflight.clone(), github, stop: stop.clone() };
    let rpc = rrpc_runtime::Connection::<WorkerV7>::builder(Iroh::new(wire))
        .serve(HubToWorker::server(service))
        .start()
        .map_err(io::Error::other)?;
    let mut session = rrpc_runtime::Session::new(WorkerToHub::spec());
    session.authenticated(rpc.channel()).map_err(io::Error::other)?;
    let computer = ComputerClient::new(session.client());
    owner.connected.send_replace(Some(HubLinkV7 { computer, stop: stop.clone() }));
    session.end(rpc.closed().await);
    owner.connected.send_replace(None);
    Ok(if stop.requested.load(Ordering::SeqCst) { ControlFlow::Break(()) } else { ControlFlow::Continue(()) })
}
