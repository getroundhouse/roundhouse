use protocol::capability::Report;
use protocol::capability::turns::{Goal, GoalMet, GoalStatus, GoalTarget};
use protocol::event::EventBody;
use serde::Deserialize;
use serde_json::{Value, json};

use super::launch;
use super::running::Shared;
use super::state::{Conversation, ThreadId, TurnId};
use crate::{AgentError, AgentOutput};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadGoal {
    thread_id: ThreadId,
    created_at: i64,
    objective: String,
    status: Status,
    token_budget: Option<u64>,
    tokens_used: u64,
    time_used_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Active,
    Paused,
    Blocked,
    BudgetLimited,
    UsageLimited,
    Complete,
    #[serde(other)]
    Unknown,
}

impl From<ThreadGoal> for Goal {
    fn from(goal: ThreadGoal) -> Self {
        Self {
            objective: goal.objective,
            created_at: Some(goal.created_at),
            status: match goal.status {
                Status::Active => GoalStatus::Active,
                Status::Paused => GoalStatus::Paused,
                Status::Blocked => GoalStatus::Blocked,
                Status::BudgetLimited => GoalStatus::OverBudget,
                Status::UsageLimited => GoalStatus::Limited,
                Status::Complete => GoalStatus::Met,
                Status::Unknown => GoalStatus::Unknown,
            },
            budget_tokens: goal.token_budget,
            used_tokens: goal.tokens_used,
            used_seconds: goal.time_used_seconds,
            turns: None,
            reply: None,
            blocked_at: None,
        }
    }
}

/// A cold resume can start a turn before even the first notification. Read the stored goal while the
/// thread is still unloaded so reopening a stopped chat to clear or edit it cannot launch more work.
pub(super) async fn before_resume(shared: &Shared, id: &str) -> Result<(), AgentError> {
    let result = launch::ask(shared, "thread/goal/get", json!({"threadId":id})).await?;
    if let Some(goal) = Option::<ThreadGoal>::deserialize(&result["goal"])?
        && matches!(goal.status, Status::Active)
    {
        let paused =
            launch::ask(shared, "thread/goal/set", json!({"threadId":id,"status":"paused","origin":"user"})).await?;
        if !matches!(ThreadGoal::deserialize(&paused["goal"])?.status, Status::Paused) {
            return Err(AgentError::Refused("Codex did not pause the saved goal.".into()));
        }
    }
    Ok(())
}

pub(super) async fn answer(shared: &Shared, value: &Value) {
    if let Ok(goal) = Option::<ThreadGoal>::deserialize(value) {
        publish(shared, goal, None).await;
    }
}

pub(super) async fn changed(shared: &Shared, method: &str, params: &Value) -> Result<(), AgentError> {
    let thread = ThreadId::deserialize(&params["threadId"])?;
    if shared.state.lock().thread.as_ref().is_some_and(|root| *root != thread) {
        return Ok(());
    }
    let goal = if method == "thread/goal/cleared" { None } else { Some(ThreadGoal::deserialize(&params["goal"])?) };
    publish(shared, goal, params["turnId"].as_str()).await;
    Ok(())
}

pub(super) async fn forget_missing_thread(shared: &Shared) {
    publish(shared, None, None).await;
}

async fn publish(shared: &Shared, goal: Option<ThreadGoal>, turn: Option<&str>) {
    // Held until it's said, so a prompt that it blocks isn't heard of first.
    let _reporting = shared.execution.hold().await;
    let (goal, met) = {
        let mut state = shared.state.lock();
        if let (Some(root), Some(goal)) = (&state.thread, &goal)
            && *root != goal.thread_id
        {
            return;
        }
        let mut goal = goal.map(Goal::from);
        // Usage can change again after the tool call, without another turn ID.
        if let Some(next) = &mut goal
            && let Some(previous) = &state.goal
            && previous.same_target(next)
        {
            next.reply.clone_from(&previous.reply);
        } else {
            state.blocked_turn = None;
        }
        if goal.as_ref().is_some_and(|g| g.reply.is_none() && g.status == GoalStatus::Blocked)
            && let Some(id) = &state.turn
            && turn == Some(id.0.as_str())
        {
            state.blocked_turn = Some(id.clone());
        }
        if goal.is_some() && state.goal == goal {
            return;
        }
        state.goal_was_active |= goal.as_ref().is_some_and(is_active);
        let met = goal.as_ref().filter(|g| g.status == GoalStatus::Met).and_then(|g| completed(&mut state, g, turn));
        state.goal.clone_from(&goal);
        (goal, met)
    };
    if let Some(met) = met {
        shared.run.event(EventBody::GoalMet(met), None).await;
    }
    shared.run.emit(AgentOutput::Report(Report::Goal { goal })).await;
}

// Reading a saved goal on resume isn't a new completion. During a turn Codex can still add usage and write
// its answer after reporting success, so keep the latest totals until the turn ends.
fn completed(state: &mut Conversation, goal: &Goal, turn: Option<&str>) -> Option<GoalMet> {
    if state.goal.as_ref().is_some_and(|old| old.same_target(goal)) {
        if let Some(pending) = &mut state.pending_completion {
            *pending = goal.into();
        }
        return None;
    }
    if state.goal.is_none() && turn.is_none() {
        return None;
    }
    if let Some(current) = &state.turn {
        if turn.is_none_or(|id| id == current.0) {
            state.pending_completion = Some(goal.into());
        }
        return None;
    }
    Some(goal.into())
}

/// A tool can report the goal before the agent writes the reply that explains it.
pub(super) async fn finished(shared: &Shared, turn: &TurnId) {
    let goal = {
        let mut state = shared.state.lock();
        if state.blocked_turn.take().as_ref() != Some(turn) {
            return;
        }
        let Some(reply) = state.reply_id.take() else { return };
        let Some(goal) = &mut state.goal else { return };
        goal.reply = Some(reply);
        goal.clone()
    };
    shared.run.event(EventBody::GoalBlocked { goal: Box::new(goal.clone()), resolution: None }, None).await;
    shared.run.emit(AgentOutput::Report(Report::Goal { goal: Some(goal) })).await;
}

pub(super) async fn start(shared: &Shared, objective: &str, budget: Option<u64>) -> Result<(), AgentError> {
    change(shared, None, Some(json!({"objective":objective,"status":"active","tokenBudget":budget}))).await
}

/// Codex goes back to it by itself.
pub(super) fn is_active(goal: &Goal) -> bool {
    goal.status == GoalStatus::Active
}

/// Starts over with whether the goal has been active.
pub(super) fn watch(shared: &Shared) {
    let mut state = shared.state.lock();
    state.goal_was_active = state.goal.as_ref().is_some_and(is_active);
}

pub(super) async fn pause_if_working(shared: &Shared) -> Result<(), AgentError> {
    let active = shared.state.lock().goal.as_ref().filter(|goal| is_active(goal)).map(Goal::target);
    if let Some(target) = active {
        pause(shared, &target).await?;
    }
    Ok(())
}

pub(super) async fn pause(shared: &Shared, target: &GoalTarget) -> Result<(), AgentError> {
    change(shared, Some(target), Some(json!({"status":"paused"}))).await
}

pub(super) async fn resume(shared: &Shared, target: &GoalTarget) -> Result<(), AgentError> {
    change(shared, Some(target), Some(json!({"status":"active"}))).await
}

pub(super) async fn budget(shared: &Shared, target: &GoalTarget, tokens: Option<u64>) -> Result<(), AgentError> {
    change(shared, Some(target), Some(json!({"tokenBudget":tokens}))).await
}

pub(super) async fn clear(shared: &Shared, target: &GoalTarget) -> Result<(), AgentError> {
    change(shared, Some(target), None).await
}

async fn change(shared: &Shared, target: Option<&GoalTarget>, params: Option<Value>) -> Result<(), AgentError> {
    let (thread, replace) = {
        let state = shared.state.lock();
        let replace = match (target, &state.goal) {
            (None, None) => false,
            (None, Some(goal)) if goal.status == GoalStatus::Met => true,
            (None, Some(_)) => {
                return Err(AgentError::Refused("Clear the current goal before setting another.".into()));
            }
            (Some(want), Some(goal)) if want == &goal.target() => false,
            (Some(want), Some(goal))
                if want.status == GoalStatus::Active
                    && goal.status == GoalStatus::Paused
                    && want.created_at == goal.created_at
                    && want.objective == goal.objective =>
            {
                false
            }
            _ => return Err(AgentError::Refused("The goal changed. Check it before trying again.".into())),
        };
        if state.settings.mode.plan && params.as_ref().is_some_and(|p| p["status"] == "active") {
            return Err(AgentError::Refused("Leave Plan mode before starting or resuming a goal.".into()));
        }
        (state.thread.clone().ok_or(AgentError::Exited)?, replace)
    };
    let blocked = target.is_some_and(|goal| goal.status == GoalStatus::Blocked);
    // Setting a new objective on an existing goal edits it in place, keeping its usage.
    if replace || params.is_none() {
        let reply = shared.rpc.ask("thread/goal/clear", json!({"threadId":thread})).await?;
        if blocked && reply["cleared"] != true {
            return Err(AgentError::Refused("Codex did not clear the blocked goal.".into()));
        }
    }
    if let Some(mut params) = params {
        let resuming = blocked && params["status"] == "active";
        params["threadId"] = json!(thread);
        params["origin"] = json!("user");
        let reply = shared.ask("thread/goal/set", params).await?;
        let goal = ThreadGoal::deserialize(&reply["goal"])?;
        if resuming && !matches!(goal.status, Status::Active) {
            return Err(AgentError::Refused("Codex did not resume the blocked goal.".into()));
        }
    }
    Ok(())
}
