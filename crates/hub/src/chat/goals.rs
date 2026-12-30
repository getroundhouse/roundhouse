use protocol::capability::Control;
use protocol::capability::turns::GoalStatus;
use protocol::client::chat_controls::GoalChange;
use protocol::client::{ApiError, ErrorCode};

fn checked(budget: Option<u64>) -> Result<Option<u64>, ApiError> {
    if budget.is_some_and(|n| n == 0 || i64::try_from(n).is_err()) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "enter a positive token budget"));
    }
    Ok(budget)
}

pub(crate) fn goal_control(change: GoalChange) -> Result<Control, ApiError> {
    Ok(match change {
        GoalChange::Unknown => return Err(ApiError::new(ErrorCode::Unsupported, "unknown goal change")),
        GoalChange::Start { objective, budget_tokens } => {
            let objective = objective.trim();
            if objective.is_empty() {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "a goal needs an objective"));
            }
            Control::SetGoal { objective: objective.into(), budget_tokens: checked(budget_tokens)? }
        }
        GoalChange::Pause { target }
        | GoalChange::Resume { target }
        | GoalChange::Budget { target, .. }
        | GoalChange::Clear { target }
            if target.status == GoalStatus::Unknown =>
        {
            return Err(ApiError::new(ErrorCode::Unsupported, "unknown goal status"));
        }
        GoalChange::Pause { target } => Control::PauseGoal { target },
        GoalChange::Resume { target } => Control::ResumeGoal { target },
        GoalChange::Budget { target, budget_tokens } => {
            Control::SetGoalBudget { target, budget_tokens: checked(budget_tokens)? }
        }
        GoalChange::Clear { target } => Control::ClearGoal { target },
    })
}
