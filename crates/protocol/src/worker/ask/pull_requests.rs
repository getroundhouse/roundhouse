use crate::model::{Follow, OwnPullRequest};

#[derive(Clone, Debug, PartialEq)]
pub struct WaitAnswer {
    pub wait: Follow,
    /// A wait on pull requests it watches has none, since its watch carries what it read of them.
    pub pull_request: Option<OwnPullRequest>,
}
