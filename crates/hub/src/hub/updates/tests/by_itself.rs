use std::sync::Arc;
use std::time::Duration;

use fetching::serving::Reply;
use protocol::model::UpdateAttempt;

use super::looking::listed;
use super::updating::{failed, found_update, told, under_way, updating_itself};

async fn attempt(hub: &crate::hub::Hub) -> Option<UpdateAttempt> {
    listed(hub).await.and_then(|update| update.attempt)
}

/// A client connected says nothing at first, as the command line never does, so it's in use until it says otherwise.
#[tokio::test]
async fn a_hub_updates_itself_only_while_no_client_is_in_use_and_its_set_to() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, _) = found_update(dir.path(), &archive, held).await;
    let client = hub.updates.clients.connection();

    hub.update_if_unused().await;
    let while_in_use = attempt(&hub).await;
    hub.hub_configure(updating_itself(false)).await.unwrap();
    client.set(false);
    hub.update_if_unused().await;
    let while_off = attempt(&hub).await;
    hub.hub_configure(updating_itself(true)).await.unwrap();
    hub.update_if_unused().await;
    let once_on = attempt(&hub).await;
    release.now();

    assert_eq!((while_in_use, while_off), (None, None));
    assert_eq!(once_on, Some(under_way()));
}

#[tokio::test]
async fn a_hub_updates_itself_as_the_last_client_in_use_stops_being() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, _) = found_update(dir.path(), &archive, held).await;
    let (said_not, went) = (hub.updates.clients.connection(), hub.updates.clients.connection());
    let mut notices = hub.subscribe_feed();
    let keeping = tokio::spawn(Arc::clone(&hub).keep_updating_by_itself());

    said_not.set(false);
    let while_one_is = tokio::time::timeout(Duration::from_millis(300), told(&mut notices, |_| true)).await;
    went.end();

    let updating = told(&mut notices, |_| true).await;
    release.now();
    keeping.abort();
    assert!(while_one_is.is_err(), "it updated with a client in use");
    assert_eq!(updating.attempt, Some(under_way()));
}

/// So a broken release isn't downloaded at every look, while a client's `Update hub` still tries it again.
#[tokio::test]
async fn a_hub_doesnt_try_again_by_itself_a_release_it_failed_to_update_to() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let mut tampered = archive.clone();
    tampered[0] ^= 0xff;
    let (hub, _) = found_update(dir.path(), &archive, Reply::file(tampered)).await;
    let mut notices = hub.subscribe_feed();

    hub.update_if_unused().await;
    told(&mut notices, failed).await;
    hub.update_if_unused().await;

    assert!(failed(&listed(&hub).await.unwrap()), "it didn't try again");
    hub.update_to("0.1.9".into()).await.expect("a client tries again");
}

/// Any archive the feed describes, since these never get as far as placing it.
fn archive_bytes() -> Vec<u8> {
    b"a hub's archive".to_vec()
}
