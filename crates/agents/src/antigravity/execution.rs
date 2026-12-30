//! The ACP reader, transcript watcher and controls can all observe a change. Serialize the observation with its
//! publication, including the result that invalidates the last permission to steer.

use protocol::capability::settings::Speed;
use protocol::event::{AgentRunState, EventBody};
use protocol::model::{AgentKind, ClientMessageId};
use protocol::prompt::ModelSelection;

use super::handoff;
use super::running::Shared;
use super::state::{Conversation, Ending, Turn};
use crate::{Activity, AgentOutput, ExecutionReport, HandoffOutcome};

#[derive(PartialEq, Eq)]
pub(super) struct Status {
    activity: Option<Activity>,
    takes_input: bool,
    selection: ModelSelection,
}

impl Conversation {
    pub(super) fn takes_input(&self) -> bool {
        self.session_id.is_some()
            && !self.asking()
            && self.ending == Ending::Not
            && !self.cancelling
            && !self.is_compacting()
    }

    fn asking(&self) -> bool {
        self.waiting.values().any(|waiting| !waiting.child)
    }

    fn status(&self) -> Status {
        let activity = match self.turn {
            Turn::Between => None,
            Turn::Prompted | Turn::Wakeup if self.asking() => Some(Activity::WaitingApproval),
            Turn::Prompted | Turn::Wakeup => Some(Activity::Working),
        };
        let selection = ModelSelection {
            agent: AgentKind::Antigravity,
            model: self.model.clone(),
            effort: self.effort.clone(),
            speed: Speed::Standard,
        };
        Status { activity, takes_input: self.takes_input(), selection }
    }
}

/// Output proves work even when we still don't know whether a prompt reached the model.
pub(super) async fn turn_going(shared: &Shared) {
    if shared.state.lock().handoff.is_some() {
        handoff::look(shared, handoff::Output::Streaming).await;
    }
    let mut last = shared.execution.lock().await;
    let started = {
        let mut state = shared.state.lock();
        if state.turn != Turn::Between {
            return;
        }
        if state.prompts.is_empty() {
            state.begin_own_turn()
        } else {
            state.turn = Turn::Prompted;
            None
        }
    };
    update(shared, &mut last).await;
    if let Some(why) = started {
        shared.run.event(EventBody::OwnTurn(why), None).await;
    }
}

pub(super) async fn report(shared: &Shared) {
    let mut last = shared.execution.lock().await;
    update(shared, &mut last).await;
}

async fn update(shared: &Shared, last: &mut Option<Status>) {
    let now = shared.state.lock().status();
    if last.as_ref() == Some(&now) {
        return;
    }
    let previous = last.as_ref().and_then(|status| status.activity.as_ref());
    let takes_input = now.takes_input;
    let selection = now.selection.clone();
    let report = match now.activity.clone() {
        Some(activity) if previous.is_none() => ExecutionReport::Begin { activity, takes_input, selection },
        Some(activity) => ExecutionReport::During { activity, takes_input, selection },
        None => ExecutionReport::Between { takes_input, selection },
    };
    shared.run.emit(AgentOutput::Execution(report)).await;
    if let Some(activity) = &now.activity
        && Some(activity) != previous
    {
        let state = match activity {
            Activity::Working => AgentRunState::Running,
            Activity::WaitingApproval => AgentRunState::RequiresAction,
        };
        shared.run.event(EventBody::AgentState { state }, None).await;
    }
    *last = Some(now);
}

/// A result can be the first evidence of a turn. Even then, publish fresh readiness after it.
pub(super) async fn finish(shared: &Shared, result: EventBody, raw: Option<String>) {
    let mut last = shared.execution.lock().await;
    shared.run.event(result, raw).await;
    shared.run.event(EventBody::AgentState { state: AgentRunState::Idle }, None).await;
    let now = {
        let mut state = shared.state.lock();
        state.turn = Turn::Between;
        state.replaced = None;
        state.cancelling = false;
        shared.count_end(&mut state, Ending::Not);
        state.status()
    };
    let report = ExecutionReport::Between { takes_input: now.takes_input, selection: now.selection.clone() };
    shared.run.emit(AgentOutput::Execution(report)).await;
    *last = Some(now);
}

pub(super) async fn settled(shared: &Shared, prompt: ClientMessageId, outcome: HandoffOutcome) {
    let mut last = shared.execution.lock().await;
    update(shared, &mut last).await;
    shared.run.emit(AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome })).await;
}
