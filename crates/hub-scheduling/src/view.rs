use protocol::client::chat_view::{ChatStatus, ChatView, Failure, PromptRefusal, PromptState, PromptView};
use protocol::event::AgentTask;
use protocol::model::{AskingToCompact, QueueDelivery, QueueIntent, QueuedPrompt, Seq, SessionStatus};
use protocol::worker::sessions::{Execution, Foreground};

use super::control::{Refusal, SessionControl};
use super::decision::{Facts, Next, SavedSession, Stream};
use super::memory::InMemory;
use super::prompts::{Disposition, PromptRecord};

/// What the chat's own record says of its schedule, for lists, tools and activity counts. Nothing decides from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub status: SessionStatus,
    pub tasks: Vec<AgentTask>,
    pub queued: Vec<QueuedPrompt>,
    pub queue_held: bool,
    pub untaken: Vec<Seq>,
}

impl Facts<'_> {
    pub fn view(self) -> ChatView {
        let Facts { saved, memory, stream, agents: _ } = self;
        ChatView {
            status: saved.status(),
            stale: saved.execution.is_some() && stream != Stream::CaughtUp,
            prompts: saved.queue.iter().map(|prompt| saved.shown(prompt, memory)).collect(),
            unconfirmed: saved.unconfirmed.clone(),
            waiting: if let Next::Wait(waiting) = self.next() { Some(waiting) } else { None },
            suspended: saved.failure().cloned(),
            tasks: saved.tasks().to_vec(),
            agent: saved.conversation.agent,
            steering: saved.execution.as_ref().and_then(Execution::steering),
            switch_refused: saved.switch_refusal().map(Into::into),
            compacting: saved.asking_to_compact(),
        }
    }
}

impl SavedSession {
    pub fn summary(&self) -> Summary {
        let queued: Vec<_> = self.queue.iter().filter(|prompt| prompt.disposition == Disposition::Queued).collect();
        let pending = self.queue.iter().filter(|prompt| prompt.disposition == Disposition::Pending);
        Summary {
            status: self.status().recorded(self.failure(), self.tasks()),
            tasks: self.tasks().to_vec(),
            queue_held: self.control != SessionControl::Active && !queued.is_empty(),
            queued: queued.into_iter().map(PromptRecord::as_queued).collect(),
            untaken: pending.filter_map(|prompt| prompt.logged).collect(),
        }
    }

    fn status(&self) -> ChatStatus {
        match &self.control {
            SessionControl::Stopping { failed, .. } => return ChatStatus::Stopping(failed.clone()),
            SessionControl::Stopped => return ChatStatus::Stopped,
            SessionControl::Active | SessionControl::Failed { .. } => {}
        }
        if self.awaits_approval() {
            return ChatStatus::WaitingApproval;
        }
        match self.execution.as_ref().map(|execution| &execution.foreground) {
            Some(Foreground::Starting) => ChatStatus::Starting,
            Some(Foreground::Running { .. } | Foreground::WaitingApproval { .. } | Foreground::Terminating) => {
                ChatStatus::Working
            }
            None | Some(Foreground::Idle) if self.first_pending().is_some() => ChatStatus::Preparing,
            None | Some(Foreground::Idle) if self.failure().is_some() => ChatStatus::Failed,
            None | Some(Foreground::Idle) => ChatStatus::Idle,
        }
    }

    fn failure(&self) -> Option<&Failure> {
        if let SessionControl::Failed { why } = &self.control { Some(why) } else { None }
    }

    fn tasks(&self) -> &[AgentTask] {
        self.execution.as_ref().map_or(&[], |execution| &execution.tasks)
    }

    fn asking_to_compact(&self) -> AskingToCompact {
        let queued = |prompt: &PromptRecord| prompt.disposition == Disposition::Queued && prompt.compaction.is_some();
        if self.queue.iter().any(queued) {
            AskingToCompact::QueuedAlready
        } else if self.status().in_turn() {
            AskingToCompact::AfterTheTurn
        } else if self.conversation.opened {
            AskingToCompact::Now
        } else {
            AskingToCompact::NothingToCompact
        }
    }

    fn shown(&self, prompt: &PromptRecord, memory: &InMemory) -> PromptView {
        let Some(logged) = prompt.logged else { return PromptView::Queued(prompt.as_queued()) };
        let state = if memory.in_flight.as_ref() == Some(&prompt.id) {
            PromptState::Sending
        } else if self.handoff.as_ref() == Some(&prompt.id) {
            PromptState::Uncertain
        } else {
            PromptState::Pending
        };
        PromptView::Sent { id: prompt.id.clone(), logged, state }
    }
}

impl PromptRecord {
    fn as_queued(&self) -> QueuedPrompt {
        QueuedPrompt {
            client_msg_id: self.id.clone(),
            prompt: self.prompt.clone(),
            from: self.from.clone(),
            intent: Some(QueueIntent { origin: self.origin, delivery: QueueDelivery::Queue }),
            compaction: self.compaction.clone(),
        }
    }
}

impl From<Refusal> for PromptRefusal {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Stopping => Self::Stopping,
            Refusal::UnfinishedGoal => Self::UnfinishedGoal,
            Refusal::AgentBusy => Self::AgentBusy,
            Refusal::AlreadySent => Self::AlreadySent,
            Refusal::Missing => Self::Missing,
            Refusal::MissingFile => Self::MissingFile,
            Refusal::Empty
            | Refusal::IdTooLong
            | Refusal::NothingToCompact
            | Refusal::ChatClosed
            | Refusal::WorkspaceNotOpen
            | Refusal::ConversationOff
            | Refusal::ConversationElsewhere => Self::Other(refusal.to_string()),
        }
    }
}
