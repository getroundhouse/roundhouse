use github::PullRequestState;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{FollowEnd, FollowNews, FollowUntil, PullRequestNumber};
use protocol::prompt::PromptFrom;
use protocol::worker::{Answer as _, Ask as _, FollowAnswer, PullRequestWaitUntil, StartFollow, StopFollow};

use super::following::{Following, asked, news};
use crate::hub::stand_in_workers::{TIMEOUT, the_agent_says};

#[tokio::test]
async fn the_persons_stop_ends_a_follow_and_its_agent_hears_of_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;

    following.hub.session_call_off_wait(following.chat.clone(), follow.id.clone()).await.unwrap();
    following.caught_up().await;
    let heard = following.hears().await;
    following.hub.session_call_off_wait(following.chat.clone(), follow.id.clone()).await.unwrap();
    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let after = following.hears().await;

    assert_eq!((heard, after), (vec![news(&follow, 1)], Vec::new()));
    let id = follow.id.as_str();
    assert_eq!(following.said(), [format!("The person stopped following #7, which ended follow {id}.")]);
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::CalledOffByPerson));
}

/// It asked, so it knows.
#[tokio::test]
async fn the_agent_stopping_its_own_follow_is_told_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let stop = || StopFollow { follow: follow.id.clone() }.into_ask();

    let stopped = FollowAnswer::read(following.ask(stop()).await.unwrap()).unwrap().follow;
    let again = FollowAnswer::read(following.ask(stop()).await.unwrap()).unwrap().follow;
    following.github.set(7, PullRequestState::Failed);
    following.read().await;

    assert_eq!(stopped.ended.map(|ended| ended.how), Some(FollowEnd::Cancelled));
    assert_eq!(again.ended, stopped.ended, "as it ended");
    assert_eq!((following.hears().await, following.said()), (Vec::new(), Vec::new()));
}

/// As a new hub is asked whatever the last didn't answer, by a worker whose agent's CLI may not name its calls. The key
/// of a later call that changed the follow finds it too, even once it has ended.
#[tokio::test]
async fn asking_to_follow_again_with_the_same_key_answers_with_the_follow_it_started_or_changed() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let unnamed = || StartFollow { call: None, ..asked("k", PullRequestWaitUntil::RequiredChecks) };

    let first = following.start_asked(unnamed()).await;
    let again = following.start_asked(unnamed()).await;
    let changed = following.start("toolu_2", PullRequestWaitUntil::Merged).await;
    following.github.set(7, PullRequestState::Merged);
    following.read().await;
    let changed_again = following.start("toolu_2", PullRequestWaitUntil::Merged).await;

    assert_eq!(again, first);
    assert_eq!([&changed.id, &changed_again.id], [&first.id; 2]);
    assert_eq!(changed_again.ended.map(|ended| ended.how), Some(FollowEnd::Merged), "as it ended");
}

/// GitHub showing no repository says nothing of what's in it, so the follow goes on, told once that it can't read it.
/// GitHub having no such pull request any more ends it.
#[tokio::test]
async fn a_followed_pull_request_github_no_longer_has_ends_the_follow_as_gone_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let read = || async {
        // Reading the workspace's pull request fails while GitHub shows no repository, but the follow is judged first.
        let _ = following.hub.workspace_pull_request(following.workspace.clone()).await;
        following.caught_up().await;
    };

    following.github.hide(true);
    read().await;
    let unseen = (following.hears().await, following.follow(&follow).ended);
    following.github.hide(false);
    following.github.remove(7);
    read().await;
    let gone = following.hears().await;
    read().await;

    assert_eq!(unseen, (vec![news(&follow, 1)], None), "goes on");
    assert_eq!((gone, following.hears().await), (vec![news(&follow, 2)], Vec::new()));
    let id = follow.id.as_str();
    assert_eq!(following.said()[1], format!("#7 is gone from GitHub, which ended follow {id}."));
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::NoPullRequest));
}

/// So the chat can name them on its line, as it does the one a problem is about.
#[tokio::test]
async fn an_end_about_every_pull_request_names_those_it_was_asked_to_follow() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;

    let stopped = following.start("toolu_1", PullRequestWaitUntil::Merged).await;
    following.hub.session_call_off_wait(following.chat.clone(), stopped.id.clone()).await.unwrap();
    following.caught_up().await;
    following.hears().await;
    let reaching = following.start("toolu_2", PullRequestWaitUntil::RequiredChecks).await;
    following.github.set(7, PullRequestState::Passed);
    following.read().await;
    following.hears().await;
    let timing_out = StartFollow { timeout_seconds: Some(1), ..asked("toolu_3", PullRequestWaitUntil::Merged) };
    let timing_out = following.start_asked(timing_out).await;
    // Its second may not have gone by at the first read.
    let (reading, open) = (&following, &timing_out);
    waiting::task::until_ok_async(TIMEOUT, || async move {
        reading.read().await;
        reading.follow(open).ended.ok_or("still open")
    })
    .await;
    following.hears().await;

    let told: Vec<FollowNews> = (following.log().into_iter())
        .filter_map(|event| {
            let EventBody::UserPrompt { from: PromptFrom::Follow { news, .. }, .. } = event.body else { return None };
            Some(news)
        })
        .collect();
    let seven = || vec![PullRequestNumber::try_from(7).unwrap()];
    let reached = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: seven() };
    let ends = [
        FollowNews::StoppedByPerson { pull_requests: seven(), workspace: None },
        reached,
        FollowNews::TimedOut { pull_requests: seven() },
    ];
    assert_eq!(told, ends);
    assert_eq!(following.follow(&reaching).ended.map(|ended| ended.how), Some(FollowEnd::ChecksPassed));
}

/// Closing the chat calls its follow off, as the person's Stop does. Its agent hears of it if it goes on, once the chat
/// is open again, and not while it's closed.
#[tokio::test]
async fn closing_a_chat_stops_its_follow_and_its_agent_hears_of_it_if_it_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.prompted("follow #7").await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;

    following.hub.session_close(following.chat.clone()).await.unwrap();
    agent_stopped(&following).await;
    let kept = (following.queued(), following.said());
    following.hub.session_reopen(following.chat.clone()).await.unwrap();
    following.prompted("go on").await;
    following.caught_up().await;

    assert_eq!(kept, (vec![news(&follow, 1)], Vec::new()), "kept for it, and not sent");
    assert_eq!(following.hears().await, [news(&follow, 1)]);
    let id = follow.id.as_str();
    assert_eq!(following.said(), [format!("The person stopped following #7, which ended follow {id}.")]);
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::CalledOffByPerson));
}

/// Only a confirmed archive calls the follow off. The news waits until the agent goes on, so it can't start
/// a turn in a worktree that's about to go.
#[tokio::test]
async fn archiving_stops_a_follow_and_its_agent_hears_of_it_if_it_goes_on_after_the_archive_fails() {
    let dir = tempfile::tempdir().unwrap();
    let failing = Err(ApiError::new(ErrorCode::Worker, "the worktree couldn't be removed"));
    let following = Following::with_removal(dir.path(), failing).await;
    following.prompted("follow #7").await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;

    let refused = following.hub.workspace_archive(following.workspace.clone(), false).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NeedsForce);
    assert!(refused.message.contains("follows"));
    assert!(following.follow(&follow).ended.is_none());
    let failed = following.hub.workspace_archive(following.workspace.clone(), true).await.unwrap_err();
    assert_eq!(failed.code, ErrorCode::Worker);
    agent_stopped(&following).await;
    let kept = (following.queued(), following.said());
    following.prompted("go on").await;
    following.caught_up().await;

    assert_eq!(kept, (vec![news(&follow, 1)], Vec::new()), "kept for it, and not sent");
    assert_eq!(following.hears().await, [news(&follow, 1)]);
    let id = follow.id.as_str();
    assert_eq!(following.said(), [format!("The person stopped following #7, which ended follow {id}.")]);
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::CalledOffByPerson));
}

/// As its CLI says once it's stopped, so the next prompt starts another.
async fn agent_stopped(following: &Following) {
    let exited =
        EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: Some(15), stderr_tail: vec![] };
    the_agent_says(&following.hub, &following.asked, &following.chat, [exited]).await;
}
