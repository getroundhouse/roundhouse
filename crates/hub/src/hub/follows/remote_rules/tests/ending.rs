//! What ends a follow, and what never does.

use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{
    CheckState, Follow, FollowEnd, FollowUntil, Mergeability, ObservedCheck, PrState, PullRequestSelection,
    PullRequestsSnapshot, ToldBy,
};

use super::super::{expired, follow_on};
use super::parts::{checks, checks_of, ended, number, snapshot, stack, summary};
use crate::store::Told;

fn following() -> Follow {
    Follow { told_by: ToldBy::Prompt, ..pull_request_wait("a") }
}

/// Reads `now`, and answers with how it ended the follow.
fn read(follow: &mut Follow, now: &PullRequestsSnapshot, at_ms: i64) -> Option<FollowEnd> {
    follow_on(follow, &mut Told::default(), now, at_ms);
    ended(follow)
}

#[test]
fn required_checks_ignore_optional_failures_but_all_checks_do_not() {
    let mut required = following();
    let mut all = required.clone();
    pull_requests_of_mut(&mut all).until = FollowUntil::AllChecks;
    let mut now = snapshot(&required);
    let of = checks(&mut now.pull_requests[0]);
    of[0].state = CheckState::Passed;
    of.push(ObservedCheck { name: "optional".into(), required: false, state: CheckState::Failed, ..of[0].clone() });

    assert_eq!(read(&mut required, &now, 2), Some(FollowEnd::ChecksPassed));
    assert_eq!(read(&mut all, &now, 2), None);
}

#[test]
fn unknown_requirements_mergeability_and_missing_checks_never_pass() {
    for case in 0..5 {
        let mut follow = following();
        let mut now = snapshot(&follow);
        let row = &mut now.pull_requests[0];
        checks(row)[0].state = CheckState::Passed;
        match case {
            0 => checks_of(row).requirements_known = false,
            1 => summary(row).mergeable = Mergeability::Unknown,
            2 => stack(row).linear = None,
            3 => checks(row)[0].state = CheckState::Pending,
            4 => checks(row)[0].state = CheckState::Unknown,
            _ => unreachable!(),
        }

        assert_eq!(read(&mut follow, &now, 2), None, "case {case}");
    }
}

/// As one kept without the pull requests it had read, it isn't done for having none.
#[test]
fn every_requested_pull_request_must_be_read_and_pass() {
    let mut follow = following();
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    watch.requested = PullRequestSelection::try_from(vec![number(7), number(9)]).unwrap();
    let mut now = watch.snapshot.clone();
    watch.snapshot.pull_requests.clear();
    checks(&mut now.pull_requests[0])[0].state = CheckState::Passed;

    let only_seven = read(&mut follow, &now, 2);
    now.pull_requests.push(pull_request(9));
    let nine_running = read(&mut follow, &now, 3);
    checks(&mut now.pull_requests[1])[0].state = CheckState::Passed;
    let both = read(&mut follow, &now, 4);

    assert_eq!((only_seven, nine_running, both), (None, None, Some(FollowEnd::ChecksPassed)));
}

/// Reads can finish out of order, and one in the foreground can leave out a pull request that has left the stack.
#[test]
fn a_read_from_before_or_without_one_it_watches_changes_nothing() {
    let mut follow = following();
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    stack(&mut watch.snapshot.pull_requests[0]).dependencies = vec![number(3)];
    watch.snapshot.pull_requests.push(pull_request(3));
    let kept = follow.clone();
    let mut older = snapshot(&follow);
    older.observed_at_ms -= 1;
    summary(&mut older.pull_requests[0]).state = PrState::Merged;
    let mut partial = snapshot(&follow);
    stack(&mut partial.pull_requests[0]).dependencies.clear();
    partial.pull_requests.pop();

    read(&mut follow, &older, 2);
    read(&mut follow, &partial, 2);

    assert_eq!(follow, kept);
}

#[test]
fn a_deadline_ends_it_without_a_read_and_a_later_read_leaves_it_as_it_ended() {
    let mut follow = following();
    pull_requests_of_mut(&mut follow).watch.as_mut().unwrap().deadline_at_ms = Some(4);

    expired(&mut follow, 3);
    assert_eq!(ended(&follow), None);
    expired(&mut follow, 4);
    let timed_out = follow.clone();
    let mut now = snapshot(&follow);
    checks(&mut now.pull_requests[0])[0].state = CheckState::Passed;
    read(&mut follow, &now, 5);

    assert_eq!(ended(&follow), Some(FollowEnd::TimedOut));
    assert_eq!(pull_requests_of(&follow), pull_requests_of(&timed_out));
}
