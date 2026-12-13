use std::time::Duration;

use protocol::fixtures::{pull_request_wait, pull_requests_of, pull_requests_of_mut};
use protocol::model::{CheckState, FollowEnded, FollowOf, PullRequestFollow};

use super::*;
use crate::hub::tools::mcp::pull_request::tests::{checked, open_pr, with};

const POLL: Duration = crate::Timers::DEFAULT.wait_poll;

pub(in crate::hub::tools::mcp) fn waiting() -> Follow {
    Follow {
        id: "w1".into(),
        session_id: "s".into(),
        workspace_id: "v".into(),
        call: Some("toolu_1".into()),
        started_at_ms: 1_000,
        ended: None,
        told_by: protocol::model::ToldBy::Task,
        of: FollowOf::PullRequests(PullRequestFollow { number: 605, until: FollowUntil::Done, watch: None }),
    }
}

pub(in crate::hub::tools::mcp) fn ended(how: FollowEnd) -> Follow {
    Follow { ended: Some(FollowEnded { at_ms: 61_000, how }), ..waiting() }
}

#[test]
fn a_wait_still_waiting_is_a_working_task_saying_where_the_pull_request_stands() {
    let running = checked(open_pr(), 1, 0, 3);

    let wait = waiting();
    let task = task(&wait, pull_requests_of(&wait), Some(&running), Duration::from_millis(1_250));

    assert_eq!(task["resultType"], "complete");
    assert_eq!((&task["taskId"], &task["status"]), (&json!("w1"), &json!("working")));
    assert_eq!(task["statusMessage"], "Waiting on pull request #605. Its checks are still running: 1 of 4 are done.");
    assert_eq!((&task["createdAt"], &task["lastUpdatedAt"]), (&json!("1970-01-01T00:00:01.000Z"), &task["createdAt"]));
    assert_eq!((&task["ttlMs"], &task["pollIntervalMs"]), (&Value::Null, &json!(1_250)), "the poll it was given");
    assert!(task.get("result").is_none(), "{task}");
}

#[test]
fn an_ended_wait_is_a_completed_task_whose_result_says_how_and_where_the_pull_request_stands() {
    let merged = with(open_pr(), |said| said.state = protocol::model::PrState::Merged);

    let wait = ended(FollowEnd::Merged);
    let task = task(&wait, pull_requests_of(&wait), Some(&merged), POLL);

    assert_eq!((&task["resultType"], &task["status"]), (&json!("complete"), &json!("completed")));
    assert_eq!(task["lastUpdatedAt"], "1970-01-01T00:01:01.000Z");
    let result = &task["result"];
    assert_eq!(result["isError"], false, "an ending the agent has to deal with is still the wait working");
    let record = &result["structuredContent"];
    assert_eq!(result["content"][0]["text"], record.to_string());
    assert_eq!(record["watched_number"], 605);
    assert_eq!(record["reason"], "merged");
    assert_eq!(record["pull_request"]["state"], "merged");
}

/// The agent hears what the task says in a new turn, so it says who called it off, and whether to wait again.
#[test]
fn a_wait_called_off_is_a_cancelled_task_with_no_result_that_says_who_called_it_off() {
    let said = |how| {
        let wait = ended(how);
        let task = task(&wait, pull_requests_of(&wait), Some(&open_pr()), POLL);
        assert_eq!(task["status"], "cancelled", "{how:?}");
        assert!(task.get("result").is_none(), "{task}");
        task["statusMessage"].as_str().unwrap().to_string()
    };

    assert_eq!(said(FollowEnd::Cancelled), "The wait was called off.");
    assert!(said(FollowEnd::CalledOffByPerson).contains("Don't start another unless they ask."));
    assert!(said(FollowEnd::Replaced).contains("replaced by the one started after it"));
}

#[test]
fn terminal_tasks_include_the_frozen_structured_result_and_human_stop_instruction() {
    let wait =
        Follow { ended: Some(FollowEnded { at_ms: 9, how: FollowEnd::CalledOffByPerson }), ..pull_request_wait("a") };

    let task = task(&wait, pull_requests_of(&wait), None, POLL);

    assert_eq!(task["status"], "cancelled");
    assert!(task["statusMessage"].as_str().unwrap().contains("Don't start another"));
    assert_eq!(task["result"]["structuredContent"]["outcome"], "cancelled");
    let record = &task["result"]["structuredContent"];
    assert_eq!(task["result"]["content"][0]["text"], record.to_string());
    assert_eq!(record["observed_at"], "1970-01-01T00:00:00.001Z");
    assert_eq!(record["reason"], "called_off_by_person");
    assert_eq!(record["instruction"], task["statusMessage"]);
    assert!(record.get("watch").is_none());
}

#[test]
fn required_check_success_does_not_claim_optional_checks_passed() {
    let mut wait =
        Follow { ended: Some(FollowEnded { at_ms: 9, how: FollowEnd::ChecksPassed }), ..pull_request_wait("a") };
    let row = &mut pull_requests_of_mut(&mut wait).watch.as_mut().unwrap().snapshot.pull_requests[0];
    let check = &mut row.checks.as_mut().unwrap().said.checks[0];
    (check.required, check.state) = (false, CheckState::Failed);

    let task = task(&wait, pull_requests_of(&wait), None, POLL);

    assert!(task["statusMessage"].as_str().unwrap().contains("required checks are satisfied"));
    let answer = &task["result"]["structuredContent"];
    assert_eq!(answer["until"], "required_checks");
    assert_eq!(answer["reason"], "checks_passed");
    assert_eq!(answer["pull_requests"][0]["checks"]["items"][0]["state"], "failed");
}
