use protocol::capability::Control;
use protocol::capability::turns::{GoalAction, GoalResolution, GoalStatus};
use protocol::client::agent::GoalChange;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::worker::Delivery;

use super::super::{LiveSession, Origin};

impl LiveSession {
    pub(super) async fn change_goal(
        &self,
        change: GoalChange,
        mut stopped: tokio::sync::watch::Receiver<()>,
    ) -> Result<(), ApiError> {
        let hub = self.hub()?;
        let handing = async {
            hub.wait_for_setup(&self.workspace_id).await;
            self.handing.lock().await
        };
        let _handing = tokio::select! {
            biased;
            _ = stopped.changed() => return Err(withdrawn()),
            guard = handing => guard,
        };
        self.can_be_asked(&hub).await?;
        let decision = match &change {
            GoalChange::Resume { target } => Some((target.clone(), GoalAction::Resumed)),
            GoalChange::Clear { target } => Some((target.clone(), GoalAction::Cleared)),
            GoalChange::Pause { .. } | GoalChange::Start { .. } | GoalChange::Budget { .. } => None,
        };
        let control = goal_control(change)?;
        if !self.available_claims(&hub).is_some_and(|claims| control.allowed(&claims)) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent doesn't support goals"));
        }
        self.warn_if_setup_failed(&hub).await;
        let block = if let Some((target, action)) = decision.filter(|(t, _)| t.status == GoalStatus::Blocked) {
            let id = self.id.clone();
            hub.blocking(move |store| store.blocked_goal(&id, &target)).await?.map(|event| (event, action))
        } else {
            None
        };
        if stopped.has_changed().unwrap_or(true) {
            return Err(withdrawn());
        }
        let link = self.ensure_agent().await?;
        if stopped.has_changed().unwrap_or(true) {
            return Err(withdrawn());
        }
        let run = self.state.lock().agent;
        match self.control_agent(&link, control).await? {
            Delivery::AgentNotRunning => {
                let mut state = self.state.lock();
                if state.agent == run {
                    state.agent = None;
                }
                Err(ApiError::new(ErrorCode::Conflict, "the agent exited before confirming the goal change"))
            }
            Delivery::Delivered => {
                if let Some((event, action)) = block {
                    let blocked = event.seq;
                    let wait_ms = hub.now_ms().checked_sub(event.ts_ms).and_then(|ms| u64::try_from(ms).ok());
                    let resolution = GoalResolution { action, wait_ms };
                    self.record(Origin::Hub, EventBody::GoalResolved { blocked, resolution }, None).await?;
                }
                Ok(())
            }
            Delivery::AfterTheTurn => Err(ApiError::new(ErrorCode::Conflict, "try changing the goal after this turn")),
        }
    }
}

fn checked(budget: Option<u64>) -> Result<Option<u64>, ApiError> {
    if budget.is_some_and(|n| n == 0 || i64::try_from(n).is_err()) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "enter a positive token budget"));
    }
    Ok(budget)
}

fn withdrawn() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "stopped before changing the goal")
}

fn goal_control(change: GoalChange) -> Result<Control, ApiError> {
    Ok(match change {
        GoalChange::Start { objective, budget_tokens } => {
            let objective = objective.trim();
            if objective.is_empty() {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "a goal needs an objective"));
            }
            Control::SetGoal { objective: objective.into(), budget_tokens: checked(budget_tokens)? }
        }
        GoalChange::Pause { target } => Control::PauseGoal { target },
        GoalChange::Resume { target } => Control::ResumeGoal { target },
        GoalChange::Budget { target, budget_tokens } => {
            Control::SetGoalBudget { target, budget_tokens: checked(budget_tokens)? }
        }
        GoalChange::Clear { target } => Control::ClearGoal { target },
    })
}
