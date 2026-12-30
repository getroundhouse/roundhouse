use github::PullRequestState;
use protocol::model::{FollowEnd, FollowUntil};
use protocol::worker::PullRequestWaitUntil;
use serde_json::json;

use super::following::{Following, asked, failure, news, number};

fn none() -> Vec<String> {
    Vec::new()
}

/// What it told is kept with it, so the read after the restart, which finds what the last one did, tells nothing.
#[tokio::test]
async fn an_agent_following_a_pull_request_through_a_failing_check_until_it_passes_hears_each_once_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    following.read().await;
    let running = following.hears().await;
    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let failed = following.hears().await;
    following.read().await;
    let failed_again = following.hears().await;

    let following = following.restarted(dir.path()).await;
    following.read().await;
    let after_the_restart = following.hears().await;
    following.github.set(7, PullRequestState::Passed);
    following.read().await;
    let passed = following.hears().await;

    assert_eq!((follow.ended, &running), (None, &none()), "open, with nothing told of the check running");
    assert_eq!((failed, failed_again), (vec![news(&follow, 1)], none()));
    assert_eq!((after_the_restart, passed), (none(), vec![news(&follow, 2)]));
    let id = follow.id.as_str();
    let told = [
        format!("On #7 at head-7, checks (required) failed (follow {id})."),
        format!("The required checks passed on #7, which ended follow {id}."),
    ];
    assert_eq!(following.said(), told, "each once, in the chat");
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::ChecksPassed));
}

/// What its pull requests have as it starts is said in the answer to its start, and as they have it now to the same ask
/// again, and none of it is told.
#[tokio::test]
async fn the_answer_to_a_follows_start_says_the_problems_its_pull_requests_have_already_which_arent_told() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.github.set(7, PullRequestState::Failed);

    let answer = following.answer(asked("toolu_1", PullRequestWaitUntil::RequiredChecks)).await;
    let again = following.answer(asked("toolu_1", PullRequestWaitUntil::RequiredChecks)).await;
    following.read().await;

    let failed = failure(FollowUntil::RequiredChecks, false);
    assert_eq!((answer.already, again.already), (vec![failed.clone()], vec![failed]));
    assert_eq!(again.follow.id, answer.follow.id, "asked again");
    assert_eq!(following.hears().await, none());
}

#[tokio::test]
async fn a_job_failure_wakes_the_agent_before_the_required_check_exists_and_its_result_still_reaches_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("first", PullRequestWaitUntil::Merged).await;

    following.github.set(7, PullRequestState::JobFailed);
    following.read().await;
    assert_eq!(following.hears().await, [news(&follow, 1)]);
    let following = following.restarted(dir.path()).await;
    following.read().await;
    assert_eq!(following.hears().await, none());

    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    assert_eq!(following.hears().await, [news(&follow, 2)]);
    let id = &follow.id;
    assert_eq!(
        following.said(),
        [
            format!(
                "On #7 at head-7, test (not directly required) failed while required checks were pending (follow {id})."
            ),
            format!("On #7 at head-7, checks (required) failed (follow {id})."),
        ]
    );
    let source = "app:Some(1)/workflow:workflow";
    assert_eq!(
        following.prompts(),
        [
            json!({"from":"roundhouse","follow_id":id,"follow_ended":false,"until":"merged",
            "happened":"early_check_failure","pull_request":7,"check_revision":"head-7",
            "checks":[{"name":"test","source":source,"required":false}]}),
            json!({"from":"roundhouse","follow_id":id,"follow_ended":false,"until":"merged",
            "happened":"checks_failed","pull_request":7,"check_revision":"head-7",
            "checks":[{"name":"checks","source":source,"required":true}]}),
        ]
    );
    assert_eq!(following.follow(&follow).ended, None);
}

#[tokio::test]
async fn a_job_failure_at_the_start_is_in_the_answer_and_only_a_new_revision_gets_another_warning() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.github.set(7, PullRequestState::JobFailed);
    let answer = following.answer(asked("first", PullRequestWaitUntil::RequiredChecks)).await;
    assert_eq!(answer.already, [failure(FollowUntil::RequiredChecks, true)]);
    following.github.set(7, PullRequestState::Open);
    following.read().await;
    following.github.set(7, PullRequestState::JobFailed);
    following.read().await;
    assert_eq!(following.hears().await, none());

    following.github.set_at(7, PullRequestState::JobFailed, "branch", "new-head");
    following.read().await;
    assert_eq!(following.hears().await, [news(&answer.follow, 1)]);
    assert!(following.said()[0].contains("new-head"));
}

#[tokio::test]
async fn closing_one_of_three_tells_the_agent_once_then_the_group_finishes_after_a_restart() {
    use protocol::fixtures::pull_requests_of;
    use protocol::model::PullRequestSelection;

    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.github.set_from(8, PullRequestState::Open, "eight");
    following.github.set_from(9, PullRequestState::Open, "nine");
    let mut ask = asked("three", PullRequestWaitUntil::Merged);
    ask.pull_requests = PullRequestSelection::try_from(vec![number(7), number(8), number(9)]).unwrap();
    let follow = following.answer(ask.clone()).await.follow;
    following.github.set(8, PullRequestState::Closed);
    following.read().await;
    assert_eq!(following.hears().await, [news(&follow, 1)]);
    assert_eq!(following.follow(&follow).ended, None);

    let following = following.restarted(dir.path()).await;
    following.github.set(7, PullRequestState::Merged);
    following.read().await;
    assert_eq!(following.hears().await, none());
    assert_eq!(following.follow(&follow).ended, None);
    following.github.set(9, PullRequestState::Merged);
    following.read().await;
    assert_eq!(following.hears().await, [news(&follow, 2)]);
    let id = &follow.id;
    assert_eq!(
        following.said(),
        [
            format!("#8 was closed (follow {id})."),
            format!("Follow {id} ended. #7, #9 merged. #8 closed without merging."),
        ]
    );
    let replay = following.answer(ask).await.follow;
    assert_eq!(replay.id, follow.id);
    assert_eq!(replay.ended.unwrap().how, FollowEnd::PartiallyCompleted);
    assert_eq!(pull_requests_of(&replay).watch.as_ref().unwrap().affected, [number(8)]);
}
