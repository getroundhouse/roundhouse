use protocol::capability::turns::{Goal, GoalStatus};
use protocol::model::Session;

use crate::records::Snapshot;

impl Snapshot {
    pub fn offers_goals(&self, session: &Session) -> bool {
        let claims = session
            .agent_capabilities
            .as_ref()
            .map(|run| run.claims.as_ref())
            .or_else(|| self.agents().of(session.agent).map(|agent| &agent.capabilities));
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

pub fn budget(text: &str, goal: Option<&Goal>) -> Result<Option<u64>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let amount = text
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && i64::try_from(*n).is_ok())
        .ok_or("Enter a positive whole number of tokens.")?;
    if goal.is_some_and(|g| amount <= g.used_tokens) {
        return Err("Set a total higher than the tokens already used.");
    }
    Ok(Some(amount))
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
        };
        assert!(exhausted(&goal));
        for text in ["0", "1.2", "-1", "220", "18446744073709551615"] {
            assert!(budget(text, Some(&goal)).is_err());
        }
        goal.budget_tokens = budget(" 300 ", Some(&goal)).unwrap();
        assert!(!exhausted(&goal));
        assert_eq!(budget("", Some(&goal)), Ok(None));
    }
}
