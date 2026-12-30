use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of};
use protocol::model::{
    CheckState, FailedCheck, FollowNews, FollowUntil, PrState, PullRequest, PullRequestFollow, PullRequestNumber,
    QueueRemovalReason, QueueState, WaitRead,
};

use super::{Detail, NewsWords, Subject, stands, words};
use crate::records::{HubRecords, Snapshot};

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
    let passed = FollowNews::Reached {
        until: FollowUntil::RequiredChecks,
        pull_requests: vec![number(6), number(7)],
        merged: vec![],
    };
    let closed = FollowNews::Closed { pull_request: number(7) };
    let stopped = FollowNews::StoppedByPerson { pull_requests: vec![number(12)], workspace: None };
    let timed_out = FollowNews::TimedOut { pull_requests: vec![number(12)] };

    let left = |reason| words(&FollowNews::LeftQueue { pull_request: number(7), reason }).unwrap();

    let failed = words(&failed).unwrap();
    assert_eq!(
        failed,
        NewsWords {
            title: "Checks failed",
            subject: Subject::PullRequests(vec![number(12)]),
            detail: Some(Detail::Summary("lint, test".into())),
        }
    );
    let warning = FollowNews::CheckFailure {
        pull_request: number(12),
        checks: vec![FailedCheck { name: "lint".into(), source: "ci".into(), required: Some(false) }],
        check_revision: Some("head".into()),
        until: FollowUntil::RequiredChecks,
        early: true,
    };
    let lines = [
        words(&warning).unwrap(),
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
    .map(|words| words.in_a_line(&Snapshot::default()));
    assert_eq!(
        lines,
        [
            "Early warning #12: lint (not directly required) failed while required checks were pending",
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

#[test]
fn a_starts_news_names_the_chat_when_it_has_one_and_keeps_setup_separate_from_delivery() {
    use protocol::model::{PromptDrop, SetupStatus, Title};

    let mut held = HubRecords::default();
    let mut workspace = protocol::fixtures::workspace_row("w");
    workspace.name = "lisbon".into();
    let mut chat = protocol::fixtures::chat_reference("s");
    chat.title = Some(Title::typed("Fix JSON parsing").unwrap());
    let (w, s) = (workspace.id.clone(), chat.id.clone());
    held.apply_workspaces(protocol::client::chat_lists::WorkspaceIndex { workspaces: vec![workspace.into()] }.into());
    let reference = protocol::client::chat_references::Reference::Found(chat);
    held.apply_chip_references([(s.clone(), reference.into())].into());
    let records = held.snapshot();
    let says = |news| words(&news).unwrap().in_a_line(&records);
    let sent = |setup| FollowNews::PromptTaken { chat_follow_id: None, workspace: w.clone(), chat: s.clone(), setup };
    let missed = |chat, why| FollowNews::PromptDropped { chat_follow_id: None, workspace: w.clone(), chat, why };
    let setup = SetupStatus::Failed { code: Some(1) };
    assert_eq!(says(sent(SetupStatus::Succeeded)), "Prompt sent Fix JSON parsing");
    assert_eq!(says(sent(setup)), "Prompt sent Fix JSON parsing ·\u{a0}setup failed (exit 1)");
    assert_eq!(says(sent(SetupStatus::Failed { code: None })), "Prompt sent Fix JSON parsing ·\u{a0}setup stopped");
    assert_eq!(says(missed(None, PromptDrop::Archived)), "Prompt not sent lisbon ·\u{a0}workspace archived");
    for (why, reason) in [
        (PromptDrop::Archived, "workspace archived"),
        (PromptDrop::ChatClosed, "chat closed"),
        (PromptDrop::Removed, "removed from queue"),
        (PromptDrop::NotTaken, "agent couldn’t accept it"),
    ] {
        assert_eq!(says(missed(Some(s.clone()), why)), format!("Prompt not sent Fix JSON parsing ·\u{a0}{reason}"));
    }
    assert_eq!(says(missed(None, PromptDrop::Unknown)), "Prompt not sent lisbon");
    let unconfirmed = says(missed(Some(s.clone()), PromptDrop::Unconfirmed));
    assert_eq!(unconfirmed, "Couldn’t confirm delivery Fix JSON parsing");
    assert_eq!(says(missed(Some(s.clone()), PromptDrop::Unknown)), "Prompt not sent Fix JSON parsing");
    let refused = FollowNews::SettingsRefused {
        chat_follow_id: None,
        workspace: w.clone(),
        chat: s.clone(),
        why: "No such model".into(),
    };
    assert_eq!(says(refused), "Prompt not sent Fix JSON parsing: No such model");
    let failed =
        FollowNews::ChatNotStarted {
            chat_follow_id: None, workspace: w.clone(), why: "Couldn’t save the chat".into()
        };
    assert_eq!(says(failed), "Chat not started lisbon: Couldn’t save the chat");
    let stopped = FollowNews::StoppedByPerson { workspace: Some(w), pull_requests: vec![] };
    assert_eq!(says(stopped), "Stopped following lisbon ·\u{a0}by you");
}

#[test]
fn failed_creation_keeps_the_last_name() {
    let missing = FollowNews::NotMade { workspace: "w".into(), name: "lisbon".into(), why: "Branch missing".into() };
    let restart = FollowNews::CutOff { workspace: "w".into(), name: "lisbon".into() };
    let records = Snapshot::default();
    assert_eq!(words(&missing).unwrap().in_a_line(&records), "Couldn’t create lisbon: Branch missing");
    assert_eq!(words(&restart).unwrap().in_a_line(&records), "Couldn’t create lisbon ·\u{a0}hub restarted");
}

#[test]
fn the_preview_takes_the_first_failure_the_line_names_and_ignores_a_stale_read() {
    let follow = following(FollowUntil::RequiredChecks);
    let mut reading = read(vec![pull_request(4), failing(5, "test"), failing(6, "lint")]);
    assert_eq!(super::preview(&follow, Some(&reading)), Some((number(5), Some("test failed".into()))));
    assert_eq!(stands(&follow, Some(&reading)), format!("#5: test failed {}#6: lint failed", super::APART));
    reading.read_error = Some("offline".into());
    assert_eq!(super::preview(&follow, Some(&reading)), Some((number(7), None)));
}

#[test]
fn the_line_and_preview_skip_a_closed_pr_when_another_is_still_waiting() {
    let mut follow = following(FollowUntil::Merged);
    let requested = vec![number(7), number(8)];
    follow.watch.as_mut().unwrap().requested = requested.try_into().unwrap();
    let mut reading = read(vec![pull_request(7), pull_request(8)]);
    reading.pull_requests[0].summary.said.state = PrState::Closed;
    assert_eq!(stands(&follow, Some(&reading)), "#8: 1 check running");
    assert_eq!(super::preview(&follow, Some(&reading)), Some((number(8), None)));
    follow.until = FollowUntil::RequiredChecks;
    assert_eq!(stands(&follow, Some(&reading)), "1 required check running");
    reading.pull_requests[0].summary.said.state = PrState::Open;
    reading.pull_requests[0].checks.as_mut().unwrap().said.checks[0].state = CheckState::Passed;
    assert_eq!(super::preview(&follow, Some(&reading)), Some((number(8), None)));
    let mixed = FollowNews::FinishedWithClosures {
        until: FollowUntil::Merged,
        satisfied: vec![number(8)],
        closed: vec![number(7)],
        merged: vec![],
    };
    assert_eq!(words(&mixed).unwrap().in_a_line(&Snapshot::default()), format!("Merged #8 {}Closed #7", super::APART));
}

#[test]
fn a_check_follow_distinguishes_merges_from_passing_checks_and_closures() {
    let line = |news| words(&news).unwrap().in_a_line(&Snapshot::default());
    let until = FollowUntil::AllChecks;
    let merged = vec![number(7)];
    let only = FollowNews::Reached { until, pull_requests: merged.clone(), merged: merged.clone() };
    let mixed = FollowNews::FinishedWithClosures {
        until,
        satisfied: vec![number(7), number(8)],
        merged,
        closed: vec![number(9)],
    };

    assert_eq!(line(only), "Merged #7");
    assert_eq!(line(mixed), format!("Checks passed #8 {0}Merged #7 {0}Closed #9", super::APART));
}
