//! What came of a prompt the hub handed to the chat's worker.

use protocol::capability::settings::Settings;
use protocol::event::{EventBody, ExitReason, NoticeLevel};
use protocol::model::{ChatId, ClientMessageId, PromptDrop, RunId, Seq};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::{PromptFailure, WorkerEvent};

use super::super::chats::set_settings;
use super::super::events::insert_scheduled;
use super::super::prompts::settled_on;
use super::super::{Fact, StoreError};
use super::Commit;
use super::asking::log_drop;
use super::reporting::Recorder;
use super::rows::{read_prompt, settle_prompt};
use crate::scheduling::{Attempt, Disposition, Ending, Failure, PromptRecord};

impl Recorder<'_, '_> {
    /// The prompt whose attempt the worker has said the outcome of, which ends the handoff.
    pub(super) fn answered(&mut self, prompt: &ClientMessageId) -> Result<Option<PromptRecord>, StoreError> {
        self.saved.handoff.take_if(|handoff| handoff == prompt);
        read_prompt(self.tx, self.chat, prompt)
    }

    /// The last worker may have given the prompt to its agent, and nothing this one says can tell.
    pub(super) fn lost_the_handoff(&mut self, event: &WorkerEvent) -> Result<(), StoreError> {
        let Some(prompt) = self.saved.handoff.take() else { return Ok(()) };
        let Some(prompt) = read_prompt(self.tx, self.chat, &prompt)? else { return Ok(()) };
        self.failed(
            event,
            prompt,
            &PromptFailure::Unconfirmed("the worker was lost before it said whether the agent took the prompt".into()),
        )
    }

    pub(super) fn accepted(&mut self, prompt: PromptRecord, run: RunId) -> Result<(), StoreError> {
        let disposition = match prompt.disposition {
            Disposition::Pending => Disposition::Delivered,
            Disposition::Queued
            | Disposition::Delivered
            | Disposition::Ended { how: Ending::Failed(_) | Ending::Withdrawn(Attempt::Accepted) | Ending::Removed } => {
                return Ok(());
            }
            Disposition::Ended { how: Ending::Withdrawn(_) } => withdrawn(Attempt::Accepted),
        };
        if self.is_the_chats(run)
            && let Some(ModelSelection { model, effort, speed, .. }) = prompt.prompt.selection.as_deref().cloned()
        {
            let settings =
                Settings { model: Some(model), effort: Some(effort), speed: Some(speed), ..Settings::default() };
            set_settings(self.tx, self.chat, &settings, None, false)?;
        }
        if let Some(logged) = prompt.logged {
            self.log(Some(run), &EventBody::PromptTaken { prompt: logged })?;
        }
        self.settle(&PromptRecord { disposition, ..prompt })
    }

    /// One the person still wants stays first in the queue.
    pub(super) fn blocked(&mut self, prompt: PromptRecord) -> Result<(), StoreError> {
        if prompt.disposition != withdrawn(Attempt::Unknown) {
            return Ok(());
        }
        log_drop(self.tx, self.chat, self.now, &prompt)?;
        self.settle(&PromptRecord { disposition: withdrawn(Attempt::NotDelivered), ..prompt })
    }

    pub(super) fn failed(
        &mut self,
        event: &WorkerEvent,
        prompt: PromptRecord,
        failure: &PromptFailure,
    ) -> Result<(), StoreError> {
        let (disposition, logged) = if prompt.disposition == Disposition::Pending {
            if let PromptFailure::Launch(cause) = failure {
                self.fail(Failure::Launch { cause: cause.clone() });
            }
            let logged = log_failure(self.tx, self.chat, self.now, &prompt, failure)?;
            (Disposition::Ended { how: Ending::Failed(failure.clone()) }, logged)
        } else if prompt.disposition == withdrawn(Attempt::Unknown) {
            // Withdrawing it already said that nobody knew whether the agent had it.
            if !matches!(failure, PromptFailure::Unconfirmed(_)) {
                log_drop(self.tx, self.chat, self.now, &prompt)?;
            }
            (withdrawn(Attempt::Failed(failure.clone())), prompt.logged)
        } else {
            return Ok(());
        };
        if let Some(logged) = logged {
            self.tell(event, logged)?;
        }
        self.settle(&PromptRecord { disposition, ..prompt })
    }

    fn settle(&mut self, prompt: &PromptRecord) -> Result<(), StoreError> {
        settle_prompt(self.tx, self.chat, prompt)?;
        self.tx.changed(Fact::Work);
        self.tx.told(settled_on(self.tx, self.chat, prompt, PromptDrop::NotTaken, self.now)?);
        self.saved.queue.retain(|waiting| waiting.id != prompt.id);
        Ok(())
    }
}

fn withdrawn(attempt: Attempt) -> Disposition {
    Disposition::Ended { how: Ending::Withdrawn(attempt) }
}

/// Says in the transcript that a prompt someone still wanted didn't go, and why. `None` for one that isn't in it.
fn log_failure(
    tx: &Commit<'_>,
    chat: &ChatId,
    now: i64,
    prompt: &PromptRecord,
    failure: &PromptFailure,
) -> Result<Option<Seq>, StoreError> {
    let Some(logged) = prompt.logged else { return Ok(None) };
    let why = match failure {
        PromptFailure::Unconfirmed(_) => EventBody::PromptUnconfirmed { prompt: logged, withdrawn: false },
        PromptFailure::Rejected(why) => {
            log_drop(tx, chat, now, prompt)?;
            EventBody::Notice { level: NoticeLevel::Error, message: why.clone(), subagent: None }
        }
        PromptFailure::Launch(why) => {
            log_drop(tx, chat, now, prompt)?;
            let (reason, stderr_tail) = (ExitReason::StartFailed, vec![why.clone()]);
            EventBody::AgentExited { reason, code: None, signal: None, stderr_tail }
        }
    };
    insert_scheduled(tx, chat, now, None, &why, None).map(Some)
}
