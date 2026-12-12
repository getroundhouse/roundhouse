use protocol::model::{Follow, FollowEnd, FollowEnded, FollowUntil, PullRequestSelection, PullRequestWatch, ToldBy};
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
    wait.watch.as_mut().unwrap().snapshot.pull_requests = vec![super::every_facet::every_facet()];

    let written = serde_json::to_value(&wait).unwrap();
    assert!(written.get("watching").is_some() && written.get("watch").is_none(), "sent as `watching`");

    // As it's written, and as the store keeps it, in the `watch` column of `follows`.
    let every_facet = super::every_facet::EVERY_FACET;
    let kept = format!(
        r#"{{"requested":[7],"snapshot":{{"repository":{{"url":"https://github.com/example/project","name_with_owner":"example/project"}},"observed_at_ms":1,"pull_requests":[{every_facet}]}},"baseline":[],"deadline_at_ms":null,"read_error":null,"last_attempt_at_ms":1,"affected":[]}}"#
    );
    assert_eq!(serde_json::to_string(wait.watch.as_deref().unwrap()).unwrap(), kept);
    assert_eq!(serde_json::from_str::<PullRequestWatch>(&kept).unwrap(), **wait.watch.as_ref().unwrap());
}

/// A worker's wait asks carry a follow, so it's written as a wait was, to the byte, with what it started from and how
/// it ended, and with neither.
#[test]
fn a_follow_keeps_the_form_a_wait_had() {
    let mut ended = protocol::fixtures::pull_request_wait("a");
    if let Some(watch) = ended.watch.as_mut() {
        **watch = watch.recorded();
    }
    ended.ended = Some(FollowEnded { at_ms: 9, how: FollowEnd::ChecksPassed });
    let open = Follow { call: None, ended: None, watch: None, ..ended.clone() };

    keeps_its_form(
        &ended,
        concat!(
            r#"{"id":"a","session_id":"s","workspace_id":"w","number":7,"call":"a","until":"required_checks","#,
            r#""started_at_ms":1,"ended":{"at_ms":9,"how":"checks_passed"},"watching":{"requested":[7],"#,
            r#""snapshot":{"repository":{"url":"https://github.com/example/project","#,
            r#""name_with_owner":"example/project"},"observed_at_ms":1,"pull_requests":[]},"baseline":[],"#,
            r#""deadline_at_ms":null,"read_error":null,"last_attempt_at_ms":1,"affected":[]}}"#,
        ),
    );
    keeps_its_form(
        &open,
        r#"{"id":"a","session_id":"s","workspace_id":"w","number":7,"until":"required_checks","started_at_ms":1}"#,
    );
}

/// As a wait's were, which are also how the store keeps them, in the `until` and `ended` columns of `follows`.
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
    let told = Follow { call: None, watch: None, told_by: ToldBy::Queue, ..protocol::fixtures::pull_request_wait("a") };

    keeps_its_form(
        &told,
        concat!(
            r#"{"id":"a","session_id":"s","workspace_id":"w","number":7,"until":"required_checks","started_at_ms":1,"#,
            r#""told_by":"queue"}"#,
        ),
    );
    for (told_by, name) in [(ToldBy::Task, "task"), (ToldBy::Queue, "queue")] {
        keeps_its_form(&told_by, &format!("\"{name}\""));
    }
    let newer = r#"{"id":"a","session_id":"s","workspace_id":"w","number":7,"until":"done","started_at_ms":1,"told_by":"a_monitor"}"#;
    assert_eq!(serde_json::from_str::<Follow>(newer).unwrap().told_by, ToldBy::Unknown);
}
