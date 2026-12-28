use protocol::model::{AgentKind, ClientMessageId};

use super::running::Shared;
use super::state::{Conversation, TurnId};
use crate::{Activity, AgentForeground, HandoffOutcome};

/// Reports the foreground if it has changed.
pub(super) async fn report(shared: &Shared) {
    shared.execution.report(&shared.run, || shared.state.lock().foreground()).await;
}

pub(super) async fn settled(shared: &Shared, prompt: ClientMessageId, outcome: HandoffOutcome) {
    shared.execution.settled(&shared.run, || shared.state.lock().foreground(), prompt, outcome).await;
}

impl Conversation {
    fn foreground(&self) -> AgentForeground {
        let turn = self.turn.as_ref().or(self.unrecorded_end.as_ref()).map(TurnId::public);
        let activity = if self.asking() {
            Activity::WaitingApproval(turn)
        } else if turn.is_some() || self.cancelling || self.compaction.is_some() {
            Activity::Running(turn)
        } else {
            Activity::Idle
        };
        let selection = self.settings.selection(AgentKind::Codex);
        AgentForeground { activity, takes_input: self.takes_input(), selection }
    }

    pub(super) fn takes_input(&self) -> bool {
        let steerable = self.turn.is_none() || self.turn != self.refuses_steers;
        self.thread.is_some()
            && steerable
            && !self.asking()
            && !self.cancelling
            && self.unrecorded_end.is_none()
            && self.compaction.is_none()
            // A steer makes Codex abandon the answer without completing its message.
            && !self.writing_final_answer()
    }
}
