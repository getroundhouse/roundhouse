use protocol::event::{AgentTask, EventBody, ExitReason, TaskKind, TurnOutcome};
use protocol::model::RunId;
use protocol::worker::executions::{Execution, Foreground, Input, RunExit, WorkerEvent};

use super::super::{Fact, StoreError};
use super::reporting::Recorder;
use super::said::cancel_approvals;
use super::turns::turn_replied;
use crate::scheduling::{Failure, Hold, ScheduleControl};

impl Recorder<'_, '_> {
    pub(super) fn exited(
        &mut self,
        event: &WorkerEvent,
        run: RunId,
        (requested, during_a_turn): (bool, bool),
        exit: &RunExit,
    ) -> Result<(), StoreError> {
        cancel_approvals(self.tx, self.chat, self.now, Some(run))?;
        self.answers_missed(run)?;
        let reason = if requested { ExitReason::Requested } else { ExitReason::Unexpected };
        let (code, signal, stderr_tail) = (exit.code, exit.signal, exit.stderr_tail.clone());
        let seq = self.log(Some(run), &EventBody::AgentExited { reason, code, signal, stderr_tail })?;
        if !self.is_current(run) {
            return Ok(());
        }
        if during_a_turn && requested && self.saved.hold == Some(Hold::EndingForArchive) {
            // The archive cancelled the turn, and its agent went before it could say so.
            turn_replied(self.tx, self.chat, seq, TurnOutcome::Cancelled, false)?;
        }
        let tasks = self.saved.execution.as_ref().map_or_default(|execution| execution.tasks.as_slice());
        if !tasks.is_empty() {
            self.tx.changed(Fact::Tasks);
        }
        if during_a_turn || self.cuts_background_work_short(exit.stopped_work || any_work(tasks)) {
            self.tell(event, seq)?;
            self.fail(Failure::Exit { code, signal });
        }
        // The worker still owes its final execution report and may have a prompt to settle first.
        self.saved.execution = Some(Execution {
            run: None,
            foreground: Foreground::Terminating { turn: None },
            input: Input::Unavailable,
            tasks: Vec::new(),
        });
        Ok(())
    }

    /// Whether losing the run fails the chat, given whether it had any work in the background. Stop ends that work
    /// itself.
    pub(super) fn cuts_background_work_short(&self, had_work: bool) -> bool {
        had_work && matches!(self.saved.control, ScheduleControl::Active | ScheduleControl::Failed { .. })
    }
}

/// The hub keeps a wait, which can start the next run.
pub(super) fn any_work(tasks: &[AgentTask]) -> bool {
    tasks.iter().any(|task| task.kind != TaskKind::Wait)
}
