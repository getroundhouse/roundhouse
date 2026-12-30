//! What ends a follow, and what never does.

use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{
    CheckState, Follow, FollowEnd, FollowNews, FollowUntil, Mergeability, ObservedCheck, PrState, PullRequestSelection,
    PullRequestsSnapshot, ToldBy,
};

use super::super::{already, expired, follow_on, start_told};
use super::parts::{checks, checks_of, ended, failed, number, snapshot, stack, summary};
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

fn pair(until: FollowUntil) -> Follow {
    let mut follow = following();
    let of = pull_requests_of_mut(&mut follow);
    of.until = until;
    let watch = of.watch.as_mut().unwrap();
    watch.requested = PullRequestSelection::try_from(vec![number(7), number(9)]).unwrap();
    watch.snapshot.pull_requests.push(pull_request(9));
    follow
}

#[test]
fn a_closed_member_can_reopen_while_another_waits_but_a_finished_follow_stays_finished() {
    let mut follow = pair(FollowUntil::Merged);
    let mut now = snapshot(&follow);
    let mut told = Told::default();
    summary(&mut now.pull_requests[0]).state = PrState::Closed;
    start_told(&mut follow, &mut told, &now, 1);
    assert_eq!(already(&follow), [FollowNews::PullRequestClosed { pull_request: number(7) }]);
    assert_eq!(ended(&follow), None);
    assert!(follow_on(&mut follow, &mut told, &now, 2).is_empty());

    summary(&mut now.pull_requests[0]).state = PrState::Unknown;
    assert!(follow_on(&mut follow, &mut told, &now, 3).is_empty());
    summary(&mut now.pull_requests[0]).state = PrState::Open;
    summary(&mut now.pull_requests[1]).state = PrState::Merged;
    assert_eq!(follow_on(&mut follow, &mut told, &now, 4), [FollowNews::Reopened { pull_request: number(7) }]);
    assert_eq!(ended(&follow), None);
    assert!(follow_on(&mut follow, &mut told, &now, 5).is_empty());
    summary(&mut now.pull_requests[0]).state = PrState::Merged;
    assert_eq!(
        follow_on(&mut follow, &mut told, &now, 6),
        [FollowNews::Reached { until: FollowUntil::Merged, pull_requests: vec![number(7), number(9)], merged: vec![] }]
    );
    assert_eq!(ended(&follow), Some(FollowEnd::Merged));
    let finished = follow.clone();
    summary(&mut now.pull_requests[0]).state = PrState::Open;
    assert!(follow_on(&mut follow, &mut told, &now, 7).is_empty());
    assert_eq!(follow, finished);
}

#[test]
fn a_push_can_return_a_passing_member_to_waiting_as_the_other_closes() {
    for until in [FollowUntil::RequiredChecks, FollowUntil::AllChecks] {
        let mut follow = pair(until);
        let mut now = snapshot(&follow);
        let mut told = Told::default();
        checks(&mut now.pull_requests[0])[0].state = CheckState::Passed;
        assert!(follow_on(&mut follow, &mut told, &now, 2).is_empty());
        summary(&mut now.pull_requests[0]).head = "new".into();
        checks_of(&mut now.pull_requests[0]).revision = Some("new".into());
        checks(&mut now.pull_requests[0])[0].state = CheckState::Pending;
        summary(&mut now.pull_requests[1]).state = PrState::Closed;
        assert_eq!(
            follow_on(&mut follow, &mut told, &now, 3),
            [FollowNews::PullRequestClosed { pull_request: number(9) }]
        );
        assert_eq!(ended(&follow), None);
        checks(&mut now.pull_requests[0])[0].state = CheckState::Failed;
        assert_eq!(follow_on(&mut follow, &mut told, &now, 4), [failed(number(7), until, "new")]);
        checks(&mut now.pull_requests[0])[0].state = CheckState::Passed;
        assert_eq!(
            follow_on(&mut follow, &mut told, &now, 5),
            [FollowNews::FinishedWithClosures {
                until,
                satisfied: vec![number(7)],
                closed: vec![number(9)],
                merged: vec![]
            }]
        );
        assert_eq!(ended(&follow), Some(FollowEnd::PartiallyCompleted));
    }
}

#[test]
fn a_final_read_reports_each_closure_once_and_only_counts_requested_prs_in_the_result() {
    let mut follow = pair(FollowUntil::Merged);
    let mut now = snapshot(&follow);
    let mut told = Told::default();
    stack(&mut now.pull_requests[0]).dependencies = vec![number(3)];
    now.pull_requests.push(pull_request(3));
    start_told(&mut follow, &mut told, &now, 1);
    for pr in &mut now.pull_requests[..2] {
        summary(pr).state = PrState::Closed;
    }
    let expected = FollowNews::FinishedWithClosures {
        until: FollowUntil::Merged,
        satisfied: vec![],
        closed: vec![number(7), number(9)],
        merged: vec![],
    };
    let mut with_merged_dependency = now.clone();
    summary(&mut with_merged_dependency.pull_requests[2]).state = PrState::Merged;
    for closing in [&now, &with_merged_dependency] {
        let mut follow = follow.clone();
        let news = follow_on(&mut follow, &mut told.clone(), closing, 2);
        assert_eq!(news.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(ended(&follow), Some(FollowEnd::Closed));
    }
}

#[test]
fn a_dependency_only_holds_up_an_open_target_unless_it_was_requested_too() {
    let mut single = following();
    let mut now = snapshot(&single);
    stack(&mut now.pull_requests[0]).dependencies = vec![number(9)];
    summary(&mut now.pull_requests[0]).state = PrState::Closed;
    now.pull_requests.push(pull_request(9));
    let mut both = pair(FollowUntil::RequiredChecks);
    start_told(&mut both, &mut Told::default(), &now, 1);
    assert_eq!(ended(&both), None);
    assert_eq!(follow_on(&mut single, &mut Told::default(), &now, 2), [FollowNews::Closed { pull_request: number(7) }]);
    assert_eq!(ended(&single), Some(FollowEnd::Closed));
    assert_eq!(snapshot(&single).pull_requests.len(), 1);

    checks(&mut now.pull_requests[1])[0].state = CheckState::Passed;
    let mut at_start = pair(FollowUntil::RequiredChecks);
    start_told(&mut at_start, &mut Told::default(), &now, 2);
    let later = follow_on(&mut both, &mut Told::default(), &now, 2);
    assert_eq!(ended(&at_start), Some(FollowEnd::PartiallyCompleted));
    assert_eq!(at_start, both);
    assert!(already(&at_start).is_empty());
    assert_eq!(
        later,
        [FollowNews::FinishedWithClosures {
            until: FollowUntil::RequiredChecks,
            satisfied: vec![number(9)],
            closed: vec![number(7)],
            merged: vec![]
        }]
    );
}

#[test]
fn a_merge_counts_toward_a_check_goal_without_claiming_checks_passed() {
    use protocol::worker::reads::follow_event;
    use serde_json::json;

    for until in [FollowUntil::RequiredChecks, FollowUntil::AllChecks] {
        let mut follow = pair(until);
        let mut now = snapshot(&follow);
        summary(&mut now.pull_requests[0]).state = PrState::Merged;
        checks(&mut now.pull_requests[0])[0].state = CheckState::Failed;
        checks(&mut now.pull_requests[1])[0].state = CheckState::Passed;
        let mut with_closure = follow.clone();

        let news = follow_on(&mut follow, &mut Told::default(), &now, 2);
        summary(&mut now.pull_requests[1]).state = PrState::Closed;
        let closed = follow_on(&mut with_closure, &mut Told::default(), &now, 2);

        assert_eq!(news.len(), 1);
        assert_eq!(
            follow_event(&news[0]),
            json!({"happened":"reached","until":until,"pull_requests":[7,9],"merged":[7]})
        );
        assert!(news[0].said().ends_with("passed on #9 and #7 merged"));
        assert_eq!(closed.len(), 1);
        assert_eq!(
            follow_event(&closed[0]),
            json!({"happened":"finished_with_closures","until":until,"satisfied":[7],"closed":[9],"merged":[7]})
        );
        assert_eq!(closed[0].said(), "#7 merged. #9 closed without merging");
    }
}
