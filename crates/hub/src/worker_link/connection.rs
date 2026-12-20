use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use acks::Acks;
use protocol::Build;
use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{InstanceId, RunId, SessionId, WorkspaceId};
use protocol::worker::{
    AskAnswer, Reply, Request, RunningAgent, RunningAgents, Stop, WorkerCall, WorkerFrame, WorkerResponse,
};
use providers::Provider;
use reaching::{Opening, Reached, reach};
use tokio::io::AsyncWrite;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;
use tracing::{Instrument as _, warn};

use super::carrier::Carrier;
use super::greeting::Followings;
use super::{Serves, WorkerLinkId, acks, reaching, reading};
use crate::calls::{Calls, NotSent};
#[cfg(test)]
use crate::child_process::ChildProcess;
use crate::error::internal;
use crate::hub::Hub;
use crate::tool_servers::ServersAsSent;

/// How long a worker gets to stop its agents after its stdin closes. Agents get 3 s each.
pub(crate) const STOP_GRACE: Duration = Duration::from_secs(10);

pub(crate) struct WorkerLink {
    pub(crate) id: WorkerLinkId,
    /// Closing these closes the worker's stdin, which is how it's told to stop.
    pub(super) calls: Calls<Result<WorkerResponse, ApiError>>,
    pub(super) closed: watch::Sender<bool>,
    /// Something has wanted it since it was found running, so it's kept running.
    pub(super) kept: AtomicBool,
    pub(super) carrier: Carrier,
    /// What the worker has sent, but for its replies, while it's held. `None` once released, or if it never was. Held
    /// while each frame is passed on, so they go in the order they came.
    pub(super) held: AsyncMutex<Option<Vec<WorkerFrame>>>,
    pub(super) acks: Acks,
    /// Set as the hub leaves the worker running for the next hub, so the hub going isn't taken for the worker going.
    pub(super) left: AtomicBool,
    /// Set once the hub has asked the worker to stop, or ended its connection: its stream ending after that is a
    /// goodbye. Without it, a dialed worker whose stream ends has lost its connection, which says nothing of the
    /// worker.
    pub(super) stopping: AtomicBool,
    /// Set as the stream ends with no goodbye, before the calls waiting on it are failed, so whatever fails on this
    /// link can tell that the connection dropped, which says nothing of the worker, from a worker that answered
    /// wrongly.
    pub(super) dropped: AtomicBool,
    /// `None` where its hello named none.
    pub(super) build: OnceLock<Option<String>>,
    pub(super) version: OnceLock<u32>,
    pub(super) streams: OnceLock<connection_rpc::Calls>,
    pub(super) reports: OnceLock<bool>,
    pub(super) takes_history: OnceLock<Vec<protocol::model::AgentKind>>,
    pub(super) tool_servers: watch::Sender<ServersAsSent>,
}

pub(super) fn lost() -> ApiError {
    ApiError::new(ErrorCode::Worker, "the connection to the worker was lost")
}

fn unexpected(reply: &WorkerResponse) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("unexpected reply from the worker: {reply:?}"))
}

impl WorkerLink {
    /// On failure nothing is left running, so the next attempt starts clean.
    pub(crate) async fn open(
        hub: Arc<Hub>,
        provider: Arc<dyn Provider>,
        serves: Serves,
        instance_id: InstanceId,
        log: Option<&std::path::Path>,
        opening: Opening,
    ) -> Result<Arc<WorkerLink>, ApiError> {
        let Reached { carrier, reader, writer } = reach(&hub, provider.as_ref(), &instance_id, log, opening).await?;
        let link = Self::reached(carrier, writer, opening);

        let span = serves.span(&instance_id);
        tokio::spawn(acks::acknowledge(hub.clone(), link.clone()).instrument(span.clone()));
        tokio::spawn(
            reading::read_frames(
                hub.clone(),
                provider.clone(),
                link.clone(),
                serves.clone(),
                instance_id.clone(),
                reader,
            )
            .instrument(span.clone()),
        );

        let ungreeted = Ungreeted(Some(&link));
        let greeting = async {
            let followings =
                Followings::of(&link, &hub, provider.as_ref(), &serves, opening == Opening::LeftRunning).await?;
            link.greet(hub.timers.hello_within, followings).await
        };
        let failure = match greeting.await {
            Ok(followings) => {
                ungreeted.greeted();
                if serves.workspace().is_some() {
                    link.receive_pictures(&hub);
                    link.receive_metrics(&hub, &serves, &instance_id);
                }
                followings.follow(&hub, &link, &serves, &span);
                if let Serves::Workspace { id, .. } = serves {
                    tokio::spawn(Arc::clone(&hub).read_repo_urls(id, Arc::clone(&link)).instrument(span));
                }
                return Ok(link);
            }
            Err(failure) => failure,
        };
        // A connection that dropped as the worker was taken up says nothing of the worker, which dials again.
        let failure = if opening == Opening::LeftRunning && link.was_dropped() {
            ApiError::new(ErrorCode::Unavailable, "the worker's connection dropped as it was being taken up")
        } else {
            failure
        };
        drop(ungreeted);
        // A worker refused its instance says so, because another worker is serving it, which ending the instance would
        // end too. One left running is ended before the next worker starts, as the hub ends whatever it finds there.
        if opening == Opening::Started
            && failure.code != ErrorCode::Conflict
            && let Err(e) = provider.kill_worker(&instance_id).await
        {
            warn!(
                name: "worker.failed_start_ended",
                %instance_id,
                error = error_chain(&e),
                "Couldn't end a worker that failed to start"
            );
        }
        Err(failure)
    }

    fn reached(carrier: Carrier, writer: Box<dyn AsyncWrite + Send + Unpin>, opening: Opening) -> Arc<WorkerLink> {
        Arc::new(WorkerLink {
            id: WorkerLinkId::next(),
            calls: Calls::new(writer),
            closed: watch::channel(false).0,
            kept: AtomicBool::new(false),
            carrier,
            held: AsyncMutex::new((opening == Opening::LeftRunning).then(Vec::new)),
            acks: Acks::default(),
            left: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
            build: OnceLock::new(),
            version: OnceLock::new(),
            streams: OnceLock::new(),
            reports: OnceLock::new(),
            takes_history: OnceLock::new(),
            tool_servers: watch::Sender::default(),
        })
    }

    /// Requests reach the worker in the order they're queued. Dropping the reply forgets the call, though the worker
    /// carries on with it.
    pub(crate) async fn send<R: Request>(
        &self,
        request: R,
    ) -> Result<impl Future<Output = Result<R::Reply, ApiError>> + use<R>, ApiError> {
        let request = request.into_request();
        self.send_call(|id| WorkerCall { id, request }).await
    }

    pub(super) async fn send_call<C: serde::Serialize, T: Reply, F: FnOnce(u64) -> C>(
        &self,
        call: F,
    ) -> Result<impl Future<Output = Result<T, ApiError>> + use<C, T, F>, ApiError> {
        let replied = self.calls.send(call).await.map_err(|e| match e {
            NotSent::Closed => lost(),
            NotSent::Encoding(e) => internal(e.to_string()),
        })?;
        Ok(async move { T::read(replied.await.map_err(|_| lost())??).map_err(|reply| unexpected(&reply)) })
    }

    /// Dropped if the connection has ended, since nobody is left to wait for it.
    pub(super) async fn answer(&self, answer: AskAnswer) {
        match self.calls.write(&answer).await {
            Ok(()) | Err(NotSent::Closed) => {}
            Err(NotSent::Encoding(e)) => {
                warn!(name: "worker.answer_unencoded", error = %e, "Couldn't encode an answer for a worker");
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn unconnected() -> Arc<WorkerLink> {
        let calls = Calls::new(Box::new(tokio::io::sink()));
        calls.end();
        Arc::new(WorkerLink {
            id: WorkerLinkId::next(),
            calls,
            closed: watch::channel(true).0,
            kept: AtomicBool::new(false),
            carrier: Carrier::Command(ChildProcess::already_exited()),
            held: AsyncMutex::new(None),
            acks: Acks::default(),
            left: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
            build: OnceLock::new(),
            version: OnceLock::new(),
            streams: OnceLock::new(),
            reports: OnceLock::new(),
            takes_history: OnceLock::new(),
            tool_servers: watch::Sender::default(),
        })
    }

    /// Marks the worker as kept, so it isn't stopped after a read nobody asked for. Only where no such read can be
    /// deciding to stop it: before it's in the hub's map of workers, or while that's locked.
    pub(crate) fn keep(&self) {
        self.kept.store(true, Ordering::Relaxed);
    }

    /// Each once the worker has said it applied the set it came in, so an agent asked on this link to connect to one
    /// again finds it there.
    pub(crate) fn tool_servers(&self) -> watch::Receiver<ServersAsSent> {
        self.tool_servers.subscribe()
    }

    /// A set that changed only their names or a renewed token is the same.
    pub(crate) fn has_tool_servers(&self, has: &ServersAsSent) {
        self.tool_servers.send_if_modified(|current| {
            let changed = current != has;
            current.clone_from(has);
            changed
        });
    }

    /// One an earlier hub left running isn't until something does.
    pub(crate) fn kept(&self) -> bool {
        self.kept.load(Ordering::Relaxed)
    }

    /// One that didn't say is from before workers said, so it's another too. Older and newer both count, so a rollback
    /// replaces a worker too. Two builds without a stamp both say `-dev`, so they count as one.
    pub(crate) fn is_another_build(&self, hub: Build) -> bool {
        self.build.get().is_some_and(|build| build.as_deref() != Some(hub.version()))
    }

    /// A hub that connects to it again needs this to send the rest and no more. `None` before its hello.
    pub(crate) fn reports_what_it_holds(&self) -> Option<bool> {
        self.reports.get().copied()
    }

    pub(crate) fn check_handoff(&self, agent: protocol::model::AgentKind) -> Result<(), ApiError> {
        if self.takes_history.get().is_some_and(|agents| agents.contains(&agent)) {
            Ok(())
        } else {
            Err(ApiError::new(
                ErrorCode::Unsupported,
                "update the workspace’s worker to start a conversation with recent chat history",
            ))
        }
    }

    pub(crate) fn build(&self) -> &str {
        self.said_build().unwrap_or("one from before workers said")
    }

    /// `None` before its hello.
    pub(crate) fn version(&self) -> Option<u32> {
        self.version.get().copied()
    }

    /// `None` before its hello, and where it named none.
    pub(crate) fn said_build(&self) -> Option<&str> {
        self.build.get().and_then(Option::as_deref)
    }

    pub(crate) fn calls_under_way(&self) -> usize {
        self.calls.waiting() + self.streams.get().map_or(0, connection_rpc::Calls::waiting)
    }

    pub(crate) fn is_current(
        self: &Arc<Self>,
        workers: &HashMap<WorkspaceId, Arc<WorkerLink>>,
        id: &WorkspaceId,
    ) -> bool {
        workers.get(id).is_some_and(|current| Arc::ptr_eq(current, self))
    }

    /// The worker dialed the hub, and neither said goodbye, so it may be running yet, and dials again.
    pub(crate) fn connection_dropped(&self) -> bool {
        matches!(self.carrier, Carrier::Dialed(_)) && !self.stopping.load(Ordering::SeqCst)
    }

    pub(crate) fn note_dropped(&self) {
        self.dropped.store(true, Ordering::SeqCst);
    }

    pub(crate) fn was_dropped(&self) -> bool {
        self.dropped.load(Ordering::SeqCst)
    }

    pub(crate) fn is_open(&self) -> bool {
        !*self.closed.borrow() && self.calls.is_open()
    }

    /// It stops its agents, flushes, and exits.
    pub(crate) async fn close(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        // Not waited for, since its reply can't come before what's ahead of it, such as an agent's last output.
        let _ = self.send(Stop).await;
        self.calls.close();
    }

    /// Leaves the worker without asking it to stop, so it carries on for the next hub, once it has let go of what this
    /// hub has recorded, or `deadline` has passed.
    pub(crate) async fn leave(self: &Arc<Self>, hub: &Arc<Hub>, deadline: Instant) {
        self.left.store(true, Ordering::SeqCst);
        self.stopping.store(true, Ordering::SeqCst);
        match tokio::time::timeout_at(deadline, self.acks.tell_and_wait(hub, self)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                warn!(
                    name: "worker.recorded_untold",
                    error = e.message,
                    "Couldn't tell a worker what was recorded as this hub leaves it"
                );
            }
            Err(_) => {
                warn!(
                    name: "worker.recorded_unheard",
                    "A worker didn't say in time that it had let go of what this hub recorded"
                );
            }
        }
        self.calls.close();
    }

    pub(crate) async fn stop(&self, grace: Duration) {
        self.close().await;
        self.carrier.end(grace).await;
    }

    /// Its provider ends the worker.
    pub(crate) fn kill(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.calls.close();
        self.carrier.kill();
    }

    pub(crate) async fn running_agents(&self) -> Result<Vec<RunningAgent>, ApiError> {
        Ok(self.call(RunningAgents).await?.agents)
    }

    /// The newest if several.
    pub(crate) async fn held_runs(&self) -> HashMap<SessionId, RunId> {
        reading::newest_runs(self.held.lock().await.iter().flatten())
    }

    pub(crate) async fn wait_closed(&self) {
        let mut closed = self.closed.subscribe();
        let _ = closed.wait_for(|done| *done).await;
    }
}

impl fmt::Display for WorkerLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.said_build() {
            Some(build) => write!(f, "worker link {} of build {build}", self.id),
            None => write!(f, "worker link {}", self.id),
        }
    }
}

/// A link being opened, which is killed as this goes unless its worker was greeted. Until then nothing holds the link
/// but the tasks that read and write it, so one whose opening is dropped partway, as a chat's is when the chat ends,
/// would otherwise stay connected to its worker with nothing to end either.
struct Ungreeted<'a>(Option<&'a WorkerLink>);

impl Ungreeted<'_> {
    fn greeted(mut self) {
        self.0 = None;
    }
}

impl Drop for Ungreeted<'_> {
    fn drop(&mut self) {
        if let Some(link) = self.0 {
            link.kill();
        }
    }
}
