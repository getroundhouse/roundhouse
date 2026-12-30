use super::{ChatControlState, ChatStatus, PromptRefusal};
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

impl ChatControlState {
    /// Fresh prompts and a queued prompt's Send Now go the same way.
    pub fn sending(&self, selection: &ModelSelection) -> Sending {
        if matches!(self.activity.status, ChatStatus::Stopping(_)) {
            return Sending::Refused(PromptRefusal::Stopping);
        }
        if selection.agent != self.agent.selection.agent {
            return self.delivery.switch_refused.clone().map_or(Sending::Starts, Sending::Refused);
        }
        if self.delivery.has_pending {
            Sending::Waits
        } else if self.delivery.steering.as_ref().is_some_and(|turn| turn.takes(selection)) {
            Sending::Joins
        } else if matches!(
            self.activity.status,
            ChatStatus::Preparing | ChatStatus::Starting | ChatStatus::Working | ChatStatus::WaitingApproval
        ) {
            Sending::Waits
        } else {
            Sending::Starts
        }
    }

    pub fn composer_selection(&self) -> ModelSelection {
        self.composer.selection.clone()
    }

    pub fn in_turn(&self) -> bool {
        self.activity.turn.is_some()
    }
}

impl rrpc::Apply<Self> for ChatControlState {
    fn apply(&mut self, change: Self, _: u64) -> rrpc::Result<()> {
        if self.id != change.id || self.workspace_id != change.workspace_id {
            return Err(rrpc::Error::Malformed);
        }
        *self = change;
        Ok(())
    }
}
