use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of_mut};
use protocol::model::{Follow, FollowEnd, FollowEnded, FollowNews, FollowUntil, PullRequestNumber, ToldBy};
use protocol::worker::FollowAnswer;
use serde_json::{Value, json};

use super::calls::{FOLLOW, arguments, definitions, linked};
use super::said::{started, stopped};

fn number(n: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(n).unwrap()
}

fn params(arguments: &Value) -> serde_json::Map<String, Value> {
    json!({ "arguments": arguments }).as_object().unwrap().clone()
}

/// #7, open, until its required checks pass.
fn following() -> Follow {
    Follow { told_by: ToldBy::Queue, ..pull_request_wait("f1") }
}

#[test]
fn what_following_takes_is_refused_before_the_hub_is_asked_unless_its_schema_allows_it() {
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
    let unnamed = || arguments(&params(&json!({"pull_requests":[7],"until":"merged"}))).unwrap();
    let (first, second) = (unnamed(), unnamed());
    assert_eq!(first.call, None, "as Codex's CLI asks");
    assert_ne!(first.key, second.key, "each call is its own ask");
}

#[test]
fn stopping_takes_only_a_follows_link_and_says_which_kind_it_takes() {
    let link = |written: &str| linked(&params(&json!({ "follow": written })));

    assert_eq!(link("roundhouse://follow/f1"), Ok("f1".into()));
    assert_eq!(link(" ROUNDHOUSE://follow/f1 "), Ok("f1".into()), "as a URL's scheme is read");
    for wrong in ["f1", "roundhouse://chat/c1", "roundhouse://follow/", "https://github.com/o/r/pull/7"] {
        let refused = link(wrong).unwrap_err();
        assert!(refused.contains("It takes a follow's link, roundhouse://follow/ and its ID"), "{wrong}: {refused}");
    }
    assert!(link("roundhouse://chat/c1").unwrap_err().contains("it's a link to a chat."));
    assert!(linked(&params(&json!({ "follow": "roundhouse://follow/f1", "and": 1 }))).is_err());
}

#[test]
fn starting_says_its_link_until_what_and_the_problems_it_wont_tell_with_where_they_stand() {
    let mut follow = following();
    let watch = pull_requests_of_mut(&mut follow).watch.as_mut().unwrap();
    watch.snapshot.pull_requests.push(pull_request(6));
    let already = vec![
        FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["lint".into()] },
        FollowNews::Conflicts { pull_request: number(7) },
    ];

    let said = started(&FollowAnswer { follow, already, earlier: None });

    assert!(!said.is_error);
    let text = said.text;
    assert!(
        text.starts_with(
            "Now following #7 and #6 below in its stack until their required checks pass: roundhouse://follow/f1. \
             Until it ends, it covers whatever you push to #7 and #6 below in its stack, so you don't need another \
             follow of them. To end it early, give stop_following its link.\n\n\
             Problems they have, which Roundhouse tells you of only if they clear and come back:\n\
             #7's checks failed: lint\n\
             #7 conflicts with its base\n\n\
             Where #7 and #6 below in its stack stood just now:\nexample/project — read at"
        ),
        "{text}"
    );
}

/// As when the chat was already following #7, until it merged or until the same as now.
#[test]
fn following_again_says_the_chat_already_was_and_what_changed() {
    let changed = "You were already following #7 until it merges: roundhouse://follow/f1. It now follows until its \
                   required checks pass.";
    let unchanged =
        "You were already following #7 until its required checks pass: roundhouse://follow/f1. Nothing changed.";

    for (earlier, opening) in [(FollowUntil::Merged, changed), (FollowUntil::RequiredChecks, unchanged)] {
        let text = started(&FollowAnswer { follow: following(), already: Vec::new(), earlier: Some(earlier) }).text;

        let said = format!(
            "{opening} Until it ends, it covers whatever you push to #7, so you don't need another follow of it. To \
             end it early, give stop_following its link.\n\nWhere #7 stood just now:\nexample/project — read at"
        );
        assert!(text.starts_with(&said), "{text}");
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

    let text = started(&FollowAnswer { follow, already: Vec::new(), earlier: None }).text;

    assert!(
        text.starts_with(
            "It has stopped following #7. The required checks passed on #7.\n\n\
             As Roundhouse read them:\n"
        ),
        "{text}"
    );
    assert!(!text.contains("roundhouse://follow/"), "there's nothing to stop: {text}");
}

#[test]
fn stopping_says_it_stopped_or_how_it_had_already() {
    let ended = |how| Follow { ended: Some(FollowEnded { at_ms: 2, how }), ..following() };

    assert_eq!(stopped(&ended(FollowEnd::Cancelled)).text, "Stopped following #7: roundhouse://follow/f1.");
    assert_eq!(
        stopped(&ended(FollowEnd::TimedOut)).text,
        "roundhouse://follow/f1 had already stopped following #7. Time ran out following #7."
    );
    assert!(stopped(&following()).is_error, "the hub left it going");
    let start = |how| Follow {
        ended: Some(FollowEnded { at_ms: 2, how }),
        ..protocol::fixtures::start_follow("f-1", "w-lisbon")
    };
    assert_eq!(
        stopped(&start(FollowEnd::Cancelled)).text,
        "Stopped following the start of roundhouse://workspace/w-lisbon: roundhouse://follow/f-1."
    );
    assert_eq!(
        stopped(&start(FollowEnd::PromptTaken)).text,
        "roundhouse://follow/f-1 had already stopped following the start of roundhouse://workspace/w-lisbon."
    );
}
