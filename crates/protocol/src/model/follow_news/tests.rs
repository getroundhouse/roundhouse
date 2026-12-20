use serde_json::json;

use super::*;
use crate::model::{Follow, FollowEnd, FollowUntil, LeftQueue, PullRequestNumber, SetupStatus};

fn seven() -> PullRequestNumber {
    PullRequestNumber::try_from(7).unwrap()
}

#[test]
fn the_agent_hears_why_the_pull_request_left_the_queue_or_that_the_reason_is_unknown() {
    let said = |reason: &str| {
        let reason = QueueRemovalReason::of(&LeftQueue { at_ms: 1, reason: reason.into() });
        FollowNews::LeftQueue { pull_request: seven(), reason: Some(reason) }.said()
    };

    assert_eq!(said("failed_checks"), "#7 left the merge queue because checks failed");
    assert_eq!(said("merge_conflict"), "#7 left the merge queue because of a merge conflict");
    assert_eq!(said("manual"), "#7 was manually removed from the merge queue");
    assert_eq!(said("stack_invalidated"), "#7 left the merge queue because its stack was invalidated");
    assert_eq!(said("another_reason"), "#7 left the merge queue for an unknown reason");
    assert_eq!(said(""), "#7 left the merge queue for an unknown reason");
    let old = FollowNews::LeftQueue { pull_request: seven(), reason: None };
    assert_eq!(old.said(), "#7 left the merge queue without merging");
}

#[test]
fn a_problem_goes_on_an_end_doesnt_and_news_from_a_newer_hub_says_neither() {
    let failed = FollowNews::ChecksFailed { pull_request: seven(), checks: vec!["test".into()] };
    let newer: FollowNews = serde_json::from_value(json!({"happened": "reverted", "pull_request": 7})).unwrap();

    assert_eq!(failed.ends_it(), Some(false));
    assert_eq!(FollowNews::Unavailable { pull_request: None }.ends_it(), Some(false));
    let reached = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![seven()] };
    assert_eq!(reached.ends_it(), Some(true));
    let stopped = FollowNews::StoppedByPerson { pull_requests: vec![seven()], workspace: None };
    assert_eq!(stopped.ends_it(), Some(true));
    let taken = FollowNews::PromptTaken {
        chat_follow_id: None,
        workspace: "w".into(),
        session: "s".into(),
        setup: SetupStatus::Succeeded,
    };
    assert_eq!(taken.ends_it(), Some(true), "a start's news each ends it");
    assert_eq!((newer.clone(), newer.ends_it()), (FollowNews::Unknown, None));
}

#[test]
fn an_end_tells_what_it_was_about_and_one_its_agent_asked_for_tells_nothing() {
    let six = PullRequestNumber::try_from(6).unwrap();
    let ended = |how, affected: Vec<PullRequestNumber>| {
        let mut follow = crate::fixtures::pull_request_wait("f");
        follow.ended = Some(super::super::FollowEnded { at_ms: 2, how });
        crate::fixtures::pull_requests_of_mut(&mut follow).watch.as_mut().unwrap().affected = affected;
        FollowNews::of_end(&follow)
    };

    assert_eq!(ended(FollowEnd::Closed, vec![six]), Some(FollowNews::Closed { pull_request: six }));
    assert_eq!(ended(FollowEnd::NoPullRequest, Vec::new()), Some(FollowNews::Gone { pull_request: seven() }));
    let reached = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![seven()] };
    assert_eq!(ended(FollowEnd::ChecksPassed, Vec::new()), Some(reached));
    let stopped = ended(FollowEnd::CalledOffByPerson, Vec::new()).unwrap();
    assert_eq!(stopped.said(), "The person stopped following #7");
    assert_eq!(ended(FollowEnd::Cancelled, Vec::new()), None);
    assert_eq!(FollowNews::of_end(&crate::fixtures::pull_request_wait("f")), None, "while it's open");
}

/// Its other ends say more than the follow keeps, so they're told where they happen.
#[test]
fn a_starts_end_tells_only_the_persons_stop_of_itself() {
    let ended = |how| {
        let follow = crate::fixtures::start_follow("f", "w-lisbon");
        FollowNews::of_end(&Follow { ended: Some(super::super::FollowEnded { at_ms: 2, how }), ..follow })
    };

    let stopped = FollowNews::StoppedByPerson { pull_requests: Vec::new(), workspace: Some("w-lisbon".into()) };
    assert_eq!(ended(FollowEnd::CalledOffByPerson), Some(stopped));
    assert_eq!(ended(FollowEnd::PromptTaken), None);
    assert_eq!(ended(FollowEnd::Cancelled), None);
}
