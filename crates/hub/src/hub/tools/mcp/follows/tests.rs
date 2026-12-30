use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of_mut};
use protocol::model::{
    FailedCheck, Follow, FollowEnd, FollowEnded, FollowNews, FollowUntil, PullRequestNumber, ToldBy,
};
use protocol::worker::FollowAnswer;
use serde_json::{Value, json};

use super::calls::{FOLLOW, definitions, follow_id};
use super::said::{started, stopped};

fn number(n: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(n).unwrap()
}

fn params(arguments: &Value) -> serde_json::Map<String, Value> {
    json!({ "arguments": arguments }).as_object().unwrap().clone()
}

/// #7, open, until its required checks pass.
fn following() -> Follow {
    Follow { told_by: ToldBy::Prompt, ..pull_request_wait("f1") }
}

#[test]
fn following_checks_the_schema_and_uses_the_post_key_when_the_cli_omits_its_call_id() {
    let key = "post".into();
    let arguments = |params: &serde_json::Map<String, Value>| super::calls::arguments(params, &key);
    for input in [
        json!({}),
        json!({"pull_requests":[],"until":"merged"}),
        json!({"pull_requests":[1,1],"until":"merged"}),
        json!({"pull_requests":[0],"until":"merged"}),
        json!({"pull_requests":[-1],"until":"merged"}),
        json!({"pull_requests":[1],"until":"checks"}),
        json!({"pull_requests":[1],"until":"merged","timeout_seconds":0}),
        json!({"pull_requests":[1],"until":"merged","timeout_seconds":null}),
        json!({"pull_requests":[1],"until":"merged","extra":true}),
    ] {
        assert!(arguments(&params(&input)).is_err(), "{input}");
    }
    let named = json!({"arguments":{"pull_requests":[9,2],"until":"required_checks"},
        "_meta":{"claudecode/toolUseId":"call"}});
    let parsed = arguments(named.as_object().unwrap()).unwrap();
    assert_eq!(parsed.pull_requests.numbers().iter().map(|n| n.get()).collect::<Vec<_>>(), [2, 9]);
    assert_eq!(parsed.timeout_seconds, None);
    assert_eq!((parsed.call.unwrap().as_str(), parsed.key.as_str()), ("call", "call"), "keyed by the agent's call");
    let unnamed = arguments(&params(&json!({"pull_requests":[7],"until":"merged"}))).unwrap();
    assert_eq!(unnamed.call, None, "as Codex's CLI asks");
    assert_eq!(unnamed.key, key);
}

#[test]
fn stopping_takes_only_the_follow_id() {
    assert_eq!(follow_id(&params(&json!({"follow_id":"f1"}))), Ok("f1".into()));
    for invalid in [
        json!({"follow":"roundhouse://follow/f1"}),
        json!({"follow_id":"roundhouse://follow/f1"}),
        json!({"follow_id":"  "}),
        json!({"follow_id":"f1","and":1}),
    ] {
        assert!(follow_id(&params(&invalid)).is_err(), "{invalid}");
    }
}

#[test]
fn starting_says_its_id_until_what_and_the_problems_it_wont_tell_with_where_they_stand() {
    let mut follow = following();
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    watch.snapshot.pull_requests.push(pull_request(6));
    let failure = |n, name: &str, early: bool| FollowNews::CheckFailure {
        pull_request: number(n),
        checks: vec![FailedCheck { name: name.into(), source: "ci".into(), required: Some(!early) }],
        check_revision: Some(format!("head-{n}").into()),
        until: FollowUntil::RequiredChecks,
        early,
    };
    let already =
        vec![failure(7, "lint", false), failure(6, "test", true), FollowNews::Conflicts { pull_request: number(7) }];

    let said = started(&FollowAnswer { follow, already, earlier: None });

    assert!(!said.is_error);
    let body = said.structured.unwrap();
    assert_eq!(body["follow_id"], "f1");
    assert_eq!(body["follow_ended"], false);
    assert_eq!(body["change"], "started");
    assert_eq!(body["requested"], json!([7]));
    assert_eq!(body["until"], "required_checks");
    assert_eq!(
        body["existing_problems"],
        json!([
            {"happened":"checks_failed","pull_request":7,"checks":[{"name":"lint","source":"ci","required":true}],
                "check_revision":"head-7","until":"required_checks"},
            {"happened":"early_check_failure","pull_request":6,"checks":[{"name":"test","source":"ci","required":false}],
                "check_revision":"head-6","until":"required_checks"},
            {"happened":"conflicts","pull_request":7}
        ])
    );
    assert_eq!(body["repository"], "example/project");
    assert_eq!(body["pull_requests"][0]["number"], 7);
    assert_eq!(body["pull_requests"][1]["number"], 6);
}

#[test]
fn following_again_says_the_chat_already_was_and_what_changed() {
    for (earlier, change) in [(FollowUntil::Merged, "updated"), (FollowUntil::RequiredChecks, "unchanged")] {
        let body = started(&FollowAnswer { follow: following(), already: Vec::new(), earlier: Some(earlier) })
            .structured
            .unwrap();
        assert_eq!(body["follow_id"], "f1");
        assert_eq!(body["previous_until"], json!(earlier));
        assert_eq!(body["change"], change);
        assert_eq!(body["until"], "required_checks");
    }
}

/// So the agent doesn't follow again after it pushes.
#[test]
fn following_is_described_as_going_on_across_pushes() {
    let tools = definitions();
    let follow = tools.iter().find(|tool| tool["name"] == FOLLOW).unwrap();

    let described = follow["description"].as_str().unwrap();

    assert!(described.starts_with("Follows pull requests across pushes until their checks pass or they merge"));
}

/// As when it was asked again after it stopped, or it stopped as it started.
#[test]
fn starting_one_that_has_stopped_says_how_and_promises_nothing() {
    let follow = Follow { ended: Some(FollowEnded { at_ms: 2, how: FollowEnd::ChecksPassed }), ..following() };

    let mut merged = follow.clone();
    pull_requests_of_mut(&mut merged).watch.as_mut().unwrap().snapshot.pull_requests[0].summary.said.state =
        protocol::model::PrState::Merged;

    let body = started(&FollowAnswer { follow, already: Vec::new(), earlier: None }).structured.unwrap();
    assert_eq!(body["follow_ended"], true);
    assert_eq!(body["end_reason"], "checks_passed");
    assert_eq!(body["change"], "ended");
    assert_eq!(body["until"], "required_checks");
    assert_eq!(body["pull_requests"][0]["number"], 7);

    let stop = stopped(&merged);
    let start = started(&FollowAnswer { follow: merged, already: Vec::new(), earlier: None });
    for receipt in [start, stop] {
        let body = receipt.structured.unwrap();
        assert_eq!(body["end_reason"], "reached");
        assert_eq!(body["merged"], json!([7]));
    }
}

#[test]
fn stopping_says_it_stopped_or_how_it_had_already() {
    let ended = |how| Follow { ended: Some(FollowEnded { at_ms: 2, how }), ..following() };
    let stop = |f| stopped(&f).structured.unwrap();

    let cancelled = stop(ended(FollowEnd::Cancelled));
    assert_eq!(cancelled["already_ended"], false);
    assert_eq!(cancelled["follow_id"], "f1");
    assert_eq!(cancelled["pull_requests"], json!([7]));
    for how in [FollowEnd::CalledOffByPerson, FollowEnd::TimedOut] {
        let receipt = stop(ended(how));
        assert_eq!(receipt["already_ended"], true);
        assert_eq!(receipt["end_reason"], json!(how));
        assert!(receipt.get("instruction").is_none());
    }
    assert!(stopped(&following()).is_error, "the hub left it going");
    let start = |how| Follow {
        ended: Some(FollowEnded { at_ms: 2, how }),
        ..protocol::fixtures::start_follow("f-1", "w-lisbon")
    };
    for how in [FollowEnd::Cancelled, FollowEnd::PromptTaken] {
        let receipt = stop(start(how));
        assert_eq!(receipt["workspace"], "roundhouse://workspace/w-lisbon");
        assert_eq!(receipt["follow_id"], "f-1");
        assert_eq!(receipt["already_ended"], how != FollowEnd::Cancelled);
        assert_eq!(receipt["end_reason"], json!(how));
    }
}

#[test]
fn a_follow_finished_at_start_lists_the_requested_prs_that_closed_in_both_receipts() {
    let mut follow = following();
    let of = pull_requests_of_mut(&mut follow);
    let watch = of.watch.as_mut().unwrap();
    watch.requested = vec![number(7), number(8)].try_into().unwrap();
    watch.snapshot.pull_requests[0].summary.said.state = protocol::model::PrState::Merged;
    let mut closed = pull_request(8);
    closed.summary.said.state = protocol::model::PrState::Closed;
    watch.snapshot.pull_requests.push(closed);
    watch.affected = vec![number(8)];
    follow.ended = Some(FollowEnded { at_ms: 2, how: FollowEnd::PartiallyCompleted });
    let stop = stopped(&follow);
    let start = started(&FollowAnswer { follow, already: Vec::new(), earlier: None });
    for receipt in [start, stop] {
        let body = receipt.structured.unwrap();
        assert_eq!(body["follow_ended"], true);
        assert_eq!(body["end_reason"], "partially_completed");
        assert_eq!(body["affected"], json!([8]));
        assert_eq!(body["merged"], json!([7]));
    }
}
