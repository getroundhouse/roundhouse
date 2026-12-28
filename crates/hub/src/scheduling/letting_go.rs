//! Whoever waits for a chat's run to end so that another can take its place. If the hub goes first, the person asks
//! again.

use hub_scheduling::{Kept, SessionControl};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::RunId;
use protocol::worker::sessions::EndRunOutcome;
use tokio::sync::oneshot;

use super::SubmitError;
use super::dispatch::Dispatch;
use super::handle::SessionHandle;
use super::link::Link;
use crate::store::StoreError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LetGo {
    /// The chat was on another run, or on none.
    NotRunning,
    /// `waiting` is whether the agent was idle until something it waits for, which only another run can hear of.
    Ended { waiting: bool },
}

type Ended = oneshot::Sender<Result<(), Kept>>;

/// Why a run is to go, which a refusal says and the chat's diagnostics may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    Restart,
    AnotherAccount,
    FreshContext,
}

impl Why {
    fn at_work(self) -> &'static str {
        match self {
            Self::Restart => "restarting the agent stops it, and it's at work",
            Self::AnotherAccount => "moving the chat to another account stops its agent, which is at work",
            Self::FreshContext => "the agent is still at work",
        }
    }
}

/// All for one run, the chat's.
#[derive(Default)]
pub(super) struct Waiters(Vec<(RunId, Ended)>);

impl SessionHandle {
    /// Returns once the hub has recorded that the run has gone. If the agent is at work, only `force` ends it, and
    /// without that this fails with `NeedsForce`, having changed nothing.
    pub(crate) async fn let_go_of(&self, run: RunId, force: bool, why: Why) -> Result<LetGo, ApiError> {
        let (ended, told) = oneshot::channel();
        let begun = self.work(move |dispatch, link| dispatch.let_go_of(run, force, why, ended, link)).await?;
        let Some(waiting) = begun.map_err(|kept| refusal(kept, why))? else { return Ok(LetGo::NotRunning) };
        told.await.map_err(|_| SubmitError::Closing)?.map_err(|kept| refusal(kept, why))?;
        Ok(LetGo::Ended { waiting })
    }
}

fn refusal(kept: Kept, why: Why) -> ApiError {
    match kept {
        Kept::AtWork => ApiError::new(ErrorCode::NeedsForce, why.at_work()),
        Kept::Stopping => ApiError::new(ErrorCode::Conflict, hub_scheduling::Refusal::Stopping.to_string()),
        Kept::Unreachable => ApiError::new(ErrorCode::Conflict, "the agent's machine can't be reached"),
        Kept::Failed(cause) => ApiError::new(ErrorCode::Worker, cause),
    }
}

impl Dispatch {
    fn let_go_of(
        &mut self,
        run: RunId,
        force: bool,
        why: Why,
        ended: Ended,
        link: Option<&Link>,
    ) -> Result<Result<Option<bool>, Kept>, StoreError> {
        let going = match self.facts_on(link)?.let_go(run, force) {
            Ok(Some(going)) => going,
            Ok(None) => return Ok(Ok(None)),
            Err(kept) => return Ok(Err(kept)),
        };
        if why == Why::Restart {
            self.store.log_restart(&mut self.chat, run)?;
        }
        self.memory.let_go(going.request);
        self.letting_go.0.push((run, ended));
        Ok(Ok(Some(going.waiting)))
    }

    /// The run can also end by itself, or a stop can take over.
    pub(super) fn settle_letting_go(&mut self) -> Result<(), StoreError> {
        let Some((run, _)) = self.letting_go.0.first() else { return Ok(()) };
        let saved = self.chat.read(&self.store)?;
        if saved.runs(*run).is_none() {
            self.let_go_ended(&Ok(()));
        } else if matches!(saved.control, SessionControl::Stopping { .. }) {
            self.let_go_ended(&Err(Kept::Stopping));
        }
        Ok(())
    }

    pub(super) fn end_run_answered(&mut self, run: RunId, outcome: &EndRunOutcome) {
        if let Some(ended) = self.memory.answered(run, outcome) {
            self.let_go_ended(&ended);
        }
    }

    pub(super) fn let_go_ended(&mut self, how: &Result<(), Kept>) {
        self.memory.keep();
        for (_, ended) in self.letting_go.0.drain(..) {
            let _ = ended.send(how.clone());
        }
    }
}
