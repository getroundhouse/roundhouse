use protocol::client::ErrorCode;
use protocol::fixtures::{pull_request_wait, pull_requests_of};
use protocol::model::{Follow, FollowEnd, Session, Workspace};

use crate::hub::Followed;
use crate::hub::tests::hub_in;
use crate::store::tests::idle_session;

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
    let other = idle_session(1);
    let other = crate::store::StoredSession { session: Session { id: "t".into(), ..other.session }, ..other };
    hub.store.insert_session(&other, None).unwrap();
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
async fn with_no_client_following_the_hub_only_a_workspace_with_a_follow_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let w = hub.store.get_workspace(&"w".into()).unwrap();
    // One that would come first.
    let other = Workspace { id: "v".into(), name: "other".into(), instance_id: "v".into(), ..w };
    hub.store.insert_workspace(&other, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    let next = || async { hub.to_read_in_turn().await.first().map(|workspace| workspace.id.clone()) };

    let unwaited = next().await;
    hub.store.start_follow(&follow()).unwrap();
    let waited = next().await;
    let _following = hub.follow([Followed::Hub]);
    let seen = next().await;

    assert_eq!(unwaited, None, "nobody would see it");
    assert_eq!(waited, Some("w".into()), "not the other, which nobody would see either");
    assert_eq!(seen, Some("v".into()), "once a client follows the hub");
}
