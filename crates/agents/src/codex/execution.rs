use protocol::event::EventBody;
use protocol::model::{AgentKind, ClientMessageId};
use protocol::prompt::ModelSelection;

use super::running::Shared;
use super::state::Conversation;
use crate::{Activity, AgentOutput, ExecutionReport, HandoffOutcome};

/// The reader and controls hold this from sampling the conversation through publication.
/// Only the main result clears the activity. A plan can span several native turns.
#[derive(Default)]
pub(super) struct Reports {
    last: Option<Status>,
}

#[derive(Clone, PartialEq, Eq)]
struct Status {
    activity: Option<Activity>,
    takes_input: bool,
    selection: ModelSelection,
}

impl Reports {
    async fn update(&mut self, shared: &Shared) {
        let during = self.last.as_ref().is_some_and(|last| last.activity.is_some());
        let now = {
            let state = shared.state.lock();
            if state.thread.is_none() && state.turn.is_none() {
                return;
            }
            let activity = (during || state.turn.is_some())
                .then(|| if state.asking() { Activity::WaitingApproval } else { Activity::Working });
            Status { activity, takes_input: state.takes_input(), selection: state.settings.selection(AgentKind::Codex) }
        };
        if self.last.as_ref() == Some(&now) {
            return;
        }
        let Status { activity, takes_input, selection } = now.clone();
        let report = match activity {
            None => ExecutionReport::Between { takes_input, selection },
            Some(activity) if during => ExecutionReport::During { activity, takes_input, selection },
            Some(activity) => ExecutionReport::Begin { activity, takes_input, selection },
        };
        shared.run.emit(AgentOutput::Execution(report)).await;
        self.last = Some(now);
    }

    pub(super) async fn settled(&mut self, shared: &Shared, prompt: ClientMessageId, outcome: HandoffOutcome) {
        self.update(shared).await;
        shared.run.emit(AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome })).await;
    }
}

pub(super) async fn report(shared: &Shared) {
    shared.execution.lock().await.update(shared).await;
}

pub(super) async fn finish(shared: &Shared, result: EventBody, raw: Option<String>) {
    let mut reports = shared.execution.lock().await;
    shared.run.event(result, raw).await;
    shared.state.lock().finishing = false;
    reports.last = None;
    reports.update(shared).await;
}

impl Conversation {
    pub(super) fn takes_input(&self) -> bool {
        let steerable = self.turn.is_none() || self.turn != self.refuses_steers;
        self.thread.is_some()
            && steerable
            && !self.asking()
            && !self.cancelling
            && !self.finishing
            && self.compaction.is_none()
            // A steer makes Codex abandon the answer without completing its message.
            && !self.writing_final_answer()
    }
}
