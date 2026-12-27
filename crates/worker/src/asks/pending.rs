use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::computer::CommandToolName;
use protocol::event::diagnostic::LoginError;
use protocol::model::SessionId;
use protocol::rpc::Retry;
use protocol::worker::{
    Answer, Ask, AskAnswer, AskId, AskOutcome, AskReply, ForwardMcp, ReadToolFiles, RenewAgentLogin, RenewedLogin,
    TOOL_FILE_TRANSFER, WorkerAsk, WorkerFrame,
};
use tokio::sync::{mpsc, oneshot};
use tracing::warn;

use crate::serve::{HubConnection, Outbox};

/// A hub answers most asks in seconds, even when it reads GitHub.
const ANSWER_TIMEOUT: Duration = Duration::from_mins(1);

/// Making or removing a worktree can take minutes, for a fetch, a large checkout and copying ignored files, and the hub
/// has a removal and an add wait for each other. A call of the browser's tools is waited for longer than any CLI waits
/// for one by default, as `docs/reference/` says of each, so a first call still waiting for the hub to download Chrome
/// and start it is ended by the CLI's own limit.
const SLOW: u32 = 10;

/// History and permission to use an app come from the hub's own records. Allow 5 seconds so a lost hub
/// can't hold up other launches or use up the time the CLI gives a tool call.
const AT_ONCE: u32 = 12;

pub(crate) struct Asks {
    pub(super) patience: Duration,
    pub(super) next: AtomicU64,
    /// `None` once the worker is stopping, so nothing waits for an answer that won't come.
    pub(super) pending: Mutex<Option<Pending>>,
    frames: mpsc::Sender<QueuedAsk>,
}

#[derive(Default)]
pub(super) struct Pending {
    connection: Option<HubConnection>,
    durable: bool,
    pub(super) waiting: HashMap<AskId, Waiting>,
}

/// An ask can spend a whole reconnect in the queue. Only `ask_again` decides what reaches the next hub.
#[derive(Debug)]
pub(crate) struct QueuedAsk {
    connection: Option<HubConnection>,
    pub(crate) frame: WorkerFrame,
}

impl QueuedAsk {
    pub(crate) async fn send(self, outbox: &Outbox) {
        if let Some(connection) = self.connection {
            outbox.send_to(connection, self.frame, None).await;
        }
    }
}

/// Kept to ask again of a hub that connects meanwhile.
pub(super) struct Waiting {
    pub(super) answered: oneshot::Sender<Result<AskOutcome, Unheard>>,
    pub(super) session_id: SessionId,
    pub(super) ask: WorkerAsk,
    operation_id: Option<protocol::model::RpcId>,
    files: Option<ToolCall>,
}

pub(super) struct ToolCall {
    worktree: PathBuf,
    reading: bool,
}

/// Why the hub's answer didn't come, unlike the hub refusing, which is its answer.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unheard {
    #[error("the worker lost its hub")]
    Gone,
    #[error("the connection was lost and the hub may already have done that")]
    Uncertain,
    #[error("the hub didn't answer within {0:?}")]
    Late(Duration),
}

impl From<Unheard> for ApiError {
    fn from(unheard: Unheard) -> Self {
        Self::new(ErrorCode::Unavailable, unheard.to_string())
    }
}

impl Asks {
    pub(crate) fn new(frames: mpsc::Sender<QueuedAsk>) -> Self {
        Self::waiting_at_most(ANSWER_TIMEOUT, frames)
    }

    pub(crate) fn waiting_at_most(patience: Duration, frames: mpsc::Sender<QueuedAsk>) -> Self {
        Self { patience, next: AtomicU64::new(1), pending: Mutex::new(Some(Pending::default())), frames }
    }

    /// An answer of another kind, which only a wrong hub sends, fails here.
    pub(crate) async fn ask<A: Ask>(&self, session_id: SessionId, ask: A) -> Result<A::Answer, ApiError> {
        self.heard(session_id, ask).await?
    }

    /// As [`Asks::ask`], for an asker that does something else when the hub refuses than when it doesn't answer.
    pub(crate) async fn heard<A: Ask>(
        &self,
        session_id: SessionId,
        ask: A,
    ) -> Result<Result<A::Answer, ApiError>, Unheard> {
        let outcome = self.reply_to(session_id, ask.into_ask(), None).await?;
        Ok(outcome.into_result().and_then(read::<A>))
    }

    pub(crate) async fn renew_login(
        &self,
        session: SessionId,
        ask: RenewAgentLogin,
    ) -> Result<RenewedLogin, LoginError> {
        match self.heard(session, ask).await {
            Ok(Ok(login)) => Ok(login),
            Ok(Err(error)) => {
                if matches!(error.code, ErrorCode::Conflict | ErrorCode::NotFound | ErrorCode::Unauthorized) {
                    Err(LoginError::Account)
                } else {
                    Err(LoginError::Renewal)
                }
            }
            Err(Unheard::Late(_)) => Err(LoginError::Timeout),
            Err(Unheard::Gone | Unheard::Uncertain) => Err(LoginError::Unreachable),
        }
    }

    pub(crate) async fn forward(
        &self,
        session_id: SessionId,
        worktree: &Path,
        request: ForwardMcp,
    ) -> Result<Result<protocol::mcp::Response, ApiError>, Unheard> {
        let files = ToolCall { worktree: worktree.to_owned(), reading: false };
        let outcome = self.reply_to(session_id, request.into_ask(), Some(files)).await?;
        Ok(outcome.into_result().and_then(read::<ForwardMcp>))
    }

    /// Only an outstanding POST can ask for files. A new run may already have replaced this session's caller.
    pub(crate) fn tool_worktree(&self, request: &ReadToolFiles) -> Option<PathBuf> {
        let mut pending = self.pending.lock();
        let waiting = pending.as_mut()?.waiting.values_mut().find(|waiting| {
            waiting.session_id == request.session_id
                && matches!(&waiting.ask, WorkerAsk::ForwardMcp(sent) if sent.key == request.key)
        })?;
        let files = waiting.files.as_mut()?;
        files.reading = true;
        Some(files.worktree.clone())
    }

    /// Sending counts as waiting, since the way to the hub is shared with everything the agents say.
    pub(super) async fn reply_to(
        &self,
        session_id: SessionId,
        ask: WorkerAsk,
        files: Option<ToolCall>,
    ) -> Result<AskOutcome, Unheard> {
        let id = AskId::new(self.next.fetch_add(1, Ordering::Relaxed));
        let (answered, answer) = oneshot::channel();

        // Forgets it however this ends, including when whoever asked stops waiting.
        let _forget = Forget { asks: self, id };
        let patience = self.patience_for(&ask);
        let asking = async {
            let permit = self.frames.reserve().await.map_err(|_| Unheard::Gone)?;
            {
                let mut pending = self.pending.lock();
                let pending = pending.as_mut().ok_or(Unheard::Gone)?;
                let operation_id =
                    if pending.durable { ask.operation_id(|| uuid::Uuid::new_v4().to_string()) } else { None };
                let waiting = Waiting {
                    files,
                    answered,
                    operation_id: operation_id.clone(),
                    session_id: session_id.clone(),
                    ask: ask.clone(),
                };
                pending.waiting.insert(id, waiting);
                let frame = WorkerFrame::Ask { id, operation_id, session_id, ask };
                permit.send(QueuedAsk { connection: pending.connection, frame });
            }
            answer.await.map_err(|_| Unheard::Gone)?
        };
        tokio::pin!(asking);
        if let Ok(answer) = tokio::time::timeout(patience, &mut asking).await {
            return answer;
        }
        // A file transfer is part of this call. Allow for it once, even across hub replacements.
        let reading = self
            .pending
            .lock()
            .as_ref()
            .and_then(|pending| pending.waiting.get(&id))
            .and_then(|waiting| waiting.files.as_ref())
            .is_some_and(|files| files.reading);
        if !reading {
            return Err(Unheard::Late(patience));
        }
        tokio::time::timeout(TOOL_FILE_TRANSFER, asking)
            .await
            .map_err(|_| Unheard::Late(patience + TOOL_FILE_TRANSFER))?
    }

    pub(super) fn patience_for(&self, ask: &WorkerAsk) -> Duration {
        match ask {
            WorkerAsk::CreateWorktree(_) | WorkerAsk::RemoveWorktree(_) | WorkerAsk::Browser(_) => self.patience * SLOW,
            WorkerAsk::ForwardMcp(call) if call.waits_for_review() => self.patience + protocol::worker::PROJECT_REVIEW,
            WorkerAsk::ForwardMcp(_)
            | WorkerAsk::PullRequest
            | WorkerAsk::StartPullRequestWait(_)
            | WorkerAsk::PullRequests(_)
            | WorkerAsk::Wait(_)
            | WorkerAsk::CancelWait(_)
            | WorkerAsk::StartFollow(_)
            | WorkerAsk::StopFollow(_)
            | WorkerAsk::ListWorktrees
            | WorkerAsk::DiffComments
            | WorkerAsk::Propose(_)
            | WorkerAsk::Revise(_)
            | WorkerAsk::Withdraw(_)
            | WorkerAsk::ReadProposal(_)
            | WorkerAsk::ListWorkspaces(_)
            | WorkerAsk::ReadWorkspace(_)
            | WorkerAsk::ReadChat(_)
            | WorkerAsk::ReadTranscript(_)
            | WorkerAsk::ReadPrompts(_)
            | WorkerAsk::ReadWorkspaceDiff(_)
            | WorkerAsk::ReadProject
            | WorkerAsk::RenewAgentLogin(_)
            | WorkerAsk::RenewToolServer(_)
            | WorkerAsk::AskForToolAccess(_)
            | WorkerAsk::StartWorkspace(_)
            | WorkerAsk::Unknown => self.patience,
            WorkerAsk::Computer(_) | WorkerAsk::RecoverHistory(_) => self.patience / AT_ONCE,
        }
    }

    pub(crate) fn answer(&self, answer: AskAnswer) {
        let waiting = self.pending.lock().as_mut().and_then(|pending| pending.waiting.remove(&answer.answer));
        if let Some(waiting) = waiting {
            let _ = waiting.answered.send(Ok(answer.outcome));
        }
    }

    /// The last hub may have acted on an ask without answering it. Only the first answer to a replay is taken.
    pub(crate) async fn ask_again(&self, connection: Option<HubConnection>, durable: bool) {
        let again = {
            let mut pending = self.pending.lock();
            let Some(pending) = pending.as_mut() else { return };
            // Goes at worker protocol 7 with the JSON connection. A hub on 6 can omit the offer.
            pending.durable = durable;
            pending.connection = connection;
            for (_, waiting) in pending.waiting.extract_if(|_, waiting| {
                if waiting.operation_id.is_some() {
                    return !durable;
                }
                waiting.ask.retry() == Retry::Never || only_once(&waiting.ask)
            }) {
                let _ = waiting.answered.send(Err(Unheard::Uncertain));
            }
            pending.waiting.keys().copied().collect::<Vec<_>>()
        };
        for id in again {
            let Ok(permit) = self.frames.reserve().await else { return };
            // An answer or a timeout can arrive while the channel is full.
            if let Some(waiting) = self.pending.lock().as_ref().and_then(|pending| pending.waiting.get(&id)) {
                let frame = WorkerFrame::Ask {
                    id,
                    operation_id: waiting.operation_id.clone(),
                    session_id: waiting.session_id.clone(),
                    ask: waiting.ask.clone(),
                };
                permit.send(QueuedAsk { connection, frame });
            }
        }
    }

    /// Whatever waits for an answer fails now, and so does anything asked from here on.
    pub(crate) fn close(&self) {
        self.pending.lock().take();
    }
}

/// Whether it changes something outside the hub, which a fresh hub can't tell whether the last one already did.
fn only_once(ask: &WorkerAsk) -> bool {
    matches!(ask, WorkerAsk::Browser(action) if action.tool.changes())
        || matches!(ask, WorkerAsk::ForwardMcp(request) if request.calls(CommandToolName::Run.name()))
}

fn read<A: Ask>(reply: AskReply) -> Result<A::Answer, ApiError> {
    A::Answer::read(reply).map_err(|reply| {
        warn!(
            name: "ask.answered_otherwise",
            asked_for = std::any::type_name::<A::Answer>(),
            answered = reply.kind(),
            "The hub answered with another kind of answer than was asked for"
        );
        ApiError::new(ErrorCode::Internal, "the hub answered with another kind of answer than was asked for")
    })
}

struct Forget<'a> {
    pub(super) asks: &'a Asks,
    pub(super) id: AskId,
}

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        if let Some(pending) = self.asks.pending.lock().as_mut() {
            pending.waiting.remove(&self.id);
        }
    }
}
