//! Control only. The dial loop needs a build and a claim, so it never initializes Git or tools.

use std::io;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use protocol::Build;
use protocol::model::{InstanceId, RunId, SessionId};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::computer::{ComputerClient, Permission};
use protocol::worker::connection::{StopOutcome, Worker as Control};
use protocol::worker::v7::{HubToWorker, WorkerToHub, WorkerV7};
use rrpc::{Context, Error, HandlerResult};
use rrpc_iroh::Iroh;
use tokio::sync::watch;

use super::{DialFailed, dialing};
use crate::InstanceClaim;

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

    /// A caller dropping its future could race the request itself. Cut this wire at the latch instead.
    #[cfg(any(test, feature = "testing"))]
    pub fn lose_shutdown_reply(&self) {
        self.stop.lose_reply.store(true, Ordering::SeqCst);
    }
}

struct Shutdown {
    requested: AtomicBool,
    #[cfg(any(test, feature = "testing"))]
    lose_reply: AtomicBool,
    wire: connection_iroh::Connection,
}

struct Service {
    build: Build,
    github: Arc<OnceLock<GithubCredentials>>,
    stop: Arc<Shutdown>,
}

impl Control for Service {
    fn build(&self, cx: Context) -> impl Future<Output = HandlerResult<String>> {
        std::future::ready(cx.reply(self.build.version().to_owned()))
    }

    fn bind_github(&self, cx: Context, source: GithubCredentials) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(if *self.github.get_or_init(|| source) == source {
            cx.reply(())
        } else {
            Err(Error::Unauthorized)
        })
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<StopOutcome>> {
        self.stop.requested.store(true, Ordering::SeqCst);
        #[cfg(any(test, feature = "testing"))]
        if self.stop.lose_reply.load(Ordering::SeqCst) {
            self.stop.wire.close(0u32.into(), b"lost shutdown reply");
        }
        std::future::ready(cx.reply(StopOutcome::Stopping))
    }
}

/// Only for the explicit Worker 7 listener. The caller holds the instance claim for the entire loop.
pub async fn serve_dialing_v7<F>(
    dial: impl FnMut() -> F,
    _claim: &InstanceClaim,
    build: Build,
    idle_limit: Duration,
    stops_with: impl Future<Output = ()>,
    connected: watch::Sender<Option<HubLinkV7>>,
) -> io::Result<()>
where
    F: Future<Output = Result<(InstanceId, connection_iroh::Connection), DialFailed>>,
{
    let mut instance = None;
    let github = Arc::new(OnceLock::new());
    dialing::run(dial, idle_limit, stops_with, |(id, wire)| {
        let same = *instance.get_or_insert_with(|| id.clone()) == id;
        let github = github.clone();
        let connected = &connected;
        async move {
            if !same {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the worker's instance changed"));
            }
            serve(build, github, wire, connected).await
        }
    })
    .await
    .map(drop)
}

async fn serve(
    build: Build,
    github: Arc<OnceLock<GithubCredentials>>,
    wire: connection_iroh::Connection,
    connected: &watch::Sender<Option<HubLinkV7>>,
) -> io::Result<ControlFlow<()>> {
    let stop = Arc::new(Shutdown {
        requested: AtomicBool::new(false),
        #[cfg(any(test, feature = "testing"))]
        lose_reply: AtomicBool::new(false),
        wire: wire.clone(),
    });
    let service = Service { build, github, stop: stop.clone() };
    let rpc = rrpc_runtime::Connection::<WorkerV7>::builder(Iroh::new(wire))
        .serve(HubToWorker::server(service))
        .start()
        .map_err(io::Error::other)?;
    let client = rpc.client::<WorkerToHub>().map_err(io::Error::other)?;
    connected.send_replace(Some(HubLinkV7 { computer: ComputerClient::new(client), stop: stop.clone() }));
    rpc.closed().await;
    connected.send_replace(None);
    Ok(if stop.requested.load(Ordering::SeqCst) { ControlFlow::Break(()) } else { ControlFlow::Continue(()) })
}
