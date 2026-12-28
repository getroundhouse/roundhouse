use std::collections::BTreeSet;

use protocol::model::{
    CheckState, Follow, FollowOf, FollowUntil, Mergeability, PrState, PullRequest, PullRequestFollow,
    PullRequestSelection, PullRequestWatch, PullRequestsSnapshot, QueueState,
};

fn scope(snapshot: &PullRequestsSnapshot, requested: &PullRequestSelection) -> Option<PullRequestsSnapshot> {
    let mut numbers: BTreeSet<_> = requested.numbers().iter().copied().collect();
    for number in requested.numbers() {
        numbers.extend(snapshot.get(*number)?.stack_said()?.dependencies.iter().copied());
    }
    let mut pull_requests = Vec::new();
    for number in numbers {
        pull_requests.push(snapshot.get(number)?.clone());
    }
    Some(PullRequestsSnapshot { pull_requests, ..snapshot.clone() })
}

/// The read as the follow's scope has it now, unless it says nothing newer than what the follow has.
pub(super) fn rescoped(follow: &Follow, snapshot: &PullRequestsSnapshot) -> Option<PullRequestsSnapshot> {
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &follow.of else { return None };
    // One read before the snapshot the follow has, which can finish after it, as a read in the background that began
    // before a follow's start read, says nothing newer.
    if follow.ended.is_some()
        || watch.snapshot.repository != snapshot.repository
        || snapshot.observed_at_ms < watch.snapshot.observed_at_ms
    {
        return None;
    }
    // A foreground read may omit a lower PR that has left the stack. Only a read covering the prior scope
    // can distinguish an expected merge from a changed dependency; scheduled reads include that history.
    if watch.snapshot.pull_requests.iter().any(|row| snapshot.get(row.number).is_none()) {
        return None;
    }
    scope(snapshot, &watch.requested)
}

/// What the follow last read, `scoped`, with each it watched before that has left its scope and is `kept`, as
/// `snapshot` has it.
pub(super) fn keep_read(
    watch: &mut PullRequestWatch,
    mut scoped: PullRequestsSnapshot,
    snapshot: &PullRequestsSnapshot,
    at_ms: i64,
    kept: impl Fn(&PullRequest) -> bool,
) {
    // Keep merged lower entries in the result, and record the current state of removed entries for diagnosis.
    for previous in &watch.snapshot.pull_requests {
        if scoped.get(previous.number).is_none()
            && let Some(now) = snapshot.get(previous.number).filter(|now| kept(now))
        {
            scoped.pull_requests.push(now.clone());
        }
    }
    watch.snapshot = scoped;
    watch.last_attempt_at_ms = at_ms;
    watch.read_error = None;
}

pub(super) fn satisfied(row: &PullRequest, until: FollowUntil) -> bool {
    let pr = row.said();
    if pr.state == PrState::Merged {
        return true;
    }
    if pr.state != PrState::Open {
        return false;
    }
    let structural = queued(row) || (pr.mergeable == Mergeability::Mergeable && linear(row) == Some(true));
    let Some(checks) = row.checks_said().filter(|_| structural) else { return false };
    match until {
        FollowUntil::RequiredChecks => {
            checks.requirements_known
                && (checks.checks.iter()).filter(|check| check.required).all(|check| check.state == CheckState::Passed)
        }
        FollowUntil::AllChecks => {
            checks.revision.is_some()
                && !checks.checks.is_empty()
                && checks.checks.iter().all(|check| check.state == CheckState::Passed)
        }
        FollowUntil::Merged | FollowUntil::Done | FollowUntil::Checks | FollowUntil::Unknown => false,
    }
}

/// Whether the one under it is an ancestor of its head, where its stack was read.
pub(super) fn linear(row: &PullRequest) -> Option<bool> {
    row.stack_said().and_then(|stack| stack.linear)
}

pub(super) fn queued(row: &PullRequest) -> bool {
    row.said().queue.is_some_and(QueueState::holds)
}
