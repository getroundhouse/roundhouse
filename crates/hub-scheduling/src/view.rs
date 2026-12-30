use protocol::client::chat_controls::{ChatStatus, PromptDeliveryState, Waiting};
use protocol::client::window::PromptState;
use protocol::model::{ApprovalId, AskingToCompact, ClientMessageId};
use protocol::worker::executions::{Execution, Foreground};

use crate::{Facts, InMemory, Next, SavedSchedule, ScheduleControl, Scheduled, Stream, ToPrepare};

impl<P: Scheduled> Facts<'_, P> {
    pub fn stale(self) -> bool {
        self.stream != Stream::CaughtUp
            && self.saved.execution.as_ref().is_some_and(|e| e != &Execution::without_an_agent())
    }

    pub fn delivery(self) -> PromptDeliveryState {
        let saved = self.saved;
        let execution = saved.execution.as_ref();
        let suspended = match &saved.control {
            ScheduleControl::Failed { why } => Some(why.suspension()),
            ScheduleControl::Active | ScheduleControl::Stopping { .. } | ScheduleControl::Stopped => None,
        };
        PromptDeliveryState {
            has_pending: saved.has_pending(),
            waiting: self.waiting_for(),
            suspended,
            steering: execution.and_then(Execution::steering),
            switch_refused: saved.switch_refusal().map(Into::into),
            compacting: saved.asking_to_compact(),
        }
    }

    fn waiting_for(self) -> Option<Waiting> {
        match self.next() {
            Next::Wait(reason) => Some(reason),
            Next::Prepare(ToPrepare::Prompt(p)) if p.plan().has_files => Some(Waiting::Files),
            Next::Prepare(ToPrepare::Prompt(p)) if self.saved.change_for(p).is_some() => Some(Waiting::Login),
            Next::Prepare(_) => Some(Waiting::Preparing),
            Next::Nothing | Next::Offer(_) | Next::Stop(_) | Next::Ask(_) => None,
        }
    }
}

impl InMemory {
    /// A handoff outlives the connection on which the hub sent it.
    pub fn prompt_state(&self, handoff: Option<&ClientMessageId>, id: &ClientMessageId) -> PromptState {
        if handoff != Some(id) {
            PromptState::Pending
        } else if self.in_flight.as_ref() == Some(id) {
            PromptState::Sending
        } else {
            PromptState::Uncertain
        }
    }
}

impl ScheduleControl {
    /// The picker can read the same foreground state as the controls without loading the queue.
    pub fn status<'a>(
        &self,
        execution: Option<&Execution>,
        pending: bool,
        answered: bool,
        undecided: impl Iterator<Item = &'a ApprovalId>,
    ) -> ChatStatus {
        match self {
            ScheduleControl::Stopping { failed, .. } => return ChatStatus::Stopping(failed.is_some()),
            ScheduleControl::Stopped => return ChatStatus::Stopped,
            ScheduleControl::Active | ScheduleControl::Failed { .. } => {}
        }
        if execution.is_some_and(|e| crate::decision::awaits_approval(&e.foreground, answered, undecided)) {
            return ChatStatus::WaitingApproval;
        }
        match execution.map(|e| &e.foreground) {
            Some(Foreground::Starting) => ChatStatus::Starting,
            Some(Foreground::Running { .. } | Foreground::WaitingApproval { .. } | Foreground::Terminating { .. }) => {
                ChatStatus::Working
            }
            None | Some(Foreground::Idle) if pending => ChatStatus::Preparing,
            None | Some(Foreground::Idle) if matches!(self, ScheduleControl::Failed { .. }) => ChatStatus::Failed,
            None | Some(Foreground::Idle) => ChatStatus::Idle,
        }
    }
}

impl<P: Scheduled> SavedSchedule<P> {
    pub fn status(&self) -> ChatStatus {
        self.control.status(
            self.execution.as_ref(),
            self.has_pending(),
            !self.answered.is_empty(),
            self.undecided.iter(),
        )
    }

    fn asking_to_compact(&self) -> AskingToCompact {
        if self.will_compact() {
            AskingToCompact::QueuedAlready
        } else if !self.conversation.opened {
            AskingToCompact::NothingToCompact
        } else if self.at_work() {
            AskingToCompact::AfterTheTurn
        } else {
            AskingToCompact::Now
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::worker::executions::Intent;

    use super::*;
    use crate::deciding::{chat, pending};
    use crate::testing::{another_agent, claude, codex, idle, running};
    use crate::{Agents, SentCommand};

    #[test]
    fn an_idle_chat_without_an_agent_needs_no_worker_for_a_current_view() {
        let agents = Agents::new([claude(), codex()].into());
        let mut saved = chat(claude().kind, Execution::without_an_agent());
        let memory = InMemory::default();
        let view = |saved: &SavedSchedule| {
            Facts { saved, memory: &memory, agents: &agents, stream: Stream::Disconnected }.stale()
        };
        assert!(!view(&saved));
        saved.execution = Some(idle());
        assert!(view(&saved));
    }

    #[test]
    fn preparation_shows_what_the_worker_needs_for_the_prompt() {
        let agents = Agents::new([claude(), codex()].into());
        let mut saved = chat(claude().kind, idle());
        let memory = InMemory::default();
        let view = |saved: &SavedSchedule| {
            Facts { saved, memory: &memory, agents: &agents, stream: Stream::CaughtUp }.delivery()
        };
        saved.queue.push(pending(Intent::Immediate));
        assert_eq!(view(&saved).waiting, Some(Waiting::Preparing));
        saved.queue[0].prompt.selection = Some(Box::new(another_agent()));
        assert_eq!(view(&saved).waiting, Some(Waiting::Login));
        saved.queue[0].prompt.files.push(protocol::fixtures::image("file"));
        assert_eq!(view(&saved).waiting, Some(Waiting::Files));
    }

    #[test]
    fn only_the_current_attempt_is_sending_and_only_an_opened_conversation_can_compact() {
        let agents = Agents::new([claude(), codex()].into());
        let mut saved = chat(claude().kind, running());
        let mut memory = InMemory::default();
        let view = |saved: &SavedSchedule, memory: &InMemory| {
            Facts { saved, memory, agents: &agents, stream: Stream::CaughtUp }.delivery()
        };
        let prompt = pending(Intent::Immediate);
        let id = prompt.id.clone();
        saved.queue.push(prompt);
        saved.handoff = Some(id.clone());
        memory.sent(&SentCommand::Deliver(id.clone()));
        let active = view(&saved, &memory);
        assert!(active.has_pending);
        assert_eq!(memory.prompt_state(saved.handoff.as_ref(), &id), PromptState::Sending);
        assert_eq!(active.compacting, AskingToCompact::NothingToCompact);

        saved.conversation.opened = true;
        let restarted = InMemory::default();
        let reset = view(&saved, &restarted);
        assert_eq!(restarted.prompt_state(saved.handoff.as_ref(), &id), PromptState::Uncertain);
        assert_eq!(reset.compacting, AskingToCompact::AfterTheTurn);

        saved.handoff = None;
        assert_eq!(memory.prompt_state(saved.handoff.as_ref(), &id), PromptState::Pending);
    }
}
