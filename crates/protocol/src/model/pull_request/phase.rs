use super::facets::{PullRequest, Summary};
use super::status::{MergeState, PrState, QueueState};

/// A pull request's phase as GitHub colours it: a draft is a draft whether or not it conflicts, and one in the merge
/// queue is queued.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    #[n(1)]
    Open,
    #[n(2)]
    Draft,
    #[n(3)]
    Queued(#[n(1)] QueueState),
    #[n(4)]
    Merged,
    #[n(5)]
    Closed,
    #[n(6)]
    Unknown,
}

impl Summary {
    /// The merge queue comes before a draft, since the queue merges it whatever else is true.
    pub fn phase(&self) -> Phase {
        match self.state {
            PrState::Merged => Phase::Merged,
            PrState::Closed => Phase::Closed,
            PrState::Unknown => Phase::Unknown,
            PrState::Open => match self.queue {
                Some(queue) => Phase::Queued(queue),
                None if self.is_draft || self.merge_state == MergeState::Draft => Phase::Draft,
                None => Phase::Open,
            },
        }
    }
}

impl PullRequest {
    pub fn phase(&self) -> Phase {
        self.said().phase()
    }
}
