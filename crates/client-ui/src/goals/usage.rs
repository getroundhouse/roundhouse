//! The composer and transcript show totals for the whole goal.

use protocol::capability::turns::{Goal, GoalMet};
use written_counts::whole;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub tokens: u64,
    pub budget: Option<u64>,
    pub seconds: Option<u64>,
}

impl From<&Goal> for Usage {
    fn from(goal: &Goal) -> Self {
        Self { tokens: goal.used_tokens, budget: goal.budget_tokens, seconds: goal.used_seconds }
    }
}

impl From<&GoalMet> for Usage {
    fn from(goal: &GoalMet) -> Self {
        Self { tokens: goal.used_tokens, budget: goal.budget_tokens, seconds: goal.used_seconds }
    }
}

impl Usage {
    pub(super) fn text(self) -> String {
        let tokens = whole(self.tokens);
        let amount = self
            .budget
            .map_or_else(|| format!("{tokens} tokens"), |total| format!("{tokens} of {} tokens", whole(total)));
        match self.seconds {
            Some(s) => format!("{amount} · {}m {:02}s", s / 60, s % 60),
            None => amount,
        }
    }
}
