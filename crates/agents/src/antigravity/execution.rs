use protocol::capability::settings::Speed;
use protocol::model::{AgentKind, ClientMessageId};
use protocol::prompt::ModelSelection;

use super::running::Shared;
use super::state::{Conversation, Ending};
use super::wakeup::IdleOwnTurn;
use crate::{Activity, AgentForeground, HandoffOutcome};

/// Reports the foreground if it has changed.
pub(super) async fn report(shared: &Shared) {
    shared.execution.report(&shared.run, || shared.state.lock().foreground()).await;
}

pub(super) async fn settled(shared: &Shared, prompt: ClientMessageId, outcome: HandoffOutcome) {
    shared.execution.settled(&shared.run, || shared.state.lock().foreground(), prompt, outcome).await;
}

impl Conversation {
    /// `agy` doesn't name its turns.
    fn foreground(&self) -> AgentForeground {
        let activity = if !self.waiting.is_empty() {
            Activity::WaitingApproval(None)
        } else if self.turn_shown
            || self.idle_own_turn == IdleOwnTurn::Active
            || self.ending != Ending::Not
            || self.cancelling
            || self.is_compacting()
        {
            Activity::Running(None)
        } else {
            Activity::Idle
        };
        let selection = ModelSelection {
            agent: AgentKind::Antigravity,
            model: self.model.clone(),
            effort: self.effort.clone(),
            speed: Speed::Standard,
        };
        AgentForeground { activity, takes_input: self.takes_input(), selection }
    }

    pub(super) fn takes_input(&self) -> bool {
        self.session_id.is_some()
            && self.waiting.is_empty()
            && self.ending == Ending::Not
            && !self.cancelling
            && !self.is_compacting()
    }
}
