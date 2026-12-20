use protocol::capability::Control;
use protocol::capability::turns::{GoalAction, GoalResolution, GoalStatus};
use protocol::client::agent::GoalChange;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;

use super::super::{LiveSession, Origin};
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
        let decision = match &change {
            GoalChange::Resume { target } => Some((target.clone(), GoalAction::Resumed)),
            GoalChange::Clear { target } => Some((target.clone(), GoalAction::Cleared)),
            GoalChange::Pause { .. } | GoalChange::Start { .. } | GoalChange::Budget { .. } => None,
        };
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
        let block = if let Some((target, action)) = decision.filter(|(t, _)| t.status == GoalStatus::Blocked) {
            let id = self.id.clone();
            hub.blocking(move |store| store.blocked_goal(&id, &target)).await?.map(|(seq, at)| (seq, at, action))
        } else {
            None
        };
        match self.send_to_agent(|_| control.clone()).await? {
            Sent::Took => {
                if let Some((blocked, at, action)) = block {
                    let wait_ms = hub.now_ms().checked_sub(at).and_then(|ms| u64::try_from(ms).ok());
                    let resolution = GoalResolution { action, wait_ms };
                    self.record(Origin::Hub, EventBody::GoalResolved { blocked, resolution }, None).await?;
                }
                Ok(())
            }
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
