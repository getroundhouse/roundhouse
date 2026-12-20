//! A follow told through the queue, judged over reads as its pull requests change.

use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{FollowNews, LeftQueue, QueueRemovalReason, ToldBy};

use super::super::{
    CheckState, Follow, FollowUntil, MergeState, Mergeability, PrState, PullRequestNumber, QueueState, already,
    follow_on, start_told,
};
use super::parts::{checks, checks_of, history, number, snapshot, stack, summary};
use crate::store::Told;

fn failed(number: PullRequestNumber) -> Vec<FollowNews> {
    vec![FollowNews::ChecksFailed { pull_request: number, checks: vec!["checks".into()] }]
}

/// The queue takes out one it says it can't merge, so GitHub dating its leaving after, a read later here, is what was
/// told already. Leaving it again is news.
#[test]
fn a_follow_told_through_the_queue_tells_the_queue_giving_up_once() {
    let (mut follow, mut told) = (Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") }, Told::default());
    let mut read = |queue: Option<QueueState>, left_at_ms: Option<i64>, at_ms: i64| {
        let mut now = snapshot(&follow);
        now.observed_at_ms = at_ms;
        summary(&mut now.pull_requests[0]).queue = queue;
        history(&mut now.pull_requests[0]).left_queue =
            left_at_ms.map(|at_ms| LeftQueue { at_ms, reason: "failed_checks".into() });
        follow_on(&mut follow, &mut told, &now, at_ms)
    };
    let left = |reason| vec![FollowNews::LeftQueue { pull_request: number(7), reason: Some(reason) }];

    let giving_up = read(Some(QueueState::Unmergeable), None, 2);
    let taken_out = read(None, None, 3);
    let dated = read(None, Some(3), 4);
    let read_again = read(None, Some(3), 5);
    let left_again = read(None, Some(6), 6);

    let giving_up_again = read(Some(QueueState::Unmergeable), Some(6), 7);
    let requeued = read(Some(QueueState::Queued), Some(6), 8);
    let dated_at_once = read(Some(QueueState::Unmergeable), Some(9), 9);

    assert_eq!(giving_up, left(QueueRemovalReason::Unknown));
    assert_eq!((taken_out, dated, read_again), (vec![], vec![], vec![]));
    assert_eq!(left_again, left(QueueRemovalReason::FailedChecks));
    assert_eq!(giving_up_again, left(QueueRemovalReason::Unknown), "the previous exit can't say why");
    assert!(requeued.is_empty());
    assert_eq!(dated_at_once, left(QueueRemovalReason::FailedChecks));
}

/// GitHub drops one that merged from those above it, or still lists it for a while, and neither moves what's above.
#[test]
fn a_follow_told_through_the_queue_tells_no_stack_change_when_one_below_merges() {
    let (mut follow, mut told) = (Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") }, Told::default());
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    stack(&mut watch.snapshot.pull_requests[0]).dependencies = vec![number(3)];
    watch.snapshot.pull_requests.push(pull_request(3));
    let started = snapshot(&follow);
    start_told(&mut follow, &mut told, &started, 1);
    let mut listed = started;
    summary(&mut listed.pull_requests[1]).state = PrState::Merged;
    let mut dropped = listed.clone();
    stack(&mut dropped.pull_requests[0]).dependencies.clear();
    let mut inserted = dropped.clone();
    stack(&mut inserted.pull_requests[0]).dependencies = vec![number(2)];
    inserted.pull_requests.push(pull_request(2));

    let still_listed = follow_on(&mut follow.clone(), &mut told.clone(), &listed, 2);
    let merged = follow_on(&mut follow, &mut told, &dropped, 2);
    let restacked = follow_on(&mut follow, &mut told, &inserted, 3);

    assert_eq!((still_listed, merged), (vec![], vec![]));
    assert_eq!(restacked, [FollowNews::StackChanged { pull_request: number(7) }]);
}

/// The news each read of #7 tells, as GitHub says how it merges.
fn told_as_it_merges(reads: &[(MergeState, Mergeability)]) -> Vec<Vec<FollowNews>> {
    let (mut follow, mut told) = (Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") }, Told::default());
    (reads.iter().zip(2..))
        .map(|(&(merge_state, mergeable), at_ms)| {
            let mut now = snapshot(&follow);
            let said = summary(&mut now.pull_requests[0]);
            (said.merge_state, said.mergeable) = (merge_state, mergeable);
            follow_on(&mut follow, &mut told, &now, at_ms)
        })
        .collect()
}

/// GitHub says it doesn't know while it works out whether a pull request merges, which isn't saying it does.
#[test]
fn a_follow_told_through_the_queue_tells_a_problem_once_on_one_head_while_github_works_out_merging() {
    let (dirty, behind) =
        ((MergeState::Dirty, Mergeability::Conflicting), (MergeState::Behind, Mergeability::Mergeable));
    let (working_out, clean) =
        ((MergeState::Computing, Mergeability::Unknown), (MergeState::Clean, Mergeability::Mergeable));

    let conflicts = told_as_it_merges(&[dirty, working_out, dirty, clean, dirty]);
    let rebases = told_as_it_merges(&[behind, working_out, behind, clean, behind]);

    let conflict = vec![FollowNews::Conflicts { pull_request: number(7) }];
    assert_eq!(conflicts, [conflict.clone(), vec![], vec![], vec![], conflict]);
    let rebase = vec![FollowNews::NeedsRebase { pull_request: number(7) }];
    assert_eq!(rebases, [rebase.clone(), vec![], vec![], vec![], rebase]);
}

/// The queue owns one it's merging, so a read while it does says nothing of what was told before.
#[test]
fn a_follow_told_through_the_queue_keeps_what_it_told_while_the_queue_has_it() {
    let mut follow = Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") };
    pull_requests_of_mut(&mut follow).until = FollowUntil::AllChecks;
    let mut told = Told::default();
    let mut read = |queue: Option<QueueState>, left_at_ms: Option<i64>, at_ms: i64| {
        let mut now = snapshot(&follow);
        checks(&mut now.pull_requests[0])[0].state = CheckState::Failed;
        summary(&mut now.pull_requests[0]).queue = queue;
        history(&mut now.pull_requests[0]).left_queue =
            left_at_ms.map(|at_ms| LeftQueue { at_ms, reason: "failed_checks".into() });
        follow_on(&mut follow, &mut told, &now, at_ms)
    };

    let failed = read(None, None, 2);
    let queued = read(Some(QueueState::Queued), None, 3);
    let left = read(None, Some(4), 4);

    assert_eq!(failed, [FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["checks".into()] }]);
    assert!(queued.is_empty());
    assert_eq!(
        left,
        [FollowNews::LeftQueue { pull_request: number(7), reason: Some(QueueRemovalReason::FailedChecks) }]
    );
}

/// Its checks failing is told once for each revision they fail on, and again on one they failed on after they passed,
/// as when they're run again. Its merging ends it.
#[test]
fn a_check_failing_is_told_once_on_each_revision_and_again_once_it_has_passed() {
    let mut follow = Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") };
    pull_requests_of_mut(&mut follow).until = FollowUntil::Merged;
    let mut told = Told::default();
    let mut read = |state: Option<CheckState>, revision: &str, at_ms: i64| {
        let mut now = snapshot(&follow);
        now.observed_at_ms = at_ms;
        let row = &mut now.pull_requests[0];
        match state {
            Some(state) => checks(row)[0].state = state,
            None => summary(row).state = PrState::Merged,
        }
        checks_of(row).revision = Some(revision.into());
        follow_on(&mut follow, &mut told, &now, at_ms)
    };
    let (fails, passes) = (Some(CheckState::Failed), Some(CheckState::Passed));

    let heard = [
        read(fails, "a", 2),
        read(fails, "a", 3),
        read(passes, "a", 4),
        read(fails, "b", 5),
        read(fails, "c", 6),
        read(passes, "c", 7),
        read(fails, "c", 8),
        read(None, "c", 9),
    ];

    let merged = vec![FollowNews::Reached { until: FollowUntil::Merged, pull_requests: vec![number(7)] }];
    let (told, none) = (failed(number(7)), Vec::new());
    assert_eq!(heard, [told.clone(), none.clone(), none.clone(), told.clone(), told.clone(), none, told, merged]);
}

/// #6, which was under #7, failing as it starts is said as it starts, and not told. It leaving the stack still open is
/// told as #7's place changing, once, and #6 is followed no more.
#[test]
fn one_leaving_the_stack_open_is_told_once_and_followed_no_more() {
    let (mut follow, mut told) = (Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") }, Told::default());
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    stack(&mut watch.snapshot.pull_requests[0]).dependencies = vec![number(6)];
    let mut six = pull_request(6);
    checks(&mut six)[0].state = CheckState::Failed;
    watch.snapshot.pull_requests.push(six);
    let started = snapshot(&follow);
    start_told(&mut follow, &mut told, &started, 1);
    let mut unstacked = started.clone();
    stack(&mut unstacked.pull_requests[0]).dependencies.clear();
    let mut conflicting = unstacked.clone();
    summary(&mut conflicting.pull_requests[1]).merge_state = MergeState::Dirty;

    let said = already(&follow);
    let left = follow_on(&mut follow, &mut told, &unstacked, 2);
    let again = follow_on(&mut follow, &mut told, &unstacked, 3);
    let below_conflicts = follow_on(&mut follow, &mut told, &conflicting, 4);

    assert_eq!(said, failed(number(6)));
    assert_eq!(left, [FollowNews::StackChanged { pull_request: number(7) }]);
    assert_eq!((again, below_conflicts), (vec![], vec![]));
    assert_eq!(pull_requests_of(&follow).watch.clone().unwrap().numbers(), [number(7)], "#6 isn't followed now");
}

/// GitHub dates when it last left the queue and when changes were last requested, so one from before a follow started
/// while the queue had it isn't news once it leaves the queue.
#[test]
fn a_follow_started_while_queued_tells_only_what_github_dates_after() {
    let (mut follow, mut told) = (Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") }, Told::default());
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    let seven = &mut watch.snapshot.pull_requests[0];
    summary(seven).queue = Some(QueueState::Queued);
    history(seven).changes_requested_at_ms = Some(1);
    history(seven).left_queue = Some(LeftQueue { at_ms: 1, reason: "failed_checks".into() });
    let started = snapshot(&follow);
    start_told(&mut follow, &mut told, &started, 1);
    let mut left = started.clone();
    summary(&mut left.pull_requests[0]).queue = None;
    history(&mut left.pull_requests[0]).left_queue = Some(LeftQueue { at_ms: 2, reason: "manual".into() });

    let read = follow_on(&mut follow, &mut told, &left, 2);

    assert_eq!(
        read,
        [FollowNews::LeftQueue { pull_request: number(7), reason: Some(QueueRemovalReason::Manual) }],
        "and not the changes asked for before"
    );
}

/// The same read can find a problem and end the follow, as a review asking for changes on #7 as its checks pass.
#[test]
fn a_read_that_ends_a_follow_tells_what_else_it_found_first() {
    let (mut follow, mut told) = (Follow { told_by: ToldBy::Queue, ..pull_request_wait("a") }, Told::default());
    let mut passed = snapshot(&follow);
    checks(&mut passed.pull_requests[0])[0].state = CheckState::Passed;
    history(&mut passed.pull_requests[0]).changes_requested_at_ms = Some(2);

    let read = follow_on(&mut follow, &mut told, &passed, 2);

    let reached = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![number(7)] };
    assert_eq!(read, [FollowNews::ChangesRequested { pull_request: number(7) }, reached]);
}
