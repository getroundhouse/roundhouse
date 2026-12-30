use serde::{Deserialize, Serialize};

use crate::model::{
    CheckState, Checks, Mergeability, ObservedCheck, PrState, PullRequest, PullRequestFollow, PullRequestNumber,
};

/// What a follow of pull requests waits for across pushes. Check failures can wake the agent without ending it.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FollowUntil {
    /// Merged or closed, or something only the agent can deal with. *Unconfirmed*
    #[default]
    #[n(1)]
    Done,
    /// Ends as `Done` does, and also once its checks have run and none failed, so the agent can then queue it.
    /// *Unconfirmed*
    #[n(2)]
    Checks,
    #[n(3)]
    RequiredChecks,
    #[n(4)]
    AllChecks,
    #[n(5)]
    Merged,
    /// One a newer worker sent, which waits as `Done` does.
    #[serde(other)]
    #[n(6)]
    Unknown,
}

/// A new read can change any of these while another PR keeps the follow open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRequestProgress {
    Waiting,
    Satisfied,
    Closed,
}

impl FollowUntil {
    /// Unknown state or incomplete evidence leaves the PR waiting.
    pub fn progress(self, row: &PullRequest) -> PullRequestProgress {
        match row.said().state {
            PrState::Merged => PullRequestProgress::Satisfied,
            PrState::Closed => PullRequestProgress::Closed,
            PrState::Unknown => PullRequestProgress::Waiting,
            PrState::Open => {
                let ready =
                    row.queued() || (row.said().mergeable == Mergeability::Mergeable && row.linear() == Some(true));
                if ready && row.checks_said().is_some_and(|checks| self.satisfied_by_checks(checks)) {
                    PullRequestProgress::Satisfied
                } else {
                    PullRequestProgress::Waiting
                }
            }
        }
    }

    fn counted(self, checks: &Checks) -> impl Iterator<Item = &ObservedCheck> {
        checks.checks.iter().filter(move |check| self == Self::AllChecks || check.required)
    }

    /// A merge follow can report failures, but passing checks alone never completes it.
    fn satisfied_by_checks(self, checks: &Checks) -> bool {
        let known = match self {
            Self::RequiredChecks => checks.requirements_known,
            Self::AllChecks => checks.revision.is_some() && !checks.checks.is_empty(),
            Self::Merged | Self::Done | Self::Checks | Self::Unknown => false,
        };
        known && self.counted(checks).all(|check| check.state == CheckState::Passed)
    }

    /// The failures that count toward this goal. The merge queue judges a pull request while it holds it.
    pub fn failed_checks(self, pull_request: &PullRequest) -> Vec<&ObservedCheck> {
        let summary = pull_request.said();
        if summary.state != PrState::Open || pull_request.queued() {
            return Vec::new();
        }
        let Some(checks) = pull_request.checks_said() else { return Vec::new() };
        self.counted(checks).filter(|check| check.state == CheckState::Failed).collect()
    }
}

impl PullRequestFollow {
    /// Only requested PRs appear in the result. A merged dependency doesn't tell us how its parent finished.
    pub fn merged_during_checks(&self) -> Vec<PullRequestNumber> {
        let Some(watch) = &self.watch else { return Vec::new() };
        if !matches!(self.until, FollowUntil::RequiredChecks | FollowUntil::AllChecks) {
            return Vec::new();
        }
        watch
            .requested
            .numbers()
            .iter()
            .copied()
            .filter(|number| watch.snapshot.get(*number).is_some_and(|pr| pr.said().state == PrState::Merged))
            .collect()
    }
}
