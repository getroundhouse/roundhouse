use protocol::capability::Control;
use protocol::client::agent::GoalChange;
use protocol::client::{ApiError, ErrorCode};

use super::super::LiveSession;
use super::requests::Sent;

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
            _=stopped.changed()=>return Err(ApiError::new(ErrorCode::Conflict,"stopped before changing the goal")),
            guard=handing=>guard,
        };
        self.can_be_asked(&hub).await?;
        let control = match change {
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
        };
        if !self.available_claims(&hub).is_some_and(|claims| control.allowed(&claims)) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this agent doesn't support goals"));
        }
        self.warn_if_setup_failed(&hub).await;
        match self.send_to_agent(|_| control.clone()).await? {
            Sent::Took => Ok(()),
            Sent::AfterTheTurn => Err(ApiError::new(ErrorCode::Conflict, "try changing the goal after this turn")),
        }
    }
}

fn checked(budget: Option<u64>) -> Result<Option<u64>, ApiError> {
    if budget.is_some_and(|n| n == 0 || i64::try_from(n).is_err()) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "enter a positive token budget"));
    }
    Ok(budget)
}
