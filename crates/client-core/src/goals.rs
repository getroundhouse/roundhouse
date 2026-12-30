use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::chat_controls::ChatControlState;

use crate::records::Snapshot;

impl Snapshot {
    pub fn offers_goals(&self, chat: &ChatControlState) -> bool {
        let claims = chat
            .agent
            .capabilities
            .as_ref()
            .map(|run| run.claims.as_ref())
            .or_else(|| self.agents().of(chat.agent.selection.agent).map(|agent| &agent.capabilities));
        claims.is_some_and(|claims| claims.turns.goals.is_some())
    }
}

/// An empty objective opens the chat's current goal.
pub fn objective(text: &str) -> Option<&str> {
    let rest = text.trim_start().strip_prefix("/goal")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

pub fn exhausted(goal: &Goal) -> bool {
    goal.status == GoalStatus::OverBudget && goal.budget_tokens.is_some_and(|limit| limit <= goal.used_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_a_whole_word_at_the_start_of_the_draft() {
        assert_eq!(objective(" /goal\nFix the build.\nRun tests. "), Some("Fix the build.\nRun tests."));
        assert_eq!(objective("/goal"), Some(""));
        assert_eq!(objective("/goals"), None);
        assert_eq!(objective("Explain /goal"), None);
    }

    #[test]
    fn raising_the_total_allows_resume_even_while_the_agent_still_reports_a_limit() {
        let mut goal = Goal {
            created_at: Some(17),
            objective: "Test".into(),
            status: GoalStatus::OverBudget,
            budget_tokens: Some(120),
            used_tokens: 220,
            used_seconds: None,
            turns: None,
            reply: None,
            blocked_at: None,
        };
        assert!(exhausted(&goal));
        goal.budget_tokens = Some(300);
        assert!(!exhausted(&goal));
        goal.budget_tokens = None;
        assert!(!exhausted(&goal));
    }
}
