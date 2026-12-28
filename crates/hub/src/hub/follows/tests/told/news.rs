use github::PullRequestState;
use protocol::model::{FollowEnd, FollowNews};
use protocol::worker::PullRequestWaitUntil;

use super::following::{Following, asked, news, number};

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
        format!("#7's checks failed: checks (follow {id})."),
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

    let failed = FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["checks".into()] };
    assert_eq!((answer.already, again.already), (vec![failed.clone()], vec![failed]));
    assert_eq!(again.follow.id, answer.follow.id, "asked again");
    assert_eq!(following.hears().await, none());
}
