use protocol::model::{Local, PrState, Review, Summary};
use serde_json::json;

use super::*;

/// Ready to merge, with four checks passed.
pub(in crate::hub::tools::mcp) fn open_pr() -> OwnPullRequest {
    let mut pull_request = protocol::fixtures::pull_request(605);
    let said = &mut pull_request.summary.said;
    said.about.url = "https://github.com/o/r/pull/605".into();
    said.about.title = "Wait on pull requests".into();
    said.review = Review::Approved;
    let own = OwnPullRequest { pull_request, local: Local::default() };
    checked(own, 4, 0, 0)
}

pub(in crate::hub::tools::mcp) fn checked(
    own: OwnPullRequest,
    passed: usize,
    failed: usize,
    pending: usize,
) -> OwnPullRequest {
    OwnPullRequest { pull_request: protocol::fixtures::checked(own.pull_request, passed, failed, pending), ..own }
}

pub(in crate::hub::tools::mcp) fn with(mut own: OwnPullRequest, change: impl FnOnce(&mut Summary)) -> OwnPullRequest {
    change(&mut own.pull_request.summary.said);
    own
}

#[test]
fn a_queued_pull_request_is_said_not_to_be_merged_yet() {
    for queue in [QueueState::AwaitingChecks, QueueState::Locked, QueueState::Mergeable, QueueState::Queued] {
        let read = describe(Some(&with(open_pr(), |said| said.queue = Some(queue))));

        assert_eq!(read["pull_request"]["state"], "open");
        assert_eq!(read["pull_request"]["queued"], true);
        assert!(read["standing"].as_str().unwrap().contains("isn't merged yet"));
    }
}

#[test]
fn the_checkout_and_github_standings_are_distinct() {
    let own = OwnPullRequest { local: Local { uncommitted: 0, ahead: 1, behind: 0 }, ..checked(open_pr(), 3, 1, 2) };
    let body = describe(Some(&own));

    let pr = &body["pull_request"];
    assert_eq!(pr["title"], "Wait on pull requests");
    assert_eq!(pr["number"], 605);
    assert_eq!(pr["review"], "approved");
    assert_eq!(pr["base_branch"], "main");
    assert_eq!(pr["merge_state"], "clean");
    assert_eq!(pr["checks"]["items"].as_array().unwrap().len(), 6);
    assert_eq!(body["worktree"], json!({"uncommitted":0,"ahead":1,"behind":0}));
    assert!(body["standing"].as_str().unwrap().contains("older commit"));
}

#[test]
fn unread_checks_are_distinct_from_no_checks() {
    let mut pr = open_pr();
    pr.pull_request.checks = None;

    let body = describe(Some(&pr));
    assert!(body["standing"].as_str().unwrap().contains("hasn't read its checks yet"));
    assert!(body["pull_request"].get("checks").is_none());
    let empty = describe(Some(&checked(pr, 0, 0, 0)));
    assert_eq!(empty["pull_request"]["checks"]["items"], json!([]));
}

#[test]
fn a_closed_or_merged_pull_request_has_no_local_comparison() {
    for (state, name) in [(PrState::Merged, "merged"), (PrState::Closed, "closed")] {
        let read = describe(Some(&with(open_pr(), |said| said.state = state)));
        assert_eq!(read["pull_request"]["state"], name);
        assert!(read.get("worktree").is_none());
    }
}

#[test]
fn a_branch_without_one_says_so() {
    assert_eq!(describe(None), json!({"pull_request":null}));
}

#[test]
fn checks_still_running_say_how_many_are_done() {
    let body = describe(Some(&checked(open_pr(), 2, 0, 3)));

    assert_eq!(body["standing"], "Its checks are still running: 2 of 5 are done.");
}
