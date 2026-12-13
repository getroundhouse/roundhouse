use super::{
    BTreeSet, CheckState, Follow, FollowEnd, FollowEnded, FollowOf, FollowUntil, MergeState, Mergeability, PrState,
    PullRequest, PullRequestFollow, PullRequestNumber, PullRequestSelection, PullRequestWatch, PullRequestsSnapshot,
    QueueState, WaitBaseline,
};

pub(in crate::hub::follows) fn scope(
    snapshot: &PullRequestsSnapshot,
    requested: &PullRequestSelection,
) -> Option<PullRequestsSnapshot> {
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

pub(in crate::hub::follows) fn baseline(snapshot: &PullRequestsSnapshot) -> Vec<WaitBaseline> {
    snapshot
        .pull_requests
        .iter()
        .map(|row| {
            let history = row.history_said();
            WaitBaseline {
                number: row.number,
                changes_requested_at_ms: history.and_then(|history| history.changes_requested_at_ms),
                left_queue_at_ms: history.and_then(|history| history.left_queue.as_ref()).map(|left| left.at_ms),
            }
        })
        .collect()
}

/// For a follow told by its task, which ends at the first problem.
///
/// Goes at worker protocol 8: a worker of protocol 6 from before follows starts one.
pub(in crate::hub::follows) fn observe(follow: &mut Follow, snapshot: &PullRequestsSnapshot, at_ms: i64) {
    let Some(scoped) = rescoped(follow, snapshot) else { return };
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &mut follow.of else { return };
    let changed = topology(watch, &scoped, snapshot);
    keep_read(watch, scoped, snapshot, at_ms, |_| true);
    if let Some(affected) = changed {
        watch.affected = affected;
        follow.ended = Some(FollowEnded { at_ms, how: FollowEnd::StackChanged });
    } else {
        judge(follow, at_ms);
    }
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

fn topology(
    watch: &PullRequestWatch,
    now: &PullRequestsSnapshot,
    full: &PullRequestsSnapshot,
) -> Option<Vec<PullRequestNumber>> {
    let merged = |number| full.get(number).is_some_and(|row| row.said().state == PrState::Merged);
    let active = |numbers: &[PullRequestNumber]| numbers.iter().copied().filter(|n| !merged(*n)).collect::<Vec<_>>();
    let placed =
        |row: &PullRequest| row.stack_said().map(|stack| (stack.destination.clone(), active(&stack.dependencies)));
    let mut changed = Vec::new();
    for old in &watch.snapshot.pull_requests {
        let number = old.number;
        if merged(number) {
            continue;
        }
        let same = now.get(number).is_some_and(|row| placed(row) == placed(old));
        if !same {
            changed.push(number);
        }
    }
    (!changed.is_empty()).then_some(changed)
}

/// Ends a follow told by its task at its first problem, as [`blocker`] finds them.
///
/// Goes at worker protocol 8: a worker of protocol 6 from before follows starts one.
pub(in crate::hub::follows) fn judge(follow: &mut Follow, at_ms: i64) {
    if follow.ended.is_some() {
        return;
    }
    let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), until, .. }) = &mut follow.of else { return };
    let mut blockers = Vec::new();
    let mut done = true;
    for row in &watch.snapshot.pull_requests {
        let number = row.number;
        let seen = watch.baseline.iter().find(|seen| seen.number == number);
        if let Some(how) = blocker(row, seen, *until) {
            blockers.push((number, how));
        }
        done &= satisfied(row, *until);
    }
    if let Some((_, how)) = blockers.first() {
        follow.ended = Some(FollowEnded { at_ms, how: *how });
        watch.affected = blockers.iter().filter(|(_, reason)| reason == how).map(|(n, _)| *n).collect();
    } else if done && !watch.snapshot.pull_requests.is_empty() {
        let how = if *until == FollowUntil::Merged { FollowEnd::Merged } else { FollowEnd::ChecksPassed };
        follow.ended = Some(FollowEnded { at_ms, how });
    }
}

/// The problems a follow told through the queue tells are found apart from these, in `told_problems`, since it goes on
/// past each.
///
/// Goes at worker protocol 8: a worker of protocol 6 from before follows starts one told by its task.
fn blocker(row: &PullRequest, seen: Option<&WaitBaseline>, until: FollowUntil) -> Option<FollowEnd> {
    let pr = row.said();
    let history = row.history_said();
    match pr.state {
        PrState::Merged | PrState::Unknown => return None,
        PrState::Closed => return Some(FollowEnd::Closed),
        PrState::Open => {}
    }
    if pr.queue == Some(QueueState::Unmergeable) {
        return Some(FollowEnd::LeftQueue);
    }
    // A queue can transiently report a conflict while merging the stack; it owns that operation.
    if queued(row) {
        return None;
    }
    let newer = |now: Option<i64>, before: Option<i64>| now.is_some_and(|now| before.is_none_or(|before| now > before));
    let left_queue_at_ms = history.and_then(|history| history.left_queue.as_ref()).map(|left| left.at_ms);
    if newer(left_queue_at_ms, seen.and_then(|seen| seen.left_queue_at_ms)) {
        return Some(FollowEnd::LeftQueue);
    }
    if pr.merge_state == MergeState::Dirty || pr.mergeable == Mergeability::Conflicting {
        return Some(FollowEnd::Conflicts);
    }
    if linear(row) == Some(false) || pr.merge_state == MergeState::Behind {
        return Some(FollowEnd::NeedsRebase);
    }
    let changes_requested_at_ms = history.and_then(|history| history.changes_requested_at_ms);
    if newer(changes_requested_at_ms, seen.and_then(|seen| seen.changes_requested_at_ms)) {
        return Some(FollowEnd::ChangesRequested);
    }
    if until == FollowUntil::Merged && pr.is_draft {
        return Some(FollowEnd::Draft);
    }
    (!until.failed_checks(row).is_empty()).then_some(FollowEnd::ChecksFailed)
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
