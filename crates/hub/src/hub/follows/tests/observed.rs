use protocol::fixtures::pull_requests_of;
use protocol::model::{Observation, Observed, PullRequestWatch};
use rusqlite::Connection;

use super::waiting::follow;
use crate::hub::Hub;
use crate::hub::tests::{hub_in, hub_in_again};

async fn reads_listed(hub: &Hub) -> Vec<Observation> {
    let listed = hub.related_records("s".into()).await.unwrap().observations;
    listed
        .into_iter()
        .map(Observation::from)
        .filter(|observation| matches!(observation, Observation::WaitRead { .. }))
        .collect()
}

fn recorded(hub: &Hub) -> PullRequestWatch {
    *pull_requests_of(&hub.store.follow(&"a".into()).unwrap()).watch.clone().unwrap()
}

#[tokio::test]
async fn what_an_open_follow_read_is_kept_across_a_restart_as_of_its_read() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.seed_wait(follow()).await.unwrap();
    hub.observations_written().await;
    drop(hub);

    let again = hub_in_again(dir.path());

    let listed = reads_listed(&again).await;
    let [Observation::WaitRead { wait: id, read: Observed::AsOf { value, as_of_ms }, .. }] = listed.as_slice() else {
        panic!("not one read as of a time: {listed:?}")
    };
    let read = pull_requests_of(&follow()).watch.clone().unwrap().read();
    assert_eq!((id.as_str(), value, *as_of_ms), ("a", &read, read.observed_at_ms));
    assert_eq!(recorded(&again).snapshot.pull_requests, [], "the record keeps none of it");
    let as_read = pull_requests_of(&again.as_read(again.store.follow(&"a".into()).unwrap())).watch.clone();
    assert_eq!(as_read, pull_requests_of(&follow()).watch, "what the hub decides by");
}

#[tokio::test]
async fn an_ended_follows_record_keeps_its_last_read_and_the_hub_forgets_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.seed_wait(follow()).await.unwrap();

    hub.cancel_wait(&"s".into(), "a".into()).await.unwrap();

    assert_eq!(reads_listed(&hub).await, [], "forgotten as it ended");
    assert_eq!(
        recorded(&hub).read(),
        pull_requests_of(&follow()).watch.clone().unwrap().read(),
        "the last read, frozen"
    );
    let mut other = follow();
    other.id = "b".into();
    hub.seed_wait(other).await.unwrap();
    hub.observations_written().await;
    drop(hub);
    let db = Connection::open(dir.path().join("hub.db")).unwrap();
    db.execute("UPDATE follows SET ended_at_ms = 5, ended = 'cancelled' WHERE id = 'b'", []).unwrap();
    let again = hub_in_again(dir.path());
    assert_eq!(reads_listed(&again).await, [], "one of a follow that ended while no hub kept it");
}
