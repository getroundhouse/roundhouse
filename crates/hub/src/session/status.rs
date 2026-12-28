use std::collections::HashMap;

use protocol::event::{AgentRunState, AgentTask, ApprovalChange, EventBody, TurnOutcome};
use protocol::model::{ApprovalId, RunId, SessionStatus};

use crate::store::TurnEdge;

impl super::LiveSession {
    pub(crate) fn works_unattended(&self) -> bool {
        let progress = &self.state.lock().progress;
        works_unattended(progress.status, progress.background_tasks.len())
    }

    /// Has its agent's exit leave it as the next hub's `recover` would, if its only work is the wait: at work in the
    /// background, with the wait listed and its queue not held.
    pub(crate) async fn outlive_this_hub(&self) {
        // After what's being recorded, which the store has before this state does, so a turn that has just ended
        // counts as ended.
        let _in_order = self.recording.lock().await;
        self.state.lock().progress.outlive_this_hub(true);
    }

    pub(crate) fn counts_as_running(&self) -> bool {
        let progress = &self.state.lock().progress;
        progress.status.counts_as_running(&progress.background_tasks)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Open {
    pub(crate) approvals: usize,
    pub(crate) tasks: usize,
    /// Whether an agent is running, so it can pick up again by itself once the last of that work has gone.
    pub(crate) agent: bool,
}

/// Decides what some events do, as [`next_status`] says.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Known {
    /// Whether an `idle` would come from before a prompt the agent has yet to take.
    pub(crate) idle_is_stale: bool,
    /// Whether the event is the hub dropping the prompt, or the compaction asked for, that started the turn the
    /// session is in, before the agent has said anything of that turn.
    pub(crate) opening_dropped: bool,
    /// The run exited at the request of an archive.
    pub(crate) archive_stop: bool,
}

/// A prompt sent mid-turn folds into that turn, so `AgentState` is what says when the agent is really idle, and
/// `TurnEnded` goes to idle too, in case a CLI stops sending it. Work in the background keeps the agent at work after
/// its turn ends, as [`after_background`] says. Opening a conversation alone leaves the last reply in place.
pub(crate) fn next_status(current: SessionStatus, body: &EventBody, open: Open, known: Known) -> SessionStatus {
    let between = if open.tasks > 0 { SessionStatus::Background } else { SessionStatus::Idle };
    match body {
        EventBody::AgentState { state: AgentRunState::Idle } if known.idle_is_stale => current,
        EventBody::PromptDropped { .. } if never_started(known, open) => between,
        EventBody::AgentState { state: AgentRunState::Running | AgentRunState::RequiresAction }
        | EventBody::AgentInit { launch_only: false, .. }
            if open.approvals > 0 =>
        {
            SessionStatus::WaitingApproval
        }
        // The first two start a turn, whose end says the agent is done.
        EventBody::UserPrompt { .. }
        | EventBody::CompactionAsked { .. }
        | EventBody::AgentState { state: AgentRunState::Running }
        | EventBody::AgentInit { launch_only: false, .. } => SessionStatus::Running,
        EventBody::PromptTaken { .. } if current.between_turns() => SessionStatus::Running,
        EventBody::ApprovalRequested { .. } => SessionStatus::WaitingApproval,
        EventBody::AgentState { state: AgentRunState::Idle } | EventBody::TurnEnded { .. } => between,
        // Between turns. During one, its end decides. With no agent running, as when the hub takes a wait off the list
        // for one that's gone, nothing will pick up.
        EventBody::AgentTasks { .. } if current.between_turns() && (open.tasks > 0 || !open.agent) => between,
        EventBody::ApprovalResolved { .. } if none_left(current, open) => SessionStatus::Running,
        EventBody::AgentExited { .. } if known.archive_stop && current.is_active() => SessionStatus::Idle,
        EventBody::AgentExited { .. } if current.is_active() => SessionStatus::Interrupted,
        EventBody::AgentState { state: AgentRunState::Unknown | AgentRunState::RequiresAction }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentInit { launch_only: true, .. }
        | EventBody::AgentTasks { .. }
        | EventBody::OwnTurn(_)
        | EventBody::AgentLimits { .. }
        | EventBody::Assistant { .. }
        | EventBody::AgentUser { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::AgentExited { .. }
        | EventBody::Notice { .. }
        | EventBody::RequestFailed { .. }
        | EventBody::AgentMode { .. }
        | EventBody::SubagentStarted { .. }
        | EventBody::SubagentContext { .. }
        | EventBody::SubagentEnded { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        | EventBody::AgentCompacting { .. }
        | EventBody::AgentCompacted { .. }
        | EventBody::QuestionAsked { .. }
        | EventBody::QuestionWithdrawn { .. }
        | EventBody::GoalBlocked { .. }
        | EventBody::GoalResolved { .. }
        | EventBody::GoalMet(_)
        | EventBody::ModelRerouted(_)
        | EventBody::CacheExpired { .. }
        | EventBody::AgentChanged { .. }
        | EventBody::ConversationStarted { .. }
        | EventBody::CommandAsked { .. }
        | EventBody::CommandStarted { .. }
        | EventBody::CommandEnded { .. }
        | EventBody::Diagnostic { .. }
        | EventBody::Unknown => current,
    }
}

/// Whether the agent was waiting for the person, who has now answered all it asked.
fn none_left(current: SessionStatus, open: Open) -> bool {
    current == SessionStatus::WaitingApproval && open.approvals == 0
}

/// Whether the turn's opening was dropped while an agent runs, which puts it between turns again, since it would
/// otherwise never say so. With no agent running, the exit that says why it couldn't be started cuts the turn off
/// instead.
pub(crate) fn never_started(known: Known, open: Open) -> bool {
    known.opening_dropped && open.agent
}

/// Whether the event shows the agent had the prompt that started the turn, rather than being of its run, as its start
/// and its limits are, or of before the turn, as a stale `idle` is.
pub(crate) fn of_the_turn(body: &EventBody, known: Known) -> bool {
    let stale = known.idle_is_stale && matches!(body, EventBody::AgentState { state: AgentRunState::Idle });
    !stale
        && !matches!(
            body,
            EventBody::AgentStarted { .. }
                | EventBody::AgentInit { launch_only: true, .. }
                | EventBody::AgentLimits { .. }
        )
}

/// However that work ended, the CLI next says it's running again, in a turn that takes in how the work ended, or that
/// it has exited. It starts that turn within a moment, so the agent is still at work in between.
pub(crate) fn after_background(from: SessionStatus, to: SessionStatus, had: usize, has: usize) -> bool {
    from == SessionStatus::Background && to == from && had > 0 && has == 0
}

/// Whether the agent is at work, so the machine it's on has to stay awake for it. Waiting on an answer or an approval
/// isn't, since it could wait all night, but what the agent left running before it asked still is.
pub(crate) fn works_unattended(status: SessionStatus, background_tasks: usize) -> bool {
    match status {
        SessionStatus::Running | SessionStatus::Background => true,
        SessionStatus::WaitingApproval => background_tasks > 0,
        SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Unknown => false,
    }
}

/// A turn starts when the agent starts working from anything else, and ends when it's between turns, which makes what
/// it said its newest reply. An archive can stop a turn without the agent reporting its cancellation. An unexpected
/// exit leaves it interrupted, and a dropped prompt never started a turn.
pub(crate) fn turn_edge(current: SessionStatus, next: SessionStatus, body: &EventBody) -> TurnEdge {
    match (current.in_turn(), next.in_turn()) {
        (false, true) => TurnEdge::Starts,
        (true, false) if next == SessionStatus::Idle && matches!(body, EventBody::AgentExited { .. }) => {
            TurnEdge::Ends(Some(TurnOutcome::Cancelled))
        }
        (true, false) if next.between_turns() && !matches!(body, EventBody::PromptDropped { .. }) => {
            let outcome = if let EventBody::TurnEnded { outcome, .. } = body { Some(*outcome) } else { None };
            TurnEdge::Ends(outcome)
        }
        _ => TurnEdge::Neither,
    }
}

/// Open approvals, by the run that asked. `None` means an earlier hub's, which can't be answered.
pub(crate) type Approvals = HashMap<ApprovalId, Option<RunId>>;

/// The approvals and tasks open after `body`, as [`EventBody::approval_change`] and [`EventBody::sets_background`] say.
pub(crate) fn open_after(
    approvals: &Approvals,
    tasks: &[AgentTask],
    run: Option<RunId>,
    body: &EventBody,
) -> (Approvals, Vec<AgentTask>) {
    let mut approvals = approvals.clone();
    let tasks = body.sets_background().unwrap_or(tasks).to_vec();
    match body.approval_change() {
        Some(ApprovalChange::Opens { approval_id, .. }) => {
            approvals.insert(approval_id.clone(), run);
        }
        Some(ApprovalChange::Closes(approval_id)) => {
            approvals.remove(approval_id);
        }
        None => {}
    }
    (approvals, tasks)
}
