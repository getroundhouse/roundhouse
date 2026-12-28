use super::{ChatStatus, ChatView, Failure, PromptRefusal, PromptView};
use crate::event::{AgentTask, TaskKind};
use crate::model::{ClientMessageId, SessionStatus};
use crate::prompt::ModelSelection;

/// What a prompt sent now would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sending {
    /// Steers the turn under way.
    Joins,
    Starts,
    /// For the turn to end, or for the prompt before it.
    Waits,
    Refused(PromptRefusal),
}

impl ChatView {
    /// Fresh prompts and a queued prompt's Send Now go the same way.
    pub fn sending(&self, selection: &ModelSelection) -> Sending {
        if matches!(self.status, ChatStatus::Stopping(_)) {
            return Sending::Refused(PromptRefusal::Stopping);
        }
        if selection.agent != self.agent {
            return self.switch_refused.clone().map_or(Sending::Starts, Sending::Refused);
        }
        if self.has_sent_prompts() {
            Sending::Waits
        } else if self.steering.as_ref().is_some_and(|turn| turn.takes(selection)) {
            Sending::Joins
        } else if self.status.in_turn() {
            Sending::Waits
        } else {
            Sending::Starts
        }
    }

    /// Whether restarting the hub's machine or worker would cut something off. A prompt yet to go, a worker that can't
    /// be reached and a Stop that failed can last for good, and a restart loses none of them. Neither does it lose a
    /// wait.
    pub fn counts_as_running(&self) -> bool {
        match self.status {
            _ if self.stale => false,
            ChatStatus::Starting | ChatStatus::Working | ChatStatus::WaitingApproval | ChatStatus::Stopping(None) => {
                true
            }
            ChatStatus::Stopping(Some(_)) => false,
            ChatStatus::Preparing | ChatStatus::Idle | ChatStatus::Failed | ChatStatus::Stopped => {
                self.tasks.iter().any(|task| task.kind != TaskKind::Wait)
            }
        }
    }

    fn has_sent_prompts(&self) -> bool {
        self.prompts.iter().any(|prompt| matches!(prompt, PromptView::Sent { .. }))
    }
}

impl ChatStatus {
    /// As a chat's record has it. `failure` is why its queue stays put, if it failed.
    pub fn recorded(&self, failure: Option<&Failure>, tasks: &[AgentTask]) -> SessionStatus {
        let between_turns = if tasks.is_empty() { SessionStatus::Idle } else { SessionStatus::Background };
        match self {
            // A chat reads as running from when a prompt is sent.
            Self::Preparing | Self::Starting | Self::Working | Self::Stopping(None) => SessionStatus::Running,
            Self::WaitingApproval => SessionStatus::WaitingApproval,
            // Only a person can go on from here.
            Self::Stopping(Some(_)) => SessionStatus::Interrupted,
            Self::Stopped => SessionStatus::Idle,
            Self::Idle => between_turns,
            Self::Failed => match failure {
                Some(Failure::Launch { .. } | Failure::Exit { .. } | Failure::Interrupted) => {
                    SessionStatus::Interrupted
                }
                Some(Failure::Turn { .. } | Failure::Unknown) | None => between_turns,
            },
        }
    }

    pub fn in_turn(&self) -> bool {
        match self {
            Self::Preparing | Self::Starting | Self::Working | Self::WaitingApproval | Self::Stopping(_) => true,
            Self::Idle | Self::Failed | Self::Stopped => false,
        }
    }
}

impl PromptView {
    pub fn id(&self) -> &ClientMessageId {
        match self {
            Self::Queued(prompt) => &prompt.client_msg_id,
            Self::Sent { id, .. } => id,
        }
    }
}

impl rrpc::Apply<Self> for ChatView {
    fn apply(&mut self, change: Self, _: u64) -> rrpc::Result<()> {
        *self = change;
        Ok(())
    }
}
