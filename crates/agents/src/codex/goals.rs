use protocol::capability::Report;
use protocol::capability::turns::{Goal, GoalStatus, GoalTarget};
use serde::Deserialize;
use serde_json::{Value, json};

use super::running::Shared;
use super::state::ThreadId;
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
        }
    }
}

/// A cold resume can start a turn before even the first notification. Read the stored goal while the
/// thread is still unloaded so reopening a stopped chat to clear or edit it cannot launch more work.
pub(super) async fn before_resume(shared: &Shared, id: &str) -> Result<(), AgentError> {
    let result = shared.rpc.ask("thread/goal/get", json!({"threadId":id})).await?;
    if let Some(goal) = Option::<ThreadGoal>::deserialize(&result["goal"])?
        && matches!(goal.status, Status::Active)
    {
        let paused =
            shared.rpc.ask("thread/goal/set", json!({"threadId":id,"status":"paused","origin":"user"})).await?;
        if !matches!(ThreadGoal::deserialize(&paused["goal"])?.status, Status::Paused) {
            return Err(AgentError::Refused("Codex did not pause the saved goal.".into()));
        }
    }
    Ok(())
}

pub(super) async fn answer(shared: &Shared, value: &Value) {
    if let Ok(goal) = Option::<ThreadGoal>::deserialize(value) {
        publish(shared, goal).await;
    }
}

pub(super) async fn changed(shared: &Shared, method: &str, params: &Value) -> Result<(), AgentError> {
    let thread = ThreadId::deserialize(&params["threadId"])?;
    if shared.state.lock().thread.as_ref().is_some_and(|root| *root != thread) {
        return Ok(());
    }
    let goal = if method == "thread/goal/cleared" { None } else { Some(ThreadGoal::deserialize(&params["goal"])?) };
    publish(shared, goal).await;
    Ok(())
}

pub(super) async fn forget_missing_thread(shared: &Shared) {
    publish(shared, None).await;
}

async fn publish(shared: &Shared, goal: Option<ThreadGoal>) {
    let goal = {
        let mut state = shared.state.lock();
        if let (Some(root), Some(goal)) = (&state.thread, &goal)
            && *root != goal.thread_id
        {
            return;
        }
        let goal = goal.map(Goal::from);
        if goal.is_some() && state.goal == goal {
            return;
        }
        state.goal.clone_from(&goal);
        goal
    };
    shared.run.emit(AgentOutput::Report(Report::Goal { goal })).await;
}

pub(super) async fn start(shared: &Shared, objective: &str, budget: Option<u64>) -> Result<(), AgentError> {
    change(shared, None, Some(json!({"objective":objective,"status":"active","tokenBudget":budget}))).await
}

pub(super) async fn pause_if_working(shared: &Shared) -> Result<(), AgentError> {
    let active = shared.state.lock().goal.as_ref().filter(|g| g.status == GoalStatus::Active).map(Goal::target);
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
    let reply = apply(shared, target, params).await;
    // AgentInit marks a new run busy. A refusal or an edit to a paused goal may be all it does.
    let idle = {
        let state = shared.state.lock();
        state.last_ended.is_none()
            && state.turn.is_none()
            && state.untaken.is_empty()
            && !state.goal.as_ref().is_some_and(|g| g.status == GoalStatus::Active)
    };
    if idle {
        super::control::report_state(shared).await;
    }
    reply
}

async fn apply(shared: &Shared, target: Option<&GoalTarget>, params: Option<Value>) -> Result<(), AgentError> {
    let thread = {
        let state = shared.state.lock();
        match (target, &state.goal) {
            (None, None) => {}
            (None, Some(_)) => {
                return Err(AgentError::Refused("Clear the current goal before setting another.".into()));
            }
            (Some(want), Some(goal)) if want == &goal.target() => {}
            (Some(want), Some(goal))
                if want.status == GoalStatus::Active
                    && goal.status == GoalStatus::Paused
                    && want.created_at == goal.created_at
                    && want.objective == goal.objective => {}
            _ => return Err(AgentError::Refused("The goal changed. Check it before trying again.".into())),
        }
        if state.settings.mode.plan && params.as_ref().is_some_and(|p| p["status"] == "active") {
            return Err(AgentError::Refused("Leave Plan mode before starting or resuming a goal.".into()));
        }
        state.thread.clone().ok_or(AgentError::Exited)?
    };
    if let Some(mut params) = params {
        params["threadId"] = json!(thread);
        params["origin"] = json!("user");
        let reply = shared.rpc.ask("thread/goal/set", params).await?;
        ThreadGoal::deserialize(&reply["goal"])?;
    } else {
        shared.rpc.ask("thread/goal/clear", json!({"threadId":thread})).await?;
    }
    Ok(())
}
