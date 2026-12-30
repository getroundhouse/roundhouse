use github::PullRequestState;
use protocol::model::FollowEnd;
use protocol::worker::{PullRequestWaitUntil, StartFollow};

use super::following::{Following, asked, news};

#[tokio::test]
async fn stopping_one_follow_tells_clients_and_only_the_persons_stop_tells_the_agent() {
    for (by_person, end) in [(true, FollowEnd::CalledOffByPerson), (false, FollowEnd::Cancelled)] {
        let dir = tempfile::tempdir().unwrap();
        let following = Following::new(dir.path()).await;
        let client = crate::hub::tests::chats(&following.hub);
        let mut background = client.background(following.chat.clone()).watch().await.unwrap();
        let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
        let started = crate::hub::tests::until_chat(&mut background, |d| !d.follows.is_empty()).await.follows;
        let stop = async || {
            if by_person {
                client.cancel_follow(following.chat.clone(), follow.id.clone()).await.unwrap().unwrap();
            } else {
                following.stop(&follow).await;
            }
            following.follow(&follow).ended
        };

        let stopped = stop().await;
        crate::hub::tests::until_chat(&mut background, |d| d.follows.is_empty()).await;
        let heard = following.hears().await;
        let again = stop().await;
        following.github.set(7, PullRequestState::Failed);
        following.read().await;

        assert_eq!(started.iter().map(|open| &open.id).collect::<Vec<_>>(), [&follow.id], "{end:?}");
        assert_eq!(stopped.map(|ended| ended.how), Some(end));
        assert_eq!(again, stopped, "{end:?}");
        if by_person {
            assert_eq!(heard, [news(&follow, 1)]);
            let id = follow.id.as_str();
            assert_eq!(following.said(), [format!("The person stopped following #7, which ended follow {id}.")]);
        } else {
            assert!(following.said().is_empty());
        }
    }
}

/// When the CLI supplies no call ID, the call's key still identifies the follow after it ends.
#[tokio::test]
async fn asking_to_follow_again_with_the_same_key_answers_with_the_follow_it_started_or_changed() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let unnamed = || StartFollow { call: None, ..asked("k", PullRequestWaitUntil::RequiredChecks) };

    let first = following.answer(unnamed()).await.follow;
    let again = following.answer(unnamed()).await.follow;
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
    // Reading the workspace's pull request fails while GitHub shows no repository, but the follow is judged first.
    let read = async || drop(following.hub.workspace_pull_request(following.workspace.clone()).await);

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
