use std::sync::Weak;

use protocol::frame;
use protocol::model::WorkspaceId;
use protocol::worker::WorkerRequest;
use tokio::sync::oneshot;
use tokio::time::Instant;

use super::following::{Following, SET_WITHIN, Servers};
use super::*;
use crate::frames::FrameReader;

impl WorkerLink {
    /// Leaves a call unanswered where `answer` gives `None`. Once the link is closed, or `answer` panics, it goes as a
    /// worker that exited would, so a test fails rather than waiting for ever.
    pub(crate) fn answering(
        answer: impl Fn(WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + 'static,
    ) -> Arc<WorkerLink> {
        Self::answering_as(ChildProcess::already_exited(), answer)
    }

    pub(crate) fn answering_until_killed(
        answer: impl Fn(WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + 'static,
    ) -> Arc<WorkerLink> {
        Self::answering_as(ChildProcess::until_killed(), answer)
    }

    pub(crate) fn answering_in_time(
        answer: impl Fn(WorkerRequest) -> Option<Answer> + Send + 'static,
    ) -> Arc<WorkerLink> {
        Self::stand_in(versions::WORKERS.newest, ChildProcess::already_exited(), move |request| {
            answer(serde_json::from_value(request).expect("the hub sends requests"))
        })
    }

    pub(crate) async fn set_as_opened(self: &Arc<Self>, hub: &Arc<Hub>, workspace_id: WorkspaceId) {
        let project = hub.workspace(&workspace_id).await.unwrap().project_id;
        let mut servers = Following::new(Arc::clone(self), Servers::new(hub.sent_tool_servers(), project));
        let answer = servers.queue().await.unwrap();
        servers.answered(answer, Instant::now() + SET_WITHIN).await.unwrap();
        tokio::spawn(Arc::clone(hub).reconnect_as_changed(workspace_id, Arc::clone(self)));
        tokio::spawn(servers.follow());
    }

    fn answering_as(
        process: ChildProcess,
        answer: impl Fn(WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + 'static,
    ) -> Arc<WorkerLink> {
        Self::stand_in(versions::WORKERS.newest, process, move |request| {
            answer(serde_json::from_value(request).expect("the hub sends requests")).map(Answer::Now)
        })
    }

    pub(crate) fn of_build(self: Arc<Self>, build: &str) -> Arc<Self> {
        self.build.set(Some(build.to_string())).expect("a stand-in says no hello");
        self
    }

    /// Protocol 5, the version before this one.
    pub(crate) fn answering_previous(
        answer: impl Fn(WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + 'static,
    ) -> Arc<WorkerLink> {
        Self::stand_in(protocol::worker::previous::VERSION, ChildProcess::already_exited(), move |request| {
            answer(serde_json::from_value(request).expect("the hub sends requests")).map(Answer::Now)
        })
    }

    fn stand_in(
        version: u32,
        process: ChildProcess,
        answer: impl Fn(serde_json::Value) -> Option<Answer> + Send + 'static,
    ) -> Arc<WorkerLink> {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let link = Arc::new(WorkerLink {
            id: WorkerLinkId::next(),
            calls: Calls::new(Box::new(ours)),
            closed: watch::channel(false).0,
            kept: AtomicBool::new(false),
            carrier: super::carrier::Carrier::Command(process),
            held: AsyncMutex::new(None),
            acks: Acks::default(),
            left: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
            build: OnceLock::new(),
            version: OnceLock::from(version),
            streams: OnceLock::new(),
            reports: OnceLock::new(),
            takes_history: OnceLock::new(),
            tool_servers: watch::Sender::default(),
        });
        let gone = Gone(Arc::downgrade(&link));
        tokio::spawn(async move {
            let mut calls = FrameReader::new(theirs);
            while let Ok(Some(line)) = calls.next().await {
                let Call { id, request } = frame::decode(line).expect("the hub sends calls");
                // Every call the hub sent reaches the stand-in, as everything written to a worker's stdin before it
                // closed reaches the worker, though the link may have gone since. Only the reply has nowhere to go
                // then.
                let answered = answer(request);
                let Some(link) = gone.0.upgrade() else { continue };
                match answered {
                    None => {}
                    Some(Answer::Now(outcome)) => link.calls.reply(id, outcome),
                    Some(Answer::Later(outcome)) => {
                        let link = Arc::downgrade(&link);
                        tokio::spawn(async move {
                            if let (Ok(outcome), Some(link)) = (outcome.await, link.upgrade()) {
                                link.calls.reply(id, outcome);
                            }
                        });
                    }
                }
            }
        });
        link
    }
}

pub(crate) enum Answer {
    Now(Result<WorkerResponse, ApiError>),
    /// Answering the calls after it meanwhile, as a real worker's answer can be on its way.
    Later(oneshot::Receiver<Result<WorkerResponse, ApiError>>),
}

#[derive(serde::Deserialize)]
struct Call {
    id: u64,
    request: serde_json::Value,
}

struct Gone(Weak<WorkerLink>);

impl Drop for Gone {
    fn drop(&mut self) {
        if let Some(link) = self.0.upgrade() {
            link.calls.end();
            link.closed.send_replace(true);
        }
    }
}

/// Every call the hub sends a stand-in reaches it, even once the link has gone, as the `Stop` the hub sends a worker
/// it has let go of does, with nothing waiting for its reply.
#[tokio::test]
async fn a_call_sent_before_its_link_goes_reaches_the_stand_in() {
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let kept = asked.clone();
    let link = WorkerLink::answering(move |request| {
        kept.lock().push(request);
        Some(Ok(WorkerResponse::Ok))
    });

    link.close().await;
    drop(link);

    waiting::task::until(Duration::from_secs(10), "the stand-in to be asked to stop", || {
        asked.lock().iter().any(|request| matches!(request, WorkerRequest::Stop))
    })
    .await;
}
