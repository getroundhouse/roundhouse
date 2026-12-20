use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Waker};
use std::time::Duration;

use fetching::serving::Reply;
use protocol::client::HubNotice;
use protocol::model::{HubUpdate, UpdateAttempt};

use super::looking::listed;
use super::updating::{failed, found_update, reading_update, told, under_way, updating_itself};
use crate::hub::Hub;

async fn attempt(hub: &Hub) -> Option<UpdateAttempt> {
    listed(hub).await.and_then(|update| update.attempt)
}

fn started(update: &HubUpdate) -> bool {
    update.attempt == Some(under_way())
}

/// Keeping on updating by itself, having found nothing to update to, so it waits for whatever wakes it.
fn waiting(hub: &Arc<Hub>) -> Pin<Box<impl Future<Output = ()> + Send + 'static>> {
    let mut keeping = Box::pin(Arc::clone(hub).keep_updating_by_itself());
    assert!(keeping.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending(), "it waits");
    keeping
}

/// As on a server nobody's connected to, where the count of clients in use never changes.
#[tokio::test]
async fn a_hub_nobody_is_using_updates_itself_as_a_look_finds_a_release() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, source) = reading_update(dir.path(), &archive, held);
    let mut notices = hub.subscribe_feed();
    let keeping = waiting(&hub);

    hub.look_for_update(&source, Duration::ZERO).await;
    let keeping = tokio::spawn(keeping);

    told(&mut notices, started).await;
    release.now();
    keeping.abort();
}

/// Off as a look finds a release, so only turning it on wakes the hub.
#[tokio::test]
async fn a_hub_nobody_is_using_updates_itself_as_its_turned_back_on() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, source) = reading_update(dir.path(), &archive, held);
    hub.hub_configure(updating_itself(false)).await.unwrap();
    let mut notices = hub.subscribe_feed();
    let keeping = waiting(&hub);
    hub.look_for_update(&source, Duration::ZERO).await;
    let keeping = tokio::spawn(keeping);
    let while_off = tokio::time::timeout(Duration::from_millis(300), told(&mut notices, started)).await;

    hub.hub_configure(updating_itself(true)).await.unwrap();

    told(&mut notices, started).await;
    release.now();
    keeping.abort();
    assert!(while_off.is_err(), "it updated while it was off");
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

    // An update says it's under way before the call that starts it returns.
    let mut since = std::iter::from_fn(|| notices.try_recv().ok());
    let again = since.any(|notice| matches!(&*notice, HubNotice::HubUpdate(update) if started(update)));
    assert!(!again, "it tried again");
    hub.update_to("0.1.9".into()).await.expect("a client tries again");
}

/// Any archive the feed describes, since these never get as far as placing it.
fn archive_bytes() -> Vec<u8> {
    b"a hub's archive".to_vec()
}

#[tokio::test]
async fn only_a_new_request_to_turn_on_automatic_updates_wakes_the_check_even_if_already_on() {
    use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};

    use crate::UpdateFeed;
    use crate::hub::tests::hub_in;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.updates.read_from(UpdateFeed::unserved(), "1.0.0", dir.path().to_owned());
    let api = HubSwitchesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let woke = || {
        let mut next = std::pin::pin!(hub.updates.clients.look_again.notified());
        next.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready()
    };
    let updates = Switch::AutomaticUpdates;
    assert_eq!(api.set(Switch::Computer, true).await, Ok(SetOutcome::Applied));
    assert!(!woke());
    let before = hub.store().hub_settings().unwrap();
    assert_eq!(before.auto_update, Some(true));

    assert_eq!(api.set(updates, true).await, Ok(SetOutcome::Applied));

    assert!(woke());
    assert_eq!(hub.store().hub_settings().unwrap(), before);
    assert_eq!(api.set(updates, false).await, Ok(SetOutcome::Applied));
    assert!(!woke());

    assert_eq!(api.set(updates, true).await, Ok(SetOutcome::Applied));
    assert!(woke());
    hub.hub_configure(updates.change(true)).await.unwrap();
    assert!(woke());
}
