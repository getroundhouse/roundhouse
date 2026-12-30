use protocol::client::ErrorCode;
use protocol::client::workspaces::WorkspacesClient;
use protocol::fixtures::{pull_request_wait, pull_requests_of};
use protocol::model::{Follow, FollowEnd, Workspace};

use crate::hub::Followed;
use crate::hub::tests::hub_in;
use crate::store::tests::new_chat;

/// A follow of `s`'s, in `w`, on #7's required checks, that hasn't ended.
pub(super) fn follow() -> Follow {
    Follow { call: None, ..pull_request_wait("a") }
}

/// It comes with none of the workspace's pull requests, since it carries what it watches.
#[tokio::test]
async fn only_the_chat_that_started_a_wait_can_read_or_cancel_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.seed_wait(follow()).await.unwrap();
    hub.store.create_chat(&new_chat("t", "w"), crate::store::Creation::Seed).unwrap().unwrap();
    let (own, other) = ("s".into(), "t".into());

    let read = hub.wait_of(&own, "a".into()).await.unwrap();
    let refused =
        [hub.wait_of(&other, "a".into()).await.unwrap_err(), hub.cancel_wait(&other, "a".into()).await.unwrap_err()];
    let cancelled = hub.cancel_wait(&own, "a".into()).await.unwrap().wait;
    let again = hub.cancel_wait(&own, "a".into()).await.unwrap().wait;

    assert_eq!((read.wait.id.as_str(), read.wait.ended, read.pull_request), ("a", None, None));
    assert_eq!(pull_requests_of(&read.wait).watch, pull_requests_of(&follow()).watch, "as last read");
    assert_eq!(refused.map(|refused| refused.code), [ErrorCode::NotFound, ErrorCode::NotFound]);
    assert_eq!(cancelled.ended.map(|ended| ended.how), Some(FollowEnd::Cancelled));
    assert_eq!(again.ended, cancelled.ended, "ended once");
}

#[tokio::test]
async fn only_a_live_directory_adds_other_workspaces_to_the_ones_an_agent_waits_on() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let w = hub.store.get_workspace(&"w".into()).unwrap();
    // One that would come first.
    let other = Workspace { id: "v".into(), name: "other".into(), instance_id: "v".into(), ..w };
    hub.store.insert_workspace(&other, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    let due = || async {
        hub.to_read_in_turn().await.into_iter().map(|workspace| workspace.id.to_string()).collect::<Vec<_>>()
    };

    let api = WorkspacesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    // Keep the snapshot in memory even after its subscription ends. Only a watch requests refreshes.
    let _index = hub.store.watch_index();
    let control = hub.follow([Followed::Hub]);
    api.list().snapshot().await.unwrap();
    assert!(due().await.is_empty());
    hub.store.start_follow(&follow()).unwrap();
    assert_eq!(due().await, ["w"]);

    drop(control);
    let list = api.list().watch().await.unwrap();
    assert!(hub.followers.workspaces().is_empty());
    assert_eq!(due().await, ["v", "w"], "the same workspace only once");
    drop(list);
    waiting::task::wait("directory released", || !hub.followed(&Followed::Directory)).await;
    assert_eq!(due().await, ["w"], "the agent still waits");
}
