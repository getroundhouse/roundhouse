use super::facets::{CheckCounts, Checks, Summary};
use super::phase::Phase;
use super::status::{Local, MergeState, QueueState, Review};

/// The first thing in the way of merging a workspace's pull request, or that nothing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    NoPullRequest,
    Merged,
    Closed,
    Queued(QueueState),
    /// This many files changed and not committed.
    Uncommitted(u32),
    Diverged,
    /// The pull request has this many commits that aren't here.
    Behind(u32),
    /// This many commits here aren't on the pull request.
    Unpushed(u32),
    Conflicts,
    ChangesRequested,
    Draft,
    ChecksFailed(CheckCounts),
    ChecksRunning(CheckCounts),
    /// Its checks haven't been read yet, so what's in the way can't be told.
    Reading,
    ReviewRequired,
    /// Held back by the repository's other rules, such as needing to be up to date with its base.
    Blocked,
    /// GitHub is still working out whether it can merge.
    Checking,
    Ready,
    /// GitHub said something this version doesn't know, so nothing is said beyond it being on GitHub.
    Unknown,
}

impl Standing {
    /// `checks` is `None` until they've been read. What's here and not on GitHub comes before what GitHub says, since
    /// GitHub's answers are about an older commit until it's pushed.
    pub fn of(summary: &Summary, local: Local, checks: Option<&Checks>) -> Self {
        if let Some(done_or_queued) = Self::done_or_queued(summary) {
            return done_or_queued;
        }
        if local.uncommitted > 0 {
            return Standing::Uncommitted(local.uncommitted);
        }
        match (local.ahead, local.behind) {
            (0, 0) => {}
            (0, behind) => return Standing::Behind(behind),
            (ahead, 0) => return Standing::Unpushed(ahead),
            _ => return Standing::Diverged,
        }
        Self::on_github(summary, checks)
    }

    /// Leaves out the worktree, as a wait on the pull request does.
    pub fn on_github_alone(summary: &Summary, checks: Option<&Checks>) -> Self {
        Self::done_or_queued(summary).unwrap_or_else(|| Self::on_github(summary, checks))
    }

    fn done_or_queued(summary: &Summary) -> Option<Self> {
        match summary.phase() {
            Phase::Merged => Some(Standing::Merged),
            Phase::Closed => Some(Standing::Closed),
            Phase::Queued(queue) => Some(Standing::Queued(queue)),
            Phase::Unknown => Some(Standing::Unknown),
            Phase::Open | Phase::Draft => None,
        }
    }

    fn on_github(said: &Summary, checks: Option<&Checks>) -> Self {
        if said.merge_state == MergeState::Dirty {
            return Standing::Conflicts;
        }
        if said.review == Review::ChangesRequested {
            return Standing::ChangesRequested;
        }
        if said.phase() == Phase::Draft {
            return Standing::Draft;
        }
        let Some(checks) = checks else { return Standing::Reading };
        let counts = checks.counts();
        if counts.failed > 0 {
            return Standing::ChecksFailed(counts);
        }
        if counts.pending > 0 {
            return Standing::ChecksRunning(counts);
        }
        match said.review {
            Review::Required => return Standing::ReviewRequired,
            Review::Unknown => return Standing::Unknown,
            Review::Approved | Review::ChangesRequested | Review::NotRequired => {}
        }
        match said.merge_state {
            MergeState::Behind | MergeState::Blocked => Standing::Blocked,
            MergeState::Computing => Standing::Checking,
            MergeState::Unknown => Standing::Unknown,
            MergeState::Dirty => Standing::Conflicts,
            MergeState::Draft => Standing::Draft,
            MergeState::Clean | MergeState::HasHooks | MergeState::Unstable => Standing::Ready,
        }
    }
}
