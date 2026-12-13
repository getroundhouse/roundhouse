use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::SessionId;
use protocol::worker::{Answer, Ask, AskAnswer, AskId, AskOutcome, AskReply, WorkerAsk, WorkerFrame};
use tokio::sync::{mpsc, oneshot};
use tracing::warn;

/// A hub answers most asks in seconds, even when it reads GitHub.
const ANSWER_TIMEOUT: Duration = Duration::from_mins(1);

/// Making or removing a worktree can take minutes, for a fetch, a large checkout and copying ignored files, and the hub
/// has a removal and an add wait for each other. A call of the browser's tools is waited for longer than any CLI waits
/// for one by default, as `docs/reference/` says of each, so a first call still waiting for the hub to download Chrome
/// and start it is ended by the CLI's own limit.
const SLOW: u32 = 10;

/// For the ask before each use of an app, which the hub answers from what it holds, at once. The call it comes before
/// has its helper's limits to end inside the 60 seconds Claude gives a tool call, so the ask has only 5 of them.
const AT_ONCE: u32 = 12;

pub(crate) struct Asks {
    pub(super) patience: Duration,
    pub(super) next: AtomicU64,
    /// `None` once the worker is stopping, so nothing waits for an answer that won't come.
    pub(super) waiting: Mutex<Option<HashMap<AskId, Waiting>>>,
    pub(super) frames: mpsc::Sender<WorkerFrame>,
}

/// Kept to ask again of a hub that connects meanwhile.
pub(super) struct Waiting {
    pub(super) answered: oneshot::Sender<AskOutcome>,
    pub(super) session_id: SessionId,
    pub(super) ask: WorkerAsk,
}

/// Why the hub's answer didn't come, unlike the hub refusing, which is its answer.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unheard {
    #[error("the worker lost its hub")]
    Gone,
    #[error("the hub didn't answer within {0:?}")]
    Late(Duration),
}

impl From<Unheard> for ApiError {
    fn from(unheard: Unheard) -> Self {
        Self::new(ErrorCode::Unavailable, unheard.to_string())
    }
}

impl Asks {
    pub(crate) fn new(frames: mpsc::Sender<WorkerFrame>) -> Self {
        Self::waiting_at_most(ANSWER_TIMEOUT, frames)
    }

    pub(crate) fn waiting_at_most(patience: Duration, frames: mpsc::Sender<WorkerFrame>) -> Self {
        Self { patience, next: AtomicU64::new(1), waiting: Mutex::new(Some(HashMap::new())), frames }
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
        let outcome = self.reply_to(session_id, ask.into_ask()).await?;
        Ok(outcome.into_result().and_then(read::<A>))
    }

    /// Sending counts as waiting, since the way to the hub is shared with everything the agents say.
    pub(super) async fn reply_to(&self, session_id: SessionId, ask: WorkerAsk) -> Result<AskOutcome, Unheard> {
        let id = AskId::new(self.next.fetch_add(1, Ordering::Relaxed));
        let (answered, answer) = oneshot::channel();
        let waiting = Waiting { answered, session_id: session_id.clone(), ask: ask.clone() };
        self.waiting.lock().as_mut().ok_or(Unheard::Gone)?.insert(id, waiting);
        // Forgets it however this ends, including when whoever asked stops waiting.
        let _forget = Forget { asks: self, id };
        let patience = self.patience_for(&ask);
        let asking = async {
            self.frames.send(WorkerFrame::Ask { id, session_id, ask }).await.map_err(|_| Unheard::Gone)?;
            answer.await.map_err(|_| Unheard::Gone)
        };
        tokio::time::timeout(patience, asking).await.map_err(|_| Unheard::Late(patience))?
    }

    pub(super) fn patience_for(&self, ask: &WorkerAsk) -> Duration {
        match ask {
            WorkerAsk::CreateWorktree(_) | WorkerAsk::RemoveWorktree(_) | WorkerAsk::Browser(_) => self.patience * SLOW,
            WorkerAsk::PullRequest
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
            | WorkerAsk::ReadProject
            | WorkerAsk::RenewAgentLogin(_)
            | WorkerAsk::RenewToolServer(_)
            | WorkerAsk::AskForToolAccess(_)
            | WorkerAsk::StartWorkspace(_)
            | WorkerAsk::Unknown => self.patience,
            WorkerAsk::Computer(_) => self.patience / AT_ONCE,
        }
    }

    pub(crate) fn answer(&self, answer: AskAnswer) {
        let waiting = self.waiting.lock().as_mut().and_then(|waiting| waiting.remove(&answer.answer));
        if let Some(waiting) = waiting {
            let _ = waiting.answered.send(answer.outcome);
        }
    }

    /// The last hub may not have heard or answered these, so every ask has to be safe to ask twice. Only the first
    /// answer reaches whoever asked.
    pub(crate) async fn ask_again(&self) {
        let again: Vec<_> = self
            .waiting
            .lock()
            .iter()
            .flatten()
            .map(|(id, waiting)| WorkerFrame::Ask {
                id: *id,
                session_id: waiting.session_id.clone(),
                ask: waiting.ask.clone(),
            })
            .collect();
        for ask in again {
            if self.frames.send(ask).await.is_err() {
                return;
            }
        }
    }

    /// Whatever waits for an answer fails now, and so does anything asked from here on.
    pub(crate) fn close(&self) {
        self.waiting.lock().take();
    }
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
        if let Some(waiting) = self.asks.waiting.lock().as_mut() {
            waiting.remove(&self.id);
        }
    }
}
