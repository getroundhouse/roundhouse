use protocol::fixtures::{pull_requests_of, pull_requests_of_mut};
use protocol::model::{
    Follow, FollowEnd, FollowEnded, FollowOf, FollowUntil, PullRequestSelection, PullRequestWatch, ToldBy,
};
use protocol::worker::WorkerAsk;
use serde_json::json;

use crate::keeps_its_form;

#[test]
fn explicit_wait_instructions_refuse_invalid_conditions_and_selections() {
    for input in [json!([]), json!([0]), json!([1, 1]), json!([-1]), json!([2_147_483_648_u64])] {
        assert!(serde_json::from_value::<PullRequestSelection>(input).is_err());
    }
    let input = json!({"method":"start_pull_request_wait","pull_requests":[7],"until":"future_condition"});
    // Unknown instructions are rejected by the envelope, never reinterpreted as a legacy wait.
    assert!(serde_json::from_value::<WorkerAsk>(input).is_err());
}

#[test]
fn a_follows_pull_requests_go_out_as_watching_and_are_kept_in_their_facets() {
    let mut wait = protocol::fixtures::pull_request_wait("a");
    pull_requests_of_mut(&mut wait).watch.as_mut().unwrap().snapshot.pull_requests =
        vec![super::every_facet::every_facet()];

    let written = serde_json::to_value(&wait).unwrap();
    assert!(written.get("watching").is_some() && written.get("watch").is_none(), "sent as `watching`");
    let line = serde_json::to_string(&wait).unwrap();
    assert_eq!(serde_json::from_str::<Follow>(&line).unwrap(), wait, "read back whole, beside the follow's own fields");

    // As it's written, and as the store keeps it, in the `watch` column of `follows`.
    let every_facet = super::every_facet::EVERY_FACET;
    let kept = format!(
        r#"{{"requested":[7],"snapshot":{{"repository":{{"url":"https://github.com/example/project","name_with_owner":"example/project"}},"observed_at_ms":1,"pull_requests":[{every_facet}]}},"baseline":[],"deadline_at_ms":null,"read_error":null,"last_attempt_at_ms":1,"affected":[]}}"#
    );
    let watch = pull_requests_of(&wait).watch.as_deref().unwrap();
    assert_eq!(serde_json::to_string(watch).unwrap(), kept);
    assert_eq!(serde_json::from_str::<PullRequestWatch>(&kept).unwrap(), *watch);
}

/// A worker's wait asks carry a follow, so one of pull requests is written as a wait was, to the byte, with its kind
/// after the follow's own fields, with what it started from and how it ended, and with neither. One of a kind this
/// build doesn't know reads as one, and one with no kind, as a hub from before kinds sends, follows pull requests.
#[test]
fn a_follow_of_pull_requests_keeps_the_form_a_wait_had_with_its_kind() {
    let mut ended = protocol::fixtures::pull_request_wait("a");
    if let Some(watch) = pull_requests_of_mut(&mut ended).watch.as_mut() {
        **watch = watch.recorded();
    }
    ended.ended = Some(FollowEnded { at_ms: 9, how: FollowEnd::ChecksPassed });
    let mut open = Follow { call: None, ended: None, ..ended.clone() };
    pull_requests_of_mut(&mut open).watch = None;

    keeps_its_form(
        &ended,
        concat!(
            r#"{"id":"a","session_id":"s","workspace_id":"w","call":"a","started_at_ms":1,"#,
            r#""ended":{"at_ms":9,"how":"checks_passed"},"kind":"pull_requests","number":7,"#,
            r#""until":"required_checks","watching":{"requested":[7],"#,
            r#""snapshot":{"repository":{"url":"https://github.com/example/project","#,
            r#""name_with_owner":"example/project"},"observed_at_ms":1,"pull_requests":[]},"baseline":[],"#,
            r#""deadline_at_ms":null,"read_error":null,"last_attempt_at_ms":1,"affected":[]}}"#,
        ),
    );
    keeps_its_form(
        &open,
        concat!(
            r#"{"id":"a","session_id":"s","workspace_id":"w","started_at_ms":1,"kind":"pull_requests","number":7,"#,
            r#""until":"required_checks"}"#,
        ),
    );
    let newer = r#"{"id":"a","session_id":"s","workspace_id":"w","started_at_ms":1,"told_by":"queue","kind":"a_schedule","at_ms":5}"#;
    let unknown = Follow { call: None, told_by: ToldBy::Queue, of: FollowOf::Unknown, ..open.clone() };
    assert_eq!(serde_json::from_str::<Follow>(newer).unwrap(), unknown);
    let before =
        r#"{"id":"a","session_id":"s","workspace_id":"w","number":7,"until":"required_checks","started_at_ms":1}"#;
    assert_eq!(serde_json::from_str::<Follow>(before).unwrap(), open, "one with no kind");
}

/// As `start_workspace`'s answer carries it, with the started workspace beside the follow's own fields, and with how it
/// ended.
#[test]
fn a_follow_of_a_start_keeps_its_form() {
    let open = Follow { call: Some("toolu_01AbC".into()), ..protocol::fixtures::start_follow("f-1", "w-lisbon") };
    let ended = Follow { ended: Some(FollowEnded { at_ms: 9, how: FollowEnd::PromptTaken }), ..open.clone() };

    keeps_its_form(
        &open,
        concat!(
            r#"{"id":"f-1","session_id":"s","workspace_id":"w","call":"toolu_01AbC","started_at_ms":1,"#,
            r#""told_by":"queue","kind":"start","workspace":"w-lisbon"}"#,
        ),
    );
    keeps_its_form(
        &ended,
        concat!(
            r#"{"id":"f-1","session_id":"s","workspace_id":"w","call":"toolu_01AbC","started_at_ms":1,"#,
            r#""ended":{"at_ms":9,"how":"prompt_taken"},"told_by":"queue","kind":"start","workspace":"w-lisbon"}"#,
        ),
    );
}

/// As a wait's were, which are also how the store keeps them, in the `until` and `ended` columns of `follows`. A
/// start's ends are kept the same way.
#[test]
fn a_follows_conditions_and_endings_keep_the_names_a_waits_had() {
    let untils = [
        (FollowUntil::Done, "done"),
        (FollowUntil::Checks, "checks"),
        (FollowUntil::RequiredChecks, "required_checks"),
        (FollowUntil::AllChecks, "all_checks"),
        (FollowUntil::Merged, "merged"),
    ];
    let endings = [
        (FollowEnd::Merged, "merged"),
        (FollowEnd::Closed, "closed"),
        (FollowEnd::Conflicts, "conflicts"),
        (FollowEnd::ChecksFailed, "checks_failed"),
        (FollowEnd::ChangesRequested, "changes_requested"),
        (FollowEnd::LeftQueue, "left_queue"),
        (FollowEnd::Draft, "draft"),
        (FollowEnd::ChecksPassed, "checks_passed"),
        (FollowEnd::NoPullRequest, "no_pull_request"),
        (FollowEnd::StackChanged, "stack_changed"),
        (FollowEnd::NeedsRebase, "needs_rebase"),
        (FollowEnd::TimedOut, "timed_out"),
        (FollowEnd::Unavailable, "unavailable"),
        (FollowEnd::Cancelled, "cancelled"),
        (FollowEnd::CalledOffByPerson, "called_off_by_person"),
        (FollowEnd::Replaced, "replaced"),
        (FollowEnd::PromptTaken, "prompt_taken"),
        (FollowEnd::PromptNotTaken, "prompt_not_taken"),
        (FollowEnd::NotMade, "not_made"),
    ];

    for (until, name) in untils {
        keeps_its_form(&until, &format!("\"{name}\""));
    }
    for (how, name) in endings {
        keeps_its_form(&how, &format!("\"{name}\""));
    }
}

/// One told through the queue says so, and one told by its task leaves it out, as every wait from before did, as above.
/// The names are also how the store keeps them, in the `told_by` column of `follows`, and a newer hub's still reads.
#[test]
fn how_a_follow_is_told_keeps_its_form() {
    let mut told = Follow { call: None, told_by: ToldBy::Queue, ..protocol::fixtures::pull_request_wait("a") };
    pull_requests_of_mut(&mut told).watch = None;

    keeps_its_form(
        &told,
        concat!(
            r#"{"id":"a","session_id":"s","workspace_id":"w","started_at_ms":1,"told_by":"queue","#,
            r#""kind":"pull_requests","number":7,"until":"required_checks"}"#,
        ),
    );
    for (told_by, name) in [(ToldBy::Task, "task"), (ToldBy::Queue, "queue")] {
        keeps_its_form(&told_by, &format!("\"{name}\""));
    }
    let newer = r#"{"id":"a","session_id":"s","workspace_id":"w","number":7,"until":"done","started_at_ms":1,"told_by":"a_monitor"}"#;
    assert_eq!(serde_json::from_str::<Follow>(newer).unwrap().told_by, ToldBy::Unknown);
}
