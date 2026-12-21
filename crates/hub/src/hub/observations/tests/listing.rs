use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::HubNotice;
use protocol::model::{Observation, ObservationKey, Observed, Rev};
use rusqlite::Connection;
use tokio::sync::oneshot;

use super::super::kinds::{Kind, WorkspaceChanges, WorkspaceLines};
use super::seen::{as_of, changes, lines, listed, of_w, told, told_copy};
use crate::hub::Hub;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::store::tests::another_workspace;

/// The change is told under a newer revision than the list's, so a client keeps the new copy.
#[tokio::test]
async fn a_change_made_while_the_records_are_listed_is_told_after_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 1_000).await.result().unwrap();
    let (before, _) = listed(&hub).await;
    let mut feed = hub.subscribe_feed();
    let ((listing, began), (go, gone_on)) = (oneshot::channel(), oneshot::channel::<()>());
    let asking = tokio::spawn({
        let hub = hub.clone();
        async move {
            let list = async {
                listing.send(()).unwrap();
                gone_on.await.unwrap();
                hub.store.list_records().unwrap().rev
            };
            hub.observations.listed_with(&protocol::model::Level::Hub, list).await
        }
    });
    began.await.unwrap();

    let making = tokio::spawn({
        let hub = hub.clone();
        async move { hub.observation_read::<WorkspaceLines>("w".into(), lines(4, 0), 2_000).await }
    });

    waiting::task::wait("the change never waited for the list", || {
        hub.observations.changing_waiters() == 1 || making.is_finished()
    })
    .await;
    assert!(!making.is_finished(), "the change waits for the list");
    go.send(()).unwrap();
    let (rev, observations) = asking.await.unwrap();
    making.await.unwrap().result().unwrap();
    assert_eq!(observations, before, "the copy from before");
    let changed = told_copy(&mut feed);
    assert!(changed.rev() > rev, "{changed:?} after a list at {rev}");
    assert_eq!(changed, of_w(as_of(lines(4, 0), 2_000), changed.rev()));
}

/// It holds for the hub's list, with the records, and a workspace's. The change is held where it takes its revision, by
/// holding the database's writer.
#[tokio::test]
async fn a_list_asked_for_while_a_change_is_made_has_the_new_copy() {
    let of_the_hub = |hub: Arc<Hub>| async move {
        let listed = hub.records_list().await.unwrap();
        (listed.observations, listed.rev)
    };
    a_list_waits_for_a_change_made::<WorkspaceLines, _>([lines(3, 1), lines(4, 0)], of_the_hub).await;
    let of_w = |hub: Arc<Hub>| async move {
        hub.observations_at(&protocol::model::Level::Workspace { id: "w".into() }).await.unwrap()
    };
    a_list_waits_for_a_change_made::<WorkspaceChanges, _>([changes(3, 1), changes(4, 0)], of_w).await;
}

#[expect(
    clippy::await_holding_lock,
    reason = "it holds the database's writer while the change waits for it, and nothing here writes the database"
)]
async fn a_list_waits_for_a_change_made<K: Kind, F: Future<Output = (Vec<Observation>, Rev)> + Send + 'static>(
    [before, after]: [K::Value; 2],
    list: impl FnOnce(Arc<Hub>) -> F,
) where
    K::Of: From<&'static str>,
{
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.observation_read::<K>("w".into(), before, 1_000).await.result().unwrap();
    let mut feed = hub.subscribe_feed();
    let writes = hub.store.holding_writes();
    let making = tokio::spawn({
        let (hub, after) = (hub.clone(), after.clone());
        async move { hub.observation_read::<K>("w".into(), after, 2_000).await }
    });
    let changing = || hub.observations.changing.try_lock().is_err();
    waiting::task::wait("the change didn't take the lock", changing).await;

    let asking = tokio::spawn(list(hub.clone()));

    waiting::task::wait("the list never waited for the change", || {
        hub.observations.changing_waiters() == 1 || asking.is_finished()
    })
    .await;
    assert!(!asking.is_finished(), "the list waits for the change");
    drop(writes);
    making.await.unwrap().result().unwrap();
    let (observations, rev) = asking.await.unwrap();
    let changed = told_copy(&mut feed);
    assert_eq!(observations, std::slice::from_ref(&changed), "the new copy");
    assert!(rev >= changed.rev());
    let read_then = Observed::AsOf { value: after, as_of_ms: 2_000 };
    assert_eq!(Some(changed.clone()), K::observation(&"w".into(), read_then, changed.rev()));
}

/// The writes land in order once the file is let go, and dropping the hub waits for them.
#[tokio::test]
async fn a_list_waits_for_no_write_to_the_cache_file() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut feed = hub.subscribe_feed();
    let writer = Connection::open(dir.path().join("github-cache.db")).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE;").unwrap();

    let changing = async {
        hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 1_000).await.result().unwrap();
        hub.observation_read::<WorkspaceLines>("w".into(), lines(4, 0), 2_000).await.result().unwrap();
        listed(&hub).await
    };
    let (observations, _) = waiting::task::for_signal("nothing waits on the file", changing).await;
    assert!(hub.observations.writer.pending() > 0, "the cache writes were still held up while the list finished");

    let changed = told(&mut feed);
    let [.., HubNotice::Observation(last)] = changed.as_slice() else { panic!("told of no change: {changed:?}") };
    assert_eq!(observations, std::slice::from_ref(last), "the new copy");
    let joining = hub.observations.writer.joining();
    let dropping = tokio::task::spawn_blocking(move || drop(hub));
    waiting::task::wait("dropping the hub never waited for its writes", || {
        joining.load(Ordering::SeqCst) || dropping.is_finished()
    })
    .await;
    assert!(!dropping.is_finished(), "dropping the hub waits for its writes");
    writer.execute_batch("ROLLBACK;").unwrap();
    dropping.await.unwrap();
    let (observations, _) = listed(&hub_in_again(dir.path())).await;
    let [kept] = observations.try_into().unwrap();
    assert_eq!(kept, of_w(as_of(lines(4, 0), 2_000), kept.rev()), "the last write lands last");
}

#[tokio::test]
async fn each_level_is_listed_only_its_own_observations() {
    use protocol::model::{GithubRepositoryName, IssueNumber, Level, ReferenceAsk, ReferenceSaid};

    use super::super::kinds::Referenced;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    another_workspace(&hub.store, "v");
    for workspace in ["w", "v"] {
        hub.observation_read::<WorkspaceLines>(workspace.into(), lines(3, 1), 1_000).await.result().unwrap();
        hub.observation_read::<WorkspaceChanges>(workspace.into(), changes(3, 1), 1_000).await.result().unwrap();
    }

    let ask =
        |n| ReferenceAsk { repository: GithubRepositoryName::named("o/r"), number: IssueNumber::try_from(n).unwrap() };
    hub.observation_worked_out::<Referenced>(ask(1), ReferenceSaid::Missing, 1_000).await.result().unwrap();
    hub.observation_worked_out::<Referenced>(ask(2), ReferenceSaid::Missing, 2_000).await.result().unwrap();

    let of_the_hub = hub.records_list().await.unwrap().observations;
    let (of_w, _) = hub.observations_at(&Level::Workspace { id: "w".into() }).await.unwrap();
    let (of_one, rev) = hub.observations_at(&Level::Reference { reference: ask(1) }).await.unwrap();

    let mut keys: Vec<_> = of_the_hub.iter().map(Observation::key).collect();
    keys.sort_by_key(|key| format!("{key:?}"));
    let lines_of = |workspace: &str| ObservationKey::WorkspaceLines { workspace_id: workspace.into() };
    assert_eq!(keys, [lines_of("v"), lines_of("w")]);
    let [files] = of_w.try_into().unwrap();
    let read_then = Observed::AsOf { value: changes(3, 1), as_of_ms: 1_000 };
    assert_eq!(files, Observation::WorkspaceChanges { workspace_id: "w".into(), changes: read_then, rev: files.rev() });
    let [one] = of_one.as_slice() else { panic!("{of_one:?}") };
    let missing = Observed::AsOf { value: ReferenceSaid::Missing, as_of_ms: 1_000 };
    assert_eq!(*one, Observation::Reference { reference: ask(1), said: missing, rev: one.rev() });
    assert!(rev > one.rev(), "{rev} covers the second, made after");
}
