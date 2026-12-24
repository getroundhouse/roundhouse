use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Context, Waker};
use std::time::Duration;

use fetching::serving::Reply;
use protocol::client::switches::Switch;
use protocol::client::updates::UpdateStatus;

use super::updating::{failed, found_update, reading_update, start, told, under_way};
use crate::hub::Hub;

fn started(update: &UpdateStatus) -> bool {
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
    let keeping = waiting(&hub);

    hub.look_for_update(&source, Duration::ZERO).await;
    let keeping = tokio::spawn(keeping);

    told(&hub, started).await;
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
    hub.set_test_switch(Switch::AutomaticUpdates, false).await;
    let keeping = waiting(&hub);
    hub.look_for_update(&source, Duration::ZERO).await;
    let keeping = tokio::spawn(keeping);
    waiting::task::wait("the update check never ran after the look", || {
        hub.updates.clients.checks.load(Ordering::SeqCst) >= 2
    })
    .await;
    let while_off = hub.updates.current().attempt;

    hub.set_test_switch(Switch::AutomaticUpdates, true).await;

    told(&hub, started).await;
    release.now();
    keeping.abort();
    assert_eq!(while_off, None, "it updated while it was off");
}

/// A client connected says nothing at first, as the command line never does, so it's in use until it says otherwise.
#[tokio::test]
async fn a_hub_updates_itself_only_while_no_client_is_in_use_and_its_set_to() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, _) = found_update(dir.path(), &archive, held).await;
    let client = hub.updates.clients.connection();

    hub.update_if_unused();
    let while_in_use = hub.updates.current().attempt;
    hub.set_test_switch(Switch::AutomaticUpdates, false).await;
    client.set(false);
    hub.update_if_unused();
    let while_off = hub.updates.current().attempt;
    hub.set_test_switch(Switch::AutomaticUpdates, true).await;
    hub.update_if_unused();
    let once_on = hub.updates.current();
    start(&hub).await;
    assert_eq!(hub.updates.current(), once_on, "the manual request joined the automatic download");
    release.now();

    assert_eq!((while_in_use, while_off), (None, None));
    assert_eq!(once_on.attempt, Some(under_way()));
}

#[tokio::test]
async fn a_hub_updates_itself_as_the_last_client_in_use_stops_being() {
    let dir = tempfile::tempdir().unwrap();
    let archive = archive_bytes();
    let (held, release) = Reply::file(archive.clone()).held_after(1);
    let (hub, _) = found_update(dir.path(), &archive, held).await;
    let (said_not, went) = (hub.updates.clients.connection(), hub.updates.clients.connection());
    let keeping = waiting(&hub);
    let keeping = tokio::spawn(keeping);

    said_not.set(false);
    waiting::task::wait("the update check never ran after one client stopped being in use", || {
        hub.updates.clients.checks.load(Ordering::SeqCst) >= 2
    })
    .await;
    let while_one_is = hub.updates.current().attempt;
    went.end();

    let updating = told(&hub, started).await;
    release.now();
    keeping.abort();
    assert_eq!(while_one_is, None, "it updated with a client in use");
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

    hub.update_if_unused();
    let failure = told(&hub, failed).await;
    hub.update_if_unused();
    assert_eq!(hub.updates.current(), failure);
    start(&hub).await;
    told(&hub, failed).await;
}

/// Any archive the feed describes, since these never get as far as placing it.
fn archive_bytes() -> Vec<u8> {
    b"a hub's archive".to_vec()
}

#[tokio::test]
async fn only_a_new_request_to_turn_on_automatic_updates_wakes_the_check_even_if_already_on() {
    use protocol::client::switches::{HubSwitchesClient, SetOutcome};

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
    hub.set_test_switch(updates, true).await;
    assert!(woke());
}
