use std::collections::BTreeSet;

use protocol::model::{
    Follow, FollowOf, FollowUntil, PrState, PullRequestFollow, PullRequestNumber, PullRequestProgress,
    PullRequestSelection, PullRequestWatch, PullRequestsSnapshot,
};

/// A requested PR stays in scope even when closed, since it can reopen. Only an open one needs its stack.
fn scope(snapshot: &PullRequestsSnapshot, requested: &PullRequestSelection) -> Option<PullRequestsSnapshot> {
    let mut numbers: BTreeSet<_> = requested.numbers().iter().copied().collect();
    for number in requested.numbers() {
        let row = snapshot.get(*number)?;
        if row.said().state == PrState::Open {
            for lower in &row.stack_said()?.dependencies {
                if snapshot.get(*lower)?.said().state != PrState::Closed {
                    numbers.insert(*lower);
                }
            }
        }
    }
    let mut pull_requests = Vec::new();
    for number in numbers {
        pull_requests.push(snapshot.get(number)?.clone());
    }
    Some(PullRequestsSnapshot {
        repository: snapshot.repository.clone(),
        observed_at_ms: snapshot.observed_at_ms,
        pull_requests,
    })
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

/// Keep the current scope and any previously watched dependencies that merged.
pub(super) fn keep_read(
    watch: &mut PullRequestWatch,
    mut scoped: PullRequestsSnapshot,
    snapshot: &PullRequestsSnapshot,
    at_ms: i64,
) {
    // A merged dependency still counts as satisfied. Drop others that left the stack.
    for previous in &watch.snapshot.pull_requests {
        if scoped.get(previous.number).is_none()
            && let Some(now) = snapshot.get(previous.number).filter(|now| now.said().state == PrState::Merged)
        {
            scoped.pull_requests.push(now.clone());
        }
    }
    watch.snapshot = scoped;
    watch.last_attempt_at_ms = at_ms;
    watch.read_error = None;
}

/// Recomputed from a complete read. An open PR that passed may have a new push before its peers finish.
pub(super) enum GroupProgress {
    Waiting,
    Satisfied,
    PartiallyCompleted(Vec<PullRequestNumber>),
    Closed(Vec<PullRequestNumber>),
}

impl GroupProgress {
    pub(super) fn of(watch: &PullRequestWatch, until: FollowUntil) -> Self {
        let mut closed = Vec::new();
        for row in &watch.snapshot.pull_requests {
            match until.progress(row) {
                PullRequestProgress::Waiting => return Self::Waiting,
                PullRequestProgress::Satisfied => {}
                PullRequestProgress::Closed => closed.push(row.number),
            }
        }
        if watch.snapshot.pull_requests.is_empty() {
            Self::Waiting
        } else if closed.is_empty() {
            Self::Satisfied
        } else if closed.len() == watch.requested.numbers().len() {
            Self::Closed(closed)
        } else {
            Self::PartiallyCompleted(closed)
        }
    }
}
