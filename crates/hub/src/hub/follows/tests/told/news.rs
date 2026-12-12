use github::PullRequestState;
use protocol::model::{FollowEnd, FollowNews, PullRequestNumber};
use protocol::worker::PullRequestWaitUntil;

use super::following::{Following, asked, news};
use crate::store::Told;

fn number(number: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(number).unwrap()
}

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
    let link = format!("roundhouse://follow/{}", follow.id);
    let told = [
        format!("#7's checks failed: checks ({link})."),
        format!("The required checks passed on #7, which ended {link}."),
    ];
    assert_eq!(following.said(), told, "each once, in the chat");
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::ChecksPassed));
}

/// A hub can go away between the judging's commit, which queues the news, and sending it. That leaves the chat's queue
/// ready, which the next hub sends as it starts.
#[tokio::test]
async fn news_a_hub_queued_and_didnt_send_is_sent_by_the_next_as_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let failed = FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["checks".into()] };
    let prompt = crate::store::news_prompt(&follow, &mut Told::default(), failed);
    following.hub.store.queue_prompt(&following.chat, &prompt).unwrap();

    let following = following.restarted(dir.path()).await;
    following.hub.start_queues().await;
    following.caught_up().await;

    assert_eq!(following.hears().await, [news(&follow, 1)]);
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
