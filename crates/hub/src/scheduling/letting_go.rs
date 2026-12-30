//! Whoever waits for a chat's run to end so that another can take its place. If the hub goes first, the person asks
//! again.

use hub_scheduling::{Kept, ScheduleControl};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::RunId;
use protocol::worker::executions::EndRunOutcome;
use tokio::sync::oneshot;

use super::SubmitError;
use super::dispatch::Dispatch;
use super::handle::SchedulerHandle;
use super::link::Link;
use crate::store::StoreError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LetGo {
    /// The chat was on another run, or on none.
    NotRunning,
    Interrupts {
        turn: bool,
        background: u32,
    },
    /// `waiting` is whether the agent was idle until something it waits for, which only another run can hear of.
    Ended {
        waiting: bool,
    },
}

type Ended = oneshot::Sender<Result<(), Kept>>;

/// Why a run is to go, which a refusal says and the chat's diagnostics may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    Restart,
    AnotherAccount,
    FreshContext,
}

/// All for one run, the chat's.
#[derive(Default)]
pub(super) struct Waiters(Vec<(RunId, Ended)>);

impl SchedulerHandle {
    /// Returns once the hub has recorded that the run has gone. If the agent is at work, only `force` ends it, and
    /// a restart or move without it reports what would be interrupted.
    pub(crate) async fn let_go_of(&self, run: RunId, force: bool, why: Why) -> Result<LetGo, ApiError> {
        let (ended, told) = oneshot::channel();
        let begun = self.work(move |dispatch, link| dispatch.let_go_of(run, force, why, ended, link)).await?;
        let kept = match begun {
            Ok(None) => return Ok(LetGo::NotRunning),
            Ok(Some(waiting)) => match told.await.map_err(|_| SubmitError::Closing)? {
                Ok(()) => return Ok(LetGo::Ended { waiting }),
                Err(kept) => kept,
            },
            Err(kept) => kept,
        };
        match kept {
            Kept::AtWork { .. } if why == Why::FreshContext => {
                Err(ApiError::new(ErrorCode::NeedsForce, "the agent is still at work"))
            }
            Kept::AtWork { turn, background } => Ok(LetGo::Interrupts { turn, background }),
            Kept::Stopping => Err(ApiError::new(ErrorCode::Conflict, hub_scheduling::Refusal::Stopping.to_string())),
            Kept::Unreachable => Err(ApiError::new(ErrorCode::Conflict, "the agent's machine can't be reached")),
            Kept::Failed(cause) => Err(ApiError::new(ErrorCode::Worker, cause)),
        }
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
        } else if matches!(saved.control, ScheduleControl::Stopping { .. }) {
            self.let_go_ended(&Err(Kept::Stopping));
        }
        Ok(())
    }

    pub(super) fn end_run_answered(&mut self, run: RunId, outcome: &EndRunOutcome) -> Result<(), StoreError> {
        if self.memory.answers(run, outcome) {
            let ended = match outcome {
                EndRunOutcome::Gone => Ok(()),
                EndRunOutcome::Failed(cause) => Err(Kept::Failed(cause.clone())),
                EndRunOutcome::Busy => self
                    .chat
                    .read(&self.store)?
                    .runs(run)
                    .map_or(Ok(()), |execution| Err(Kept::interrupting(execution))),
            };
            self.let_go_ended(&ended);
        }
        Ok(())
    }

    pub(super) fn let_go_ended(&mut self, how: &Result<(), Kept>) {
        self.memory.keep();
        for (_, ended) in self.letting_go.0.drain(..) {
            let _ = ended.send(how.clone());
        }
    }
}
