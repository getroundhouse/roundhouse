//! A chat asking to follow pull requests it's already following, as an agent does after it pushes, or to wait for
//! something else of them.

use github::PullRequestState;
use protocol::fixtures::pull_requests_of;
use protocol::model::{Follow, FollowEnd, FollowNews, FollowUntil, PullRequestSelection};
use protocol::worker::{FollowAnswer, PullRequestWaitUntil, StartFollow};

use super::following::{Following, asked, news, number};

/// It ends at the last `until` asked for, and what it told before stays told.
#[tokio::test]
async fn following_the_same_pull_request_again_changes_the_chats_follow_which_tells_each_event_once() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let first = following.answer(asked("toolu_1", PullRequestWaitUntil::RequiredChecks)).await;
    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let failed = following.hears().await;

    let mut feed = following.hub.subscribe_feed();
    let merging = following.answer(asked("toolu_2", PullRequestWaitUntil::Merged)).await;
    let announced = following.announced(&mut feed);
    let pushed = following.answer(asked("toolu_3", PullRequestWaitUntil::Merged)).await;
    let open = following.open();
    following.read().await;
    let failing_still = following.hears().await;
    following.github.set(7, PullRequestState::Passed);
    following.read().await;
    let passed = following.hears().await;
    following.github.set(7, PullRequestState::Merged);
    following.read().await;
    let merged = following.hears().await;

    let follow = &first.follow;
    let earlier = [first.earlier, merging.earlier, pushed.earlier];
    assert_eq!(earlier, [None, Some(FollowUntil::RequiredChecks), Some(FollowUntil::Merged)]);
    assert_eq!([&merging.follow.id, &pushed.follow.id], [&follow.id; 2]);
    let shown = |open: &[Follow]| -> Vec<_> {
        open.iter().map(|open| (open.id.clone(), pull_requests_of(open).until)).collect()
    };
    assert_eq!(shown(&open), [(follow.id.clone(), FollowUntil::Merged)], "one follow, until it merges");
    assert_eq!(shown(&announced.unwrap()), shown(&open), "as clients were told");
    let checks_failed = FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["checks".into()] };
    assert_eq!(merging.already, [checks_failed], "said, and not told again");
    assert_eq!((failed, failing_still, passed), (vec![news(follow, 1)], Vec::new(), Vec::new()));
    assert_eq!(merged, [news(follow, 2)]);
    assert_eq!(following.follow(follow).ended.map(|ended| ended.how), Some(FollowEnd::Merged));
}

/// One that has ended isn't changed, as when the agent stopped it.
#[tokio::test]
async fn following_other_pull_requests_or_after_the_chats_follow_ended_starts_another() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.github.set(8, PullRequestState::Open);
    let both = PullRequestSelection::try_from(vec![number(7), number(8)]).unwrap();

    let seven = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let both = StartFollow { pull_requests: both, ..asked("toolu_2", PullRequestWaitUntil::RequiredChecks) };
    let both = following.answer(both).await.follow;
    following.stop(&seven).await;
    let again = following.start("toolu_3", PullRequestWaitUntil::RequiredChecks).await;

    assert_ne!(both.id, seven.id, "of #7 and #8");
    assert!(![&seven.id, &both.id].contains(&&again.id), "after #7's ended");
    let open = following.open();
    assert_eq!(open.iter().map(|open| &open.id).collect::<Vec<_>>(), [&both.id, &again.id]);
}

/// #7's required checks have passed, so a follow until they pass ends as it starts, which the answer says, and nothing
/// tells.
#[tokio::test]
async fn a_follow_changed_to_an_until_already_met_ends_as_a_new_one_does() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.github.set(7, PullRequestState::Passed);
    let merging = following.start("toolu_1", PullRequestWaitUntil::Merged).await;

    let changed = following.answer(asked("toolu_2", PullRequestWaitUntil::RequiredChecks)).await;
    let new = following.answer(asked("toolu_3", PullRequestWaitUntil::RequiredChecks)).await;
    following.read().await;

    assert_eq!(merging.ended, None);
    assert_eq!((&changed.follow.id, changed.earlier), (&merging.id, Some(FollowUntil::Merged)));
    assert_ne!(new.follow.id, merging.id, "the changed one has ended");
    let how = |answer: &FollowAnswer| answer.follow.ended.map(|ended| ended.how);
    assert_eq!([how(&changed), how(&new)], [Some(FollowEnd::ChecksPassed); 2]);
    assert_eq!(following.follow(&merging).ended, changed.follow.ended, "as it's kept");
    assert_eq!(following.hears().await, Vec::<String>::new());
    assert_eq!(following.open(), []);
}
