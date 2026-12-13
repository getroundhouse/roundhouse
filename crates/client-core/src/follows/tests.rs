use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of};
use protocol::model::{
    CheckState, FollowNews, FollowUntil, PrState, PullRequest, PullRequestFollow, PullRequestNumber,
    QueueRemovalReason, QueueState, WaitRead,
};

use super::{NewsWords, stands, words};

fn number(n: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(n).unwrap()
}

fn following(until: FollowUntil) -> PullRequestFollow {
    PullRequestFollow { until, ..pull_requests_of(&pull_request_wait("f")).clone() }
}

fn read(pull_requests: Vec<PullRequest>) -> WaitRead {
    WaitRead { pull_requests, observed_at_ms: 1, read_error: None, last_attempt_at_ms: 1, affected: Vec::new() }
}

fn failing(n: u64, name: &str) -> PullRequest {
    let mut pr = pull_request(n);
    let check = &mut pr.checks.as_mut().unwrap().said.checks[0];
    (check.name, check.state) = (name.into(), CheckState::Failed);
    pr
}

#[test]
fn a_follows_line_names_the_checks_that_failed_while_they_stand_or_else_how_far_it_has_got() {
    let required = following(FollowUntil::RequiredChecks);
    let line = |pull_requests| stands(&required, Some(&read(pull_requests)));

    assert_eq!(line(vec![pull_request(7)]), "1 required check running");
    assert_eq!(line(vec![failing(7, "lint")]), "lint failed");
    assert_eq!(line(vec![failing(7, "lint"), pull_request(6)]), "#7: lint failed", "named by its number");
    let mut optional = failing(7, "spelling");
    optional.checks.as_mut().unwrap().said.checks[0].required = false;
    assert_eq!(line(vec![optional.clone()]), "0 required checks running", "one it doesn't go by");
    let every = following(FollowUntil::AllChecks);
    assert_eq!(stands(&every, Some(&read(vec![optional]))), "spelling failed", "until every check passes");
}

/// The merge queue owns one it's merging, and one that merged or closed has nothing to fix, so the hub tells of none
/// of their failures, and the line names none.
#[test]
fn a_follows_line_names_no_failure_the_hub_doesnt_tell() {
    let required = following(FollowUntil::RequiredChecks);
    let line = |pull_requests| stands(&required, Some(&read(pull_requests)));
    let mut queued = failing(7, "lint");
    queued.summary.said.queue = Some(QueueState::AwaitingChecks);
    let mut merged = failing(6, "lint");
    merged.summary.said.state = PrState::Merged;

    assert_eq!(line(vec![queued]), "0 required checks running", "not the queue's");
    assert_eq!(line(vec![failing(7, "test"), merged]), "#7: test failed", "not the one merged below it");
}

#[test]
fn a_follow_with_no_reading_says_what_it_follows_until() {
    let couldnt = WaitRead { read_error: Some("offline".into()), ..read(vec![pull_request(7)]) };

    assert_eq!(stands(&following(FollowUntil::RequiredChecks), None), "until required checks pass");
    assert_eq!(
        stands(&following(FollowUntil::Merged), Some(&read(Vec::new()))),
        "until merged",
        "emptied by an update"
    );
    assert_eq!(stands(&following(FollowUntil::Merged), Some(&couldnt)), "couldn't refresh GitHub");
}

#[test]
fn news_is_titled_by_what_happened_then_names_its_pull_requests_and_why() {
    let failed = FollowNews::ChecksFailed { pull_request: number(12), checks: vec!["lint".into(), "test".into()] };
    let passed = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![number(6), number(7)] };
    let closed = FollowNews::Closed { pull_request: number(7) };
    let stopped = FollowNews::StoppedByPerson { pull_requests: vec![number(12)], workspace: None };
    let timed_out = FollowNews::TimedOut { pull_requests: vec![number(12)] };

    let left = |reason| words(&FollowNews::LeftQueue { pull_request: number(7), reason }).unwrap();

    let failed = words(&failed).unwrap();
    assert_eq!(
        failed,
        NewsWords {
            title: "Checks failed",
            pull_requests: vec![number(12)],
            checks: Some("lint, test".into()),
            reason: None
        }
    );
    let lines = [
        failed,
        words(&passed).unwrap(),
        words(&closed).unwrap(),
        left(Some(QueueRemovalReason::FailedChecks)),
        left(Some(QueueRemovalReason::MergeConflict)),
        left(Some(QueueRemovalReason::Manual)),
        left(Some(QueueRemovalReason::StackInvalidated)),
        left(Some(QueueRemovalReason::Unknown)),
        left(None),
        words(&stopped).unwrap(),
        words(&timed_out).unwrap(),
    ]
    .map(|words| words.in_a_line());
    assert_eq!(
        lines,
        [
            "Checks failed #12: lint, test",
            "Checks passed #6, #7",
            "Closed #7",
            "Left the merge queue #7 ·\u{a0}Checks failed",
            "Left the merge queue #7 ·\u{a0}Merge conflict",
            "Left the merge queue #7 ·\u{a0}Manually removed",
            "Left the merge queue #7 ·\u{a0}Stack invalidated",
            "Left the merge queue #7 ·\u{a0}Reason unknown",
            "Left the merge queue #7",
            "Stopped following #12 \u{b7}\u{a0}by you",
            "Stopped following #12 \u{b7}\u{a0}time ran out"
        ],
        "an end that's something happening to a pull request is titled by that alone"
    );
    assert_eq!(words(&FollowNews::Unknown), None, "news a newer hub told");
}
