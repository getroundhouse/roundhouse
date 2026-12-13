//! The parts of a follow and its pull requests that a test reads or changes.

use protocol::fixtures::pull_requests_of;
use protocol::model::{Checks, History, ObservedCheck, Stack, Summary};

use super::super::{Follow, FollowEnd, PullRequest, PullRequestNumber, PullRequestsSnapshot};

pub(super) fn number(n: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(n).unwrap()
}
pub(super) fn snapshot(follow: &Follow) -> PullRequestsSnapshot {
    pull_requests_of(follow).watch.as_ref().unwrap().snapshot.clone()
}
pub(super) fn ended(follow: &Follow) -> Option<FollowEnd> {
    follow.ended.map(|e| e.how)
}
pub(super) fn summary(pr: &mut PullRequest) -> &mut Summary {
    &mut pr.summary.said
}
pub(super) fn history(pr: &mut PullRequest) -> &mut History {
    &mut pr.history.as_mut().unwrap().said
}
pub(super) fn stack(pr: &mut PullRequest) -> &mut Stack {
    &mut pr.stack.as_mut().unwrap().said
}
pub(super) fn checks_of(pr: &mut PullRequest) -> &mut Checks {
    &mut pr.checks.as_mut().unwrap().said
}
pub(super) fn checks(pr: &mut PullRequest) -> &mut Vec<ObservedCheck> {
    &mut checks_of(pr).checks
}
