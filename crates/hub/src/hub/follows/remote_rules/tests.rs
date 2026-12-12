use protocol::fixtures::{pull_request, pull_request_wait};
use protocol::model::{Checks, History, LeftQueue, ObservedCheck, Stack, Summary};

use super::*;

fn number(n: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(n).unwrap()
}
fn snapshot(follow: &Follow) -> PullRequestsSnapshot {
    follow.watch.as_ref().unwrap().snapshot.clone()
}
fn ended(follow: &Follow) -> Option<FollowEnd> {
    follow.ended.map(|e| e.how)
}
fn summary(pr: &mut PullRequest) -> &mut Summary {
    &mut pr.summary.said
}
fn history(pr: &mut PullRequest) -> &mut History {
    &mut pr.history.as_mut().unwrap().said
}
fn stack(pr: &mut PullRequest) -> &mut Stack {
    &mut pr.stack.as_mut().unwrap().said
}
fn checks_of(pr: &mut PullRequest) -> &mut Checks {
    &mut pr.checks.as_mut().unwrap().said
}
fn checks(pr: &mut PullRequest) -> &mut Vec<ObservedCheck> {
    &mut checks_of(pr).checks
}

#[test]
fn a_lower_conflict_ends_the_follow_while_the_tops_checks_are_running() {
    let mut follow = pull_request_wait("a");
    let watch = follow.watch.as_mut().unwrap();
    stack(&mut watch.snapshot.pull_requests[0]).dependencies = vec![number(3)];
    watch.snapshot.pull_requests.push(pull_request(3));
    let mut now = snapshot(&follow);
    summary(&mut now.pull_requests[1]).mergeable = Mergeability::Conflicting;

    observe(&mut follow, &now, 2);

    assert_eq!(ended(&follow), Some(FollowEnd::Conflicts));
    assert_eq!(follow.watch.unwrap().affected, [number(3)]);
}

#[test]
fn required_checks_ignore_optional_failures_but_all_checks_do_not() {
    let mut follow = pull_request_wait("a");
    let row = &mut follow.watch.as_mut().unwrap().snapshot.pull_requests[0];
    checks(row)[0].state = CheckState::Passed;
    let optional =
        ObservedCheck { name: "optional".into(), required: false, state: CheckState::Failed, ..checks(row)[0].clone() };
    checks(row).push(optional);
    let mut all = Follow { until: FollowUntil::AllChecks, ..follow.clone() };

    judge(&mut follow, 2);
    judge(&mut all, 2);

    assert_eq!(ended(&follow), Some(FollowEnd::ChecksPassed));
    assert_eq!(ended(&all), Some(FollowEnd::ChecksFailed));
}

#[test]
fn unknown_requirements_mergeability_and_missing_checks_never_pass() {
    for case in 0..5 {
        let mut follow = pull_request_wait("a");
        let row = &mut follow.watch.as_mut().unwrap().snapshot.pull_requests[0];
        checks(row)[0].state = CheckState::Passed;
        match case {
            0 => checks_of(row).requirements_known = false,
            1 => summary(row).mergeable = Mergeability::Unknown,
            2 => stack(row).linear = None,
            3 => checks(row)[0].state = CheckState::Pending,
            4 => checks(row)[0].state = CheckState::Unknown,
            _ => unreachable!(),
        }

        judge(&mut follow, 2);

        assert_eq!(ended(&follow), None, "case {case}");
    }
}

#[test]
fn a_push_replaces_the_observation_and_main_advancing_alone_does_not_end_it() {
    let mut follow = pull_request_wait("a");
    let mut now = snapshot(&follow);
    summary(&mut now.pull_requests[0]).head = "new-head".into();
    summary(&mut now.pull_requests[0]).base = "new-main".into();
    checks_of(&mut now.pull_requests[0]).revision = Some("new-head".into());

    observe(&mut follow, &now, 2);
    let mut older = snapshot(&follow);
    older.observed_at_ms -= 1;
    summary(&mut older.pull_requests[0]).head = "head-7".into();
    observe(&mut follow, &older, 3);

    assert_eq!(ended(&follow), None);
    assert_eq!(snapshot(&follow), now, "not one read before it, which finished after it");
}

#[test]
fn all_targets_must_satisfy_the_condition() {
    let mut follow = pull_request_wait("a");
    let watch = follow.watch.as_mut().unwrap();
    watch.requested = PullRequestSelection::try_from(vec![number(7), number(9)]).unwrap();
    watch.snapshot.pull_requests.push(pull_request(9));
    checks(&mut watch.snapshot.pull_requests[0])[0].state = CheckState::Passed;

    judge(&mut follow, 2);
    assert_eq!(ended(&follow), None);
    checks(&mut follow.watch.as_mut().unwrap().snapshot.pull_requests[1])[0].state = CheckState::Passed;
    judge(&mut follow, 3);

    assert_eq!(ended(&follow), Some(FollowEnd::ChecksPassed));
}

#[test]
fn merged_dependencies_can_disappear_but_new_or_reordered_ones_end_the_follow() {
    let mut follow = pull_request_wait("a");
    let watch = follow.watch.as_mut().unwrap();
    stack(&mut watch.snapshot.pull_requests[0]).dependencies = vec![number(3)];
    watch.snapshot.pull_requests.push(pull_request(3));
    let mut merged = snapshot(&follow);
    stack(&mut merged.pull_requests[0]).dependencies.clear();
    summary(&mut merged.pull_requests[1]).state = PrState::Merged;
    let mut after_merge = follow.clone();

    observe(&mut after_merge, &merged, 2);
    assert_eq!(ended(&after_merge), None);
    assert_eq!(snapshot(&after_merge).pull_requests.len(), 2);
    let mut inserted = snapshot(&follow);
    stack(&mut inserted.pull_requests[0]).dependencies.insert(0, number(2));
    inserted.pull_requests.push(pull_request(2));
    observe(&mut follow, &inserted, 2);

    assert_eq!(ended(&follow), Some(FollowEnd::StackChanged));
}

#[test]
fn a_follow_kept_without_the_pull_requests_it_saw_is_judged_by_the_next_read() {
    let mut follow = pull_request_wait("a");
    let watch = follow.watch.as_mut().unwrap();
    history(&mut watch.snapshot.pull_requests[0]).changes_requested_at_ms = Some(5);
    checks(&mut watch.snapshot.pull_requests[0])[0].state = CheckState::Passed;
    watch.baseline = baseline(&watch.snapshot);
    let now = snapshot(&follow);
    follow.watch.as_mut().unwrap().snapshot.pull_requests.clear();

    judge(&mut follow, 6);
    assert_eq!(ended(&follow), None, "not done for seeing none");
    observe(&mut follow, &now, 7);

    assert_eq!(ended(&follow), Some(FollowEnd::ChecksPassed));
    assert_eq!(snapshot(&follow).pull_requests.iter().map(|row| row.number).collect::<Vec<_>>(), [number(7)]);
}

#[test]
fn existing_reviews_are_baselined_but_new_requests_wake() {
    let mut follow = pull_request_wait("a");
    let watch = follow.watch.as_mut().unwrap();
    history(&mut watch.snapshot.pull_requests[0]).changes_requested_at_ms = Some(5);
    watch.baseline = baseline(&watch.snapshot);
    judge(&mut follow, 6);
    assert_eq!(ended(&follow), None);
    let mut now = snapshot(&follow);
    history(&mut now.pull_requests[0]).changes_requested_at_ms = Some(7);

    observe(&mut follow, &now, 8);

    assert_eq!(ended(&follow), Some(FollowEnd::ChangesRequested));
}

#[test]
fn queue_authority_precedes_transient_conflicts_but_ejection_wakes() {
    let mut follow = Follow { until: FollowUntil::Merged, ..pull_request_wait("a") };
    let row = &mut follow.watch.as_mut().unwrap().snapshot.pull_requests[0];
    summary(row).mergeable = Mergeability::Conflicting;
    stack(row).linear = Some(false);
    summary(row).queue = Some(QueueState::AwaitingChecks);
    judge(&mut follow, 2);
    assert_eq!(ended(&follow), None);
    let mut now = snapshot(&follow);
    summary(&mut now.pull_requests[0]).queue = None;
    history(&mut now.pull_requests[0]).left_queue = Some(LeftQueue { at_ms: 3, reason: "failed_checks".into() });

    observe(&mut follow, &now, 4);

    assert_eq!(ended(&follow), Some(FollowEnd::LeftQueue));
}

#[test]
fn drafts_allow_checks_follows_and_non_linear_stacks_need_attention() {
    let mut follow = pull_request_wait("a");
    summary(&mut follow.watch.as_mut().unwrap().snapshot.pull_requests[0]).is_draft = true;
    let mut merged = Follow { until: FollowUntil::Merged, ..follow.clone() };
    judge(&mut follow, 2);
    judge(&mut merged, 2);
    assert_eq!(ended(&follow), None);
    assert_eq!(ended(&merged), Some(FollowEnd::Draft));
    stack(&mut follow.watch.as_mut().unwrap().snapshot.pull_requests[0]).linear = Some(false);
    judge(&mut follow, 3);
    assert_eq!(ended(&follow), Some(FollowEnd::NeedsRebase));
}

#[test]
fn deadlines_end_without_a_read_and_terminal_observations_are_frozen() {
    let mut follow = pull_request_wait("a");
    follow.watch.as_mut().unwrap().deadline_at_ms = Some(4);
    expire(&mut follow, 3);
    assert_eq!(ended(&follow), None);
    expire(&mut follow, 4);
    let frozen = follow.clone();
    let mut now = snapshot(&follow);
    checks(&mut now.pull_requests[0])[0].state = CheckState::Passed;

    observe(&mut follow, &now, 5);

    assert_eq!(ended(&follow), Some(FollowEnd::TimedOut));
    assert_eq!(follow, frozen);
}

#[test]
fn a_partial_foreground_read_cannot_turn_a_lower_merge_into_a_stack_change() {
    let mut follow = pull_request_wait("a");
    let watch = follow.watch.as_mut().unwrap();
    stack(&mut watch.snapshot.pull_requests[0]).dependencies = vec![number(3)];
    watch.snapshot.pull_requests.push(pull_request(3));
    let before = follow.clone();
    let mut partial = snapshot(&follow);
    stack(&mut partial.pull_requests[0]).dependencies.clear();
    partial.pull_requests.pop();

    observe(&mut follow, &partial, 2);
    assert_eq!(follow, before);
    let mut merged = pull_request(3);
    merged.summary.said.state = PrState::Merged;
    partial.pull_requests.push(merged);
    observe(&mut follow, &partial, 3);

    assert_eq!(ended(&follow), None);
    assert_eq!(snapshot(&follow).pull_requests[1].said().state, PrState::Merged);
}
