use crate::event::AgentTask;
use crate::model::{Follow, FollowId, FollowOf, ToldBy};

/// A chat and its subagents share one task list. A CLI wait has a matching follow, which supplies its line.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackgroundWork {
    #[n(1)]
    pub tasks: Vec<AgentTask>,
    /// Open follows in start order, with ties broken by ID.
    #[n(2)]
    pub follows: Vec<OpenFollow>,
}

impl rrpc::Apply<Self> for BackgroundWork {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        *self = next;
        Ok(())
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenFollow {
    #[n(1)]
    pub id: FollowId,
    #[n(2)]
    pub of: FollowOf,
    #[n(3)]
    pub told_by: ToldBy,
}

impl From<Follow> for OpenFollow {
    fn from(follow: Follow) -> Self {
        Self { id: follow.id, of: follow.of, told_by: follow.told_by }
    }
}
